//! Bakım modu (core/maintenance.py): MOTD, whitelist, oyuncuları atma, yedek ve haftalık plan.
//!
//! Bakım başlarken whitelist saklanıp boşaltılır ve açılır (whitelist kullanan sunucuda da kimse giremesin; OP'ler
//! girebilir), OP olmayanlar atılır, MOTD değişir. Biterken hepsi eski haline döner; bakımda eklenenler kalır.
//! Durum hem profilde hem backups/whitelist_maintenance.json'da tutulur: Spypaper bakım sırasında çökse de whitelist
//! kaybolmaz, açılışta bakım sürer.
use crate::backup::{Backups, SavePause};
use crate::properties::Properties;
use crate::scheduler::{clock, local_now, week_days, whole_second};
use crate::settings::{truthy, whole};
use crate::util::{read_text, write_atomic};
use crate::{bedrock, playermsg, Error, Lang, Result, ServerProcess};
use chrono::{Datelike, Duration, NaiveDateTime};
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};

const WARN_AT: [u32; 4] = [600, 300, 60, 10];
const MOTD: [&str; 2] = ["Sunucu şu an bakımda.", "Lütfen daha sonra tekrar dene."];
const KICK: &str = "Sunucu bakımda. Lütfen daha sonra tekrar dene.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub enabled: bool,
    /// 0 = Pazartesi … 6 = Pazar
    pub days: BTreeSet<u8>,
    pub time: (u32, u32),
    /// Dakika.
    pub duration: u32,
    pub backup: bool,
}

impl Plan {
    pub fn from_value(v: &Value) -> Self {
        Self {
            enabled: truthy(&v["enabled"]),
            days: v.get("days").map_or_else(|| BTreeSet::from([0]), week_days),
            time: clock(&v["time"], (4, 0)),
            duration: v.get("duration").and_then(whole).unwrap_or(30).clamp(5, 24 * 60) as u32,
            backup: v.get("backup").is_none_or(truthy),
        }
    }

    pub fn to_value(&self) -> Value {
        json!({
            "enabled": self.enabled,
            "days": self.days,
            "time": format!("{:02}:{:02}", self.time.0, self.time.1),
            "duration": self.duration,
            "backup": self.backup,
        })
    }

    /// Şu an içinde bulunulan ya da sıradaki bakım penceresi (başlangıç, bitiş).
    pub fn next_window(&self, now: NaiveDateTime) -> Option<(NaiveDateTime, NaiveDateTime)> {
        if !self.enabled {
            return None;
        }
        let length = Duration::minutes(self.duration.into());
        let base = now.date().and_hms_opt(self.time.0, self.time.1, 0)?;
        // dün başlayıp hâlâ süren pencere de sayılır
        (-1..8)
            .map(|off| base + Duration::days(off))
            .find(|s| self.days.contains(&(s.weekday().num_days_from_monday() as u8)) && *s + length > now)
            .map(|s| (s, s + length))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Started,
    Ended,
}

/// Java / Bedrock farkları: dosya, ayar ve komut adları.
struct Names {
    file: &'static str,
    prop: &'static str,
    motd: &'static str,
    cmd: &'static str,
    default_motd: &'static str,
}

const JAVA: Names = Names {
    file: "whitelist.json",
    prop: "white-list",
    motd: "motd",
    cmd: "whitelist",
    default_motd: "A Minecraft Server",
};
const BEDROCK: Names = Names {
    file: "allowlist.json",
    prop: "allow-list",
    motd: "server-name",
    cmd: "allowlist",
    default_motd: "Bedrock server",
};

type Online = Arc<dyn Fn() -> Vec<String> + Send + Sync>;
type Notify = Arc<dyn Fn(Change) + Send + Sync>;

pub struct Maintenance {
    server: ServerProcess,
    lang: Lang,
    /// İçerideki gerçek oyuncuların adları.
    online: Online,
    notify: RwLock<Option<Notify>>,
    warned: Mutex<HashSet<(NaiveDateTime, u32)>>,
    /// Açma/kapama aynı anda iki yerden (zamanlayıcı + kullanıcı) yapılmasın.
    switching: Mutex<()>,
}

fn parse_time(v: &Value) -> Option<NaiveDateTime> {
    v.as_str().and_then(|s| NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S").ok())
}

fn iso(t: Option<NaiveDateTime>) -> String {
    t.map(|t| t.format("%Y-%m-%dT%H:%M:%S").to_string()).unwrap_or_default()
}

/// Dosya yoksa boş liste. Var ama okunamıyorsa hata: boş sanılıp üzerine yazılırsa whitelist kaybolurdu.
fn read_list(path: &Path) -> Result<Vec<Value>> {
    let fail = |e: String| {
        Error::new("{file} okunamadı: {e}")
            .with("file", path.file_name().unwrap_or_default().to_string_lossy())
            .with("e", e)
    };
    match read_text(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(fail(e.to_string())),
        Ok(t) if t.trim().is_empty() => Ok(Vec::new()),
        Ok(t) => serde_json::from_str(&t).map_err(|e| fail(e.to_string())),
    }
}

fn write_list(path: &Path, list: &[Value]) -> Result<()> {
    let mut out = Vec::new();
    let fmt = serde_json::ser::PrettyFormatter::with_indent(b"  ");
    list.serialize(&mut serde_json::Serializer::with_formatter(&mut out, fmt)).expect("JSON yazımı");
    path.parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| write_atomic(path, &out))
        .map_err(|e| Error::new("Kaydedilemedi: {e}").with("e", e))
}

/// Whitelist kaydının kimliği.
fn who(e: &Value) -> Option<String> {
    ["uuid", "xuid", "name"].iter().find_map(|k| e[*k].as_str().filter(|s| !s.is_empty())).map(str::to_lowercase)
}

impl Maintenance {
    pub fn new(server: &ServerProcess, lang: &Lang, online: impl Fn() -> Vec<String> + Send + Sync + 'static) -> Self {
        Self {
            server: server.clone(),
            lang: lang.clone(),
            online: Arc::new(online),
            notify: RwLock::default(),
            warned: Mutex::default(),
            switching: Mutex::default(),
        }
    }

    pub fn set_notify(&self, f: impl Fn(Change) + Send + Sync + 'static) {
        *self.notify.write().unwrap() = Some(Arc::new(f));
    }

    // ---- durum
    fn path(&self) -> PathBuf {
        self.server.profile().path()
    }

    fn names(&self) -> &'static Names {
        if bedrock::is_bedrock(&self.path()) {
            &BEDROCK
        } else {
            &JAVA
        }
    }

    fn state(&self) -> Map<String, Value> {
        self.server.profile().get("maintenance_state").as_object().cloned().unwrap_or_default()
    }

    fn state_value(&self, key: &str) -> Value {
        self.state().shift_remove(key).unwrap_or(Value::Null)
    }

    pub fn active(&self) -> bool {
        truthy(&self.state_value("active"))
    }

    /// Kendiliğinden biteceği zaman; elle başlatılan bakımda yok.
    pub fn until(&self) -> Option<NaiveDateTime> {
        parse_time(&self.state_value("until"))
    }

    pub fn plan(&self) -> Plan {
        Plan::from_value(&self.server.profile().get("maintenance_schedule"))
    }

    pub fn set_plan(&self, p: &Plan) -> Result<()> {
        self.warned.lock().unwrap().clear();
        self.server.profile().set("maintenance_schedule", p.to_value())
    }

    fn last_window(&self) -> String {
        self.state_value("last_window").as_str().unwrap_or_default().to_owned()
    }

    /// Bu pencere zaten işlendi mi (bakım yapıldı ya da elle bitirildi)?
    fn handled(&self, start: NaiveDateTime) -> bool {
        self.last_window() == iso(Some(start))
    }

    /// Sıradaki otomatik bakımın başlangıcı.
    pub fn next_start(&self, now: NaiveDateTime) -> Option<NaiveDateTime> {
        let plan = self.plan();
        let w = plan.next_window(now)?;
        let w = if self.handled(w.0) { plan.next_window(w.1 + Duration::seconds(1))? } else { w };
        Some(w.0)
    }

    fn motd(&self) -> String {
        let [a, b] = MOTD.map(|m| self.lang.t(m));
        if bedrock::is_bedrock(&self.path()) {
            format!("{a} - {b}") // Bedrock sunucu adında renk kodu ve satır sonu yok
        } else {
            format!("§c§l{a}\\n§e{b}")
        }
    }

    fn list_file(&self) -> PathBuf {
        self.path().join(self.names().file)
    }

    fn list_backup(&self) -> PathBuf {
        self.path().join("backups").join("whitelist_maintenance.json")
    }

    // ---- zamanlayıcı
    /// Her saniye çağrılır.
    pub fn tick(&self, now: NaiveDateTime) -> Result<Option<Change>> {
        if self.active() {
            if self.until().is_none_or(|u| now < u) {
                return Ok(None);
            }
            self.disable()?;
            return Ok(Some(Change::Ended));
        }
        let plan = self.plan();
        let Some((start, end)) = plan.next_window(now) else { return Ok(None) };
        if self.handled(start) {
            return Ok(None);
        }
        let left = (start - now).num_milliseconds() as f64 / 1000.0;
        if left > 0.0 {
            for s in WARN_AT.into_iter().filter(|s| left <= f64::from(*s)) {
                let first = self.warned.lock().unwrap().insert((start, s));
                // uyarı zamanı kaçırıldıysa (Spypaper yeni açıldı) o uyarı geçilir
                if first && left > f64::from(s) - 2.0 {
                    playermsg::announce(&self.server, playermsg::warning("maint", s), &self.lang);
                }
            }
            return Ok(None);
        }
        self.enable(now, Some((start, end)))?;
        if plan.backup {
            self.backup_in_background();
        }
        Ok(Some(Change::Started))
    }

    // ---- aç / kapat
    /// Bakımı başlatır. `window`: planlı bakımın penceresi; elle başlatılınca None (kendiliğinden bitmez).
    /// Yedek almaz; arayüz [`Maintenance::backup_in_background`]'u çağırır.
    pub fn enable(&self, now: NaiveDateTime, window: Option<(NaiveDateTime, NaiveDateTime)>) -> Result<()> {
        let _only_one = self.switching.lock().unwrap_or_else(|e| e.into_inner());
        if self.active() {
            return Ok(());
        }
        let now = whole_second(now);
        // elle başlatıldıysa içinde bulunulan plan penceresi işlenmiş sayılır
        let started = window.or_else(|| self.plan().next_window(now).filter(|w| w.0 <= now)).map(|w| w.0);
        let n = self.names();
        let props = Properties::new(&self.path());
        let entries = read_list(&self.list_file())?;
        let mut st = json!({
            "active": true,
            "since": iso(Some(now)),
            "until": iso(window.map(|w| w.1)),
            "auto": window.is_some(),
            "last_window": started.map_or_else(|| self.last_window(), |s| iso(Some(s))),
            "whitelist": entries,
        });
        if props.exists() {
            st["motd"] = props.get(n.motd).unwrap_or_default().into();
            st["whitelist_was_on"] = props.get(n.prop).is_some_and(|v| v.eq_ignore_ascii_case("true")).into();
        }
        // durum diske yazılmadan whitelist'e dokunulmaz
        write_list(&self.list_backup(), &entries)?;
        self.server.profile().set("maintenance_state", st)?;
        write_list(&self.list_file(), &[])?;
        if props.exists() {
            props.save(&[(n.motd, &self.motd()), (n.prop, "true")])?;
        }
        if self.server.is_running() {
            let _ = self.server.send(&format!("{} reload", n.cmd));
            let _ = self.server.send(&format!("{} on", n.cmd));
            let ops = self.ops();
            for name in (self.online)().iter().filter(|p| !ops.contains(&p.to_lowercase())) {
                playermsg::kick(&self.server, name, KICK, &self.lang);
            }
        }
        self.tell(Change::Started);
        Ok(())
    }

    pub fn backup_in_background(&self) {
        let (server, lang) = (self.server.clone(), self.lang.clone());
        std::thread::spawn(move || {
            let p = server.profile();
            let keep = whole(&p.get("backup_keep")).unwrap_or(0).max(0) as usize;
            let pause = SavePause::begin(&server);
            let made = Backups::new(&p.path()).create("world_backup", keep, |_, _| {});
            drop(pause);
            if let Err(e) = made {
                let msg = Error::new("Yedek alınamadı: {err}").with("err", lang.text(&e));
                server.note(&lang.text(&msg));
            }
        });
    }

    /// Bakımı bitirir, her şeyi eski haline döndürür.
    pub fn disable(&self) -> Result<()> {
        let _only_one = self.switching.lock().unwrap_or_else(|e| e.into_inner());
        let st = self.state();
        if !st.get("active").is_some_and(truthy) {
            return Ok(());
        }
        let n = self.names();
        let mut merged = match st.get("whitelist").and_then(Value::as_array) {
            Some(a) => a.clone(),
            None => read_list(&self.list_backup())?,
        };
        let seen: HashSet<_> = merged.iter().filter_map(who).collect();
        // bakım sırasında elle eklenenler de kalsın
        let added = read_list(&self.list_file())?.into_iter().filter(|e| who(e).is_some_and(|w| !seen.contains(&w)));
        merged.extend(added);
        write_list(&self.list_file(), &merged)?;
        let was_on = st.get("whitelist_was_on").is_some_and(truthy);
        let props = Properties::new(&self.path());
        if props.exists() {
            let mut vals = vec![(n.prop, if was_on { "true" } else { "false" })];
            let old = st.get("motd").and_then(Value::as_str);
            if let Some(m) = old {
                let usable = !m.is_empty() && m != self.motd();
                vals.push((n.motd, if usable { m } else { n.default_motd }));
            }
            props.save(&vals)?;
        }
        if self.server.is_running() {
            let _ = self.server.send(&format!("{} reload", n.cmd));
            if !was_on {
                let _ = self.server.send(&format!("{} off", n.cmd));
            }
        }
        let last = st.get("last_window").cloned().unwrap_or_else(|| "".into());
        self.server.profile().set("maintenance_state", json!({ "active": false, "last_window": last }))?;
        let _ = fs::remove_file(self.list_backup());
        self.warned.lock().unwrap().clear();
        self.tell(Change::Ended);
        Ok(())
    }

    fn ops(&self) -> HashSet<String> {
        if bedrock::is_bedrock(&self.path()) {
            return HashSet::new(); // Bedrock'ta izin listesi operatörleri de dışarıda tutar
        }
        let list = read_list(&self.path().join("ops.json")).unwrap_or_default();
        list.iter().filter_map(|o| o["name"].as_str()).map(str::to_lowercase).collect()
    }

    fn tell(&self, c: Change) {
        let f = self.notify.read().unwrap().clone();
        if let Some(f) = f {
            f(c);
        }
    }

    /// Şimdi, elle başlatma için kısa yol.
    pub fn enable_now(&self) -> Result<()> {
        self.enable(local_now(), None)
    }
}
