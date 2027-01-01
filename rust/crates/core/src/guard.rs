//! Hile Koruması (core/guard.py). Spypaper sunucunun dışında çalışır; oyuncuların ağ paketlerini göremez, yalnızca
//! konsolu ve dosyaları görür:
//!   Cevher Gizleme: Paper'ın yerleşik anti-xray'i (config/paper-world-defaults.yml).
//!   Yetki Koruması: izinli listede olmayan biri OP olursa yetkiyi geri alır ve oyuncuyu atar.
//!   Savaş Hilesi Denetimi: GrimAC eklentisini kurar, açar, kapatır.
//!   Bot Doğrulaması: kaynak paketini gerçekten indirmeyen oyuncuyu atar (paketi Spypaper paylaşırken).
//! "Hilelere izin ver" açıkken hiçbiri çalışmaz.
use crate::error::Text;
use crate::modrinth::{self, Installed};
use crate::net::Net;
use crate::packhost::PackHost;
use crate::scheduler::local_now;
use crate::server::WeakServer;
use crate::settings::{truthy, whole};
use crate::util::{random_bytes, read_text, write_atomic};
use crate::{configs, playermsg, Error, Lang, Result, ServerProcess, ServerProfile};
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

const DIR: &str = "spypaper_guard";
const LOG: usize = 200;
/// Paket, oyuncu "logged in" olmadan önce (yapılandırma aşamasında) iner.
const EARLY: Duration = Duration::from_secs(300);
pub const ANTICHEAT: &str = "grimac";

static NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_.]{1,17}$").unwrap());

pub fn valid_name(name: &str) -> bool {
    NAME.is_match(name)
}

/// Profildeki ayarlar; eksikler varsayılandır, tanınmayanlar korunur.
#[derive(Debug, Clone)]
pub struct Settings(Map<String, Value>);

impl Settings {
    pub fn of(p: &ServerProfile) -> Self {
        let mut all = json!({
            "allow_cheats": false, "xray": false, "xray_engine": 1, "xray_undo": {}, "op": false, "op_allowed": [],
            "combat": false, "captcha": false, "captcha_grace": 15, "captcha_skip_bedrock": true,
        });
        let m = all.as_object_mut().unwrap();
        m.extend(p.get("guard").as_object().cloned().unwrap_or_default());
        Self(std::mem::take(m))
    }

    pub fn on(&self, key: &str) -> bool {
        truthy(&self.0[key])
    }

    pub fn number(&self, key: &str) -> i64 {
        whole(&self.0[key]).unwrap_or(0)
    }

    pub fn value(&self, key: &str) -> &Value {
        &self.0[key]
    }

    pub fn allowed(&self) -> Vec<String> {
        let all = self.0["op_allowed"].as_array().map_or(&[][..], Vec::as_slice);
        all.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect()
    }
}

pub fn set(p: &ServerProfile, changes: &[(&str, Value)]) -> Result<()> {
    let mut s = Settings::of(p).0;
    s.extend(changes.iter().map(|(k, v)| ((*k).to_owned(), v.clone())));
    p.set("guard", Value::Object(s))
}

pub(crate) fn active(p: &ServerProfile, module: &str) -> bool {
    let s = Settings::of(p);
    s.on(module) && !s.on("allow_cheats")
}

// ------------------------------------------------------------------ Cevher Gizleme
const XRAY_FILE: &str = "config/paper-world-defaults.yml";
/// Dünyanın tavanı: Paper'ın varsayılanı 64, dağlardaki kömür, demir, bakır ve zümrüt açıkta kalır.
const XRAY_TOP: i64 = 320;
/// Varsayılan listede olmayanlar.
const XRAY_NETHER: [&str; 3] = ["ancient_debris", "nether_gold_ore", "nether_quartz_ore"];

fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// `anti-xray:` bölümünün doğrudan alt satırları.
fn xray_block(lines: &[String]) -> Vec<usize> {
    let Some(start) = lines.iter().position(|l| l.trim() == "anti-xray:") else { return Vec::new() };
    let base = indent(&lines[start]);
    let (mut child, mut out) = (None, Vec::new());
    for (i, l) in lines.iter().enumerate().skip(start + 1) {
        if l.trim().is_empty() || l.trim_start().starts_with('#') {
            continue;
        }
        let n = indent(l);
        if n <= base {
            break;
        }
        if *child.get_or_insert(n) == n {
            out.push(i);
        }
    }
    out
}

fn key_line(lines: &[String], key: &str) -> Option<usize> {
    xray_block(lines).into_iter().find(|i| lines[*i].trim_start().starts_with(&format!("{key}:")))
}

fn plain_value(line: &str) -> &str {
    line.split_once(':').map_or("", |(_, v)| v.split('#').next().unwrap_or("").trim())
}

fn set_value(line: &str, v: &str) -> String {
    let (head, rest) = line.split_once(':').unwrap_or((line, ""));
    let comment = rest.find(" #").map_or("", |i| &rest[i..]);
    format!("{head}: {v}{comment}")
}

/// `hidden-blocks` listesinin öğe satırları; satır içi liste (`[a, b]`) ya da boşsa boş.
fn hidden(lines: &[String]) -> Vec<usize> {
    let Some(key) = key_line(lines, "hidden-blocks").filter(|k| plain_value(&lines[*k]).is_empty()) else {
        return Vec::new();
    };
    let base = indent(&lines[key]);
    let mut out = Vec::new();
    for (i, l) in lines.iter().enumerate().skip(key + 1) {
        if l.trim().is_empty() || l.trim_start().starts_with('#') {
            continue;
        }
        if !l.trim_start().starts_with("- ") || indent(l) < base {
            break;
        }
        out.push(i);
    }
    out
}

fn block_id(line: &str) -> String {
    let id = line.trim().trim_start_matches("- ").split('#').next().unwrap_or("").trim();
    id.trim_matches(['\'', '"']).replace("minecraft:", "")
}

/// Hafif motorda kapsamı genişletir (bütün yükseklikler ve Nether cevherleri), değilse eklediklerini geri alır. Hafif
/// motor cevheri boyuta göre taş ya da netherrack yaptığından tek liste iki boyutta da doğrudur. Güçlü motor bu
/// listeden sahte cevher ürettiği için ona dokunulmaz. Dönen: yeni geri alma bilgisi.
fn strength(lines: &mut Vec<String>, light: bool, undo: &Value) -> Value {
    let mut undo = undo.as_object().cloned().unwrap_or_default();
    if let Some(i) = key_line(lines, "max-block-height") {
        if let Ok(now) = plain_value(&lines[i]).parse::<i64>() {
            if light && now < XRAY_TOP {
                undo.insert("height".into(), now.into());
                lines[i] = set_value(&lines[i], &XRAY_TOP.to_string());
            } else if let Some(old) = undo.get("height").filter(|_| !light).and_then(Value::as_i64) {
                if now == XRAY_TOP {
                    // arada elle değiştirildiyse dokunma
                    lines[i] = set_value(&lines[i], &old.to_string());
                }
                undo.shift_remove("height");
            }
        }
    }
    let items = hidden(lines);
    let Some(last) = items.last().copied() else { return Value::Object(undo) };
    let mut added: Vec<String> =
        undo.get("blocks").and_then(|b| serde_json::from_value(b.clone()).ok()).unwrap_or_default();
    if light {
        let have: HashSet<String> = items.iter().map(|i| block_id(&lines[*i])).collect();
        let pad = " ".repeat(indent(&lines[last]));
        let new: Vec<&str> = XRAY_NETHER.into_iter().filter(|b| !have.contains(*b)).collect();
        lines.splice(last + 1..last + 1, new.iter().map(|b| format!("{pad}- {b}")));
        added.extend(new.iter().map(|b| (*b).to_owned()));
        added.sort();
        added.dedup();
        undo.insert("blocks".into(), json!(added));
    } else {
        for i in items.into_iter().rev().filter(|i| added.contains(&block_id(&lines[*i]))).collect::<Vec<_>>() {
            lines.remove(i);
        }
        undo.shift_remove("blocks");
    }
    Value::Object(undo)
}

fn xray_lines(server: &Path) -> Option<Vec<String>> {
    let f = configs::read(server, XRAY_FILE).ok()?;
    Some(f.text.split('\n').map(str::to_owned).collect())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Xray {
    pub on: bool,
    pub engine: i64,
    /// Hafif motor açık ama kapsamı dar (eski Spypaper'la açılmış).
    pub weak: bool,
}

/// Ayar dosyasındaki durum; Paper/Purpur değilse ya da sunucu hiç başlatılmadıysa `None`.
pub fn xray_state(server: &Path) -> Option<Xray> {
    let mut lines = xray_lines(server)?;
    let value = |k: &str| key_line(&lines, k).map(|i| plain_value(&lines[i]).to_lowercase());
    let on = value("enabled")? == "true";
    let engine = value("engine-mode").and_then(|v| v.parse().ok()).unwrap_or(1);
    let before = lines.clone();
    strength(&mut lines, true, &Value::Null);
    Some(Xray { on, engine, weak: on && engine == 1 && lines != before })
}

/// Açar, kapatır ve motoru seçer. Dönen değer profilde (`xray_undo`) saklanır.
pub fn set_xray(server: &Path, on: bool, engine: i64, undo: &Value) -> Result<Value> {
    let missing = || {
        Error::new("config/paper-world-defaults.yml bulunamadı. Cevher gizleme yalnızca Paper ve Purpur'da var; sunucuyu bir kez başlatıp kapat.")
    };
    let mut lines = xray_lines(server).ok_or_else(missing)?;
    let broken = || Error::new("Ayar dosyasında anti-xray bölümü bulunamadı.");
    let i = key_line(&lines, "enabled").ok_or_else(broken)?;
    lines[i] = set_value(&lines[i], if on { "true" } else { "false" });
    if let Some(i) = key_line(&lines, "engine-mode") {
        lines[i] = set_value(&lines[i], &engine.to_string());
    }
    let undo = strength(&mut lines, on && engine == 1, undo);
    configs::save(server, XRAY_FILE, &lines.join("\n"), "")?;
    Ok(undo)
}

// ------------------------------------------------------------------ Savaş Hilesi Denetimi
/// Kurulu anti-hile eklentisi: (dosya, açık mı).
pub fn anticheat(folder: &Path) -> Option<(String, bool)> {
    let mut all: Vec<String> =
        fs::read_dir(folder).ok()?.flatten().filter_map(|e| e.file_name().into_string().ok()).collect();
    all.sort();
    all.into_iter().find_map(|n| {
        let low = n.to_lowercase();
        let on = low.ends_with(".jar");
        (low.contains("grim") && (on || low.ends_with(".jar.disabled"))).then_some((n, on))
    })
}

pub fn set_anticheat(folder: &Path, on: bool) -> Result<()> {
    let Some((name, now)) = anticheat(folder).filter(|a| a.1 != on) else { return Ok(()) };
    let new = if now { format!("{name}.disabled") } else { name[..name.len() - ".disabled".len()].to_owned() };
    fs::rename(folder.join(&name), folder.join(new)).map_err(|e| Error::new("İşlem başarısız: {e}").with("e", e))
}

pub fn install_anticheat(
    net: &Net,
    folder: &Path,
    loaders: &[String],
    mc: &str,
    progress: &mut dyn FnMut(u64, u64) -> bool,
) -> Result<Installed> {
    let all = modrinth::versions(net, ANTICHEAT, loaders, mc)?;
    let none = || Error::new("Bu sunucu sürümü için uyumlu bir anti-hile sürümü bulunamadı ({v}).").with("v", mc);
    modrinth::install(net, folder, all.first().ok_or_else(none)?, loaders, mc, progress)
}

// ------------------------------------------------------------------ Bot Doğrulaması
/// Pakete rastgele bir dosya ekler: özeti değişir, oyuncular yeniden indirmek zorunda kalır (önbellekteki eski paketle
/// doğrulama atlatılamaz).
pub fn stamp_pack(zip: &Path) -> Result<()> {
    const STAMP: &str = "spypaper_verify.txt";
    let fail = |e: std::io::Error| Error::new("İşlem başarısız: {e}").with("e", e);
    let work = || -> std::io::Result<()> {
        let mut src = ZipArchive::new(fs::File::open(zip)?)?;
        let mut out = ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for i in 0..src.len() {
            let f = src.by_index_raw(i)?;
            if f.name() != STAMP {
                out.raw_copy_file(f)?;
            }
        }
        out.start_file(STAMP, SimpleFileOptions::default())?;
        out.write_all(random_bytes::<16>().iter().map(|b| format!("{b:02x}")).collect::<String>().as_bytes())?;
        let data = out.finish()?.into_inner();
        drop(src);
        write_atomic(zip, &data)
    };
    work().map_err(fail)
}

/// Aynı istemci mi: aynı IP ya da ikisi de bu bilgisayar (oyuncu sunucuyla aynı bilgisayardaysa oyuna 127.0.0.1'den,
/// pakete ev ağı adresinden gelir).
fn same_client(a: IpAddr, b: IpAddr, local: &[IpAddr]) -> bool {
    let (a, b) = (a.to_canonical(), b.to_canonical());
    let mine = |x: IpAddr| x.is_loopback() || local.contains(&x);
    a == b || (mine(a) && mine(b))
}

/// Bu bilgisayarın dışarıya çıkan yerel adresi (UDP bağlanması paket göndermez).
fn local_addresses() -> Vec<IpAddr> {
    let ip = |bind: &str, to: &str| {
        let s = std::net::UdpSocket::bind(bind).ok()?;
        s.connect(to).ok()?;
        Some(s.local_addr().ok()?.ip())
    };
    [ip("0.0.0.0:0", "8.8.8.8:9"), ip("[::]:0", "[2001:4860:4860::8888]:9")].into_iter().flatten().collect()
}

// ------------------------------------------------------------------ servis
struct Waiting {
    name: String,
    ip: IpAddr,
    since: Instant,
    until: Instant,
}

#[derive(Default)]
struct St {
    last_ops: Option<Instant>,
    waiting: HashMap<String, Waiting>,
    /// Bir giriş doğrulamış indirmeler.
    used: HashSet<u64>,
}

type IsBot = Box<dyn Fn(&str) -> bool + Send + Sync>;

struct Inner {
    server: WeakServer,
    profile: ServerProfile,
    lang: Lang,
    host: PackHost,
    st: Mutex<St>,
    /// verified.json ve ops.json okunup yazılırken.
    files: Mutex<()>,
    is_bot: Mutex<Option<IsBot>>,
}

/// Sunucu başına; konsolu ve gönderilen komutları dinler.
#[derive(Clone)]
pub struct Guard(Arc<Inner>);

impl Guard {
    pub fn new(server: &ServerProcess, lang: &Lang, host: &PackHost) -> Self {
        let me = Self(Arc::new(Inner {
            server: server.downgrade(),
            profile: server.profile().clone(),
            lang: lang.clone(),
            host: host.clone(),
            st: Mutex::default(),
            files: Mutex::default(),
            is_bot: Mutex::default(),
        }));
        let g = me.clone();
        server.on_line(move |l| g.line(l));
        let g = me.clone();
        server.on_send(move |c| g.sent(c));
        me
    }

    /// Panelin soktuğu botlar doğrulanmaz ve atılmaz.
    pub fn set_is_bot(&self, f: impl Fn(&str) -> bool + Send + Sync + 'static) {
        *self.0.is_bot.lock().unwrap() = Some(Box::new(f));
    }

    fn is_bot(&self, name: &str) -> bool {
        self.0.is_bot.lock().unwrap().as_ref().is_some_and(|f| f(name))
    }

    fn dir(&self) -> PathBuf {
        self.0.profile.path().join(DIR)
    }

    // ---- olay kaydı
    fn log(&self, kind: &str, text: &Text) {
        let line = format!("{} [{kind}] {}\n", local_now().format("%Y-%m-%d %H:%M:%S"), self.0.lang.text(text));
        let _ = fs::create_dir_all(self.dir());
        let file = fs::OpenOptions::new().create(true).append(true).open(self.dir().join("guard.log"));
        let _ = file.and_then(|mut f| f.write_all(line.as_bytes()));
    }

    /// Son olaylar, eskiden yeniye.
    pub fn events(&self) -> Vec<String> {
        use std::io::{Seek, SeekFrom};
        let tail = || -> std::io::Result<String> {
            let mut f = fs::File::open(self.dir().join("guard.log"))?;
            let from = f.metadata()?.len().saturating_sub(64 * 1024);
            f.seek(SeekFrom::Start(from))?;
            let mut raw = Vec::new();
            f.read_to_end(&mut raw)?;
            let text = String::from_utf8_lossy(&raw).into_owned();
            Ok(if from > 0 { text.split_once('\n').map_or(String::new(), |x| x.1.to_owned()) } else { text })
        };
        let text = tail().unwrap_or_default();
        let all: Vec<&str> = text.lines().collect();
        all[all.len().saturating_sub(LOG)..].iter().map(|l| (*l).to_owned()).collect()
    }

    // ---- konsol
    fn line(&self, line: &str) {
        static OP: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"Made ([A-Za-z0-9_.]{1,17}) a server operator").unwrap());
        static LOGIN: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"(?:\]: |^)([A-Za-z0-9_.]{1,17})\[/(.+?):([0-9]+)\] logged in").unwrap());
        if line.contains(" a server operator") && OP.is_match(line) && active(&self.0.profile, "op") {
            self.check_ops();
        } else if let Some(c) = line.contains("] logged in").then(|| LOGIN.captures(line)).flatten() {
            let ip = c[2].trim_matches(['[', ']']).split('%').next().unwrap_or("").parse();
            if let (Ok(ip), true) = (ip, active(&self.0.profile, "captcha")) {
                self.login(&c[1], ip);
            }
        }
    }

    /// Panelden gönderilen op/deop izinli listeyi günceller: sunucu sahibinin kararıdır.
    fn sent(&self, command: &str) {
        static CMD: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"(?i)^/?(?:minecraft:)?(de)?op\s+([A-Za-z0-9_.]{1,17})\s*$").unwrap());
        let Some(c) = CMD.captures(command.trim()) else { return };
        let mut list = Settings::of(&self.0.profile).allowed();
        list.retain(|n| !n.eq_ignore_ascii_case(&c[2]));
        if c.get(1).is_none() {
            list.push(c[2].to_owned());
        }
        let _ = set(&self.0.profile, &[("op_allowed", json!(list))]);
    }

    /// Her saniye: 5 saniyede bir ops.json (eklenti ya da komut bloğuyla verilen yetki) ve süresi dolan doğrulamalar.
    pub fn tick(&self) {
        let Some(server) = self.0.server.upgrade().filter(ServerProcess::is_running) else {
            self.0.st.lock().unwrap().waiting.clear();
            return;
        };
        let now = Instant::now();
        let due: Vec<Waiting> = {
            let mut st = self.0.st.lock().unwrap();
            let keys: Vec<String> = st.waiting.iter().filter(|(_, w)| now >= w.until).map(|(k, _)| k.clone()).collect();
            keys.iter().filter_map(|k| st.waiting.remove(k)).collect()
        };
        for w in due {
            self.expire(&server, &w);
        }
        let check = self.0.st.lock().unwrap().last_ops.is_none_or(|t| now.duration_since(t) >= Duration::from_secs(5));
        if check && active(&self.0.profile, "op") {
            self.0.st.lock().unwrap().last_ops = Some(now);
            self.check_ops();
        }
    }

    // ---- Yetki Koruması
    fn ops(&self) -> Vec<String> {
        let text = read_text(&self.0.profile.path().join("ops.json")).unwrap_or_default();
        let list: Vec<Value> = serde_json::from_str(&text).unwrap_or_default();
        list.iter().filter_map(|o| o["name"].as_str()).filter(|n| !n.is_empty()).map(str::to_owned).collect()
    }

    /// Şu anki OP'ları izinli sayar; yeni liste.
    pub fn allow_current(&self) -> Result<Vec<String>> {
        let mut list = Settings::of(&self.0.profile).allowed();
        let more: Vec<String> =
            self.ops().into_iter().filter(|o| !list.iter().any(|n| n.eq_ignore_ascii_case(o))).collect();
        list.extend(more);
        list.sort_by_key(|n| n.to_lowercase());
        set(&self.0.profile, &[("op_allowed", json!(list))])?;
        Ok(list)
    }

    fn check_ops(&self) {
        let Some(server) = self.0.server.upgrade() else { return };
        let _one = self.0.files.lock().unwrap_or_else(|e| e.into_inner());
        let allowed = Settings::of(&self.0.profile).allowed();
        for name in self.ops() {
            if allowed.iter().any(|n| n.eq_ignore_ascii_case(&name)) || !valid_name(&name) || self.is_bot(&name) {
                continue;
            }
            // `sent` izinli listeyi değiştirmesin diye listede olmayan ad zaten çıkarılmış sayılır
            let _ = server.send(&format!("deop {name}"));
            playermsg::kick(&server, &name, "İzinsiz yönetici yetkisi algılandı.", &self.0.lang);
            self.log("op", &Text::new("İzinsiz OP geri alındı ve oyuncu atıldı: {name}").with("name", &name));
        }
    }

    // ---- Bot Doğrulaması
    fn verified_map(&self) -> Map<String, Value> {
        let text = read_text(&self.dir().join("verified.json")).unwrap_or_default();
        let v: Value = serde_json::from_str(&text).unwrap_or_default();
        v["players"].as_object().cloned().unwrap_or_default()
    }

    /// Doğrulanmış oyuncuların adları.
    pub fn verified(&self) -> Vec<String> {
        let names = self.verified_map().into_iter().map(|(k, v)| v["name"].as_str().map_or(k, str::to_owned));
        let sorted: BTreeMap<String, String> = names.map(|n| (n.to_lowercase(), n)).collect();
        sorted.into_values().collect()
    }

    fn change_verified(&self, f: impl FnOnce(&mut Map<String, Value>)) -> Result<()> {
        let _one = self.0.files.lock().unwrap_or_else(|e| e.into_inner());
        let mut m = self.verified_map();
        f(&mut m);
        let text = serde_json::to_vec_pretty(&json!({"players": m})).expect("JSON yazımı");
        fs::create_dir_all(self.dir())
            .and_then(|()| write_atomic(&self.dir().join("verified.json"), &text))
            .map_err(|e| Error::new("Kaydedilemedi: {e}").with("e", e))
    }

    fn mark(&self, name: &str, how: &str) -> Result<()> {
        let v = json!({"name": name, "date": local_now().format("%Y-%m-%d").to_string(), "how": how});
        self.change_verified(|m| drop(m.insert(name.to_lowercase(), v)))
    }

    pub fn verify(&self, name: &str) -> Result<()> {
        if !valid_name(name) {
            return Err(Error::new("Geçersiz oyuncu adı: {name}").with("name", name));
        }
        self.mark(name, "manual")?;
        self.log("captcha", &Text::new("Elle doğrulandı: {name}").with("name", name));
        Ok(())
    }

    pub fn unverify(&self, name: &str) -> Result<()> {
        self.change_verified(|m| drop(m.shift_remove(&name.to_lowercase())))
    }

    fn login(&self, name: &str, ip: IpAddr) {
        let s = Settings::of(&self.0.profile);
        // Bedrock oyuncuları (Floodgate öneki) Java paketi indiremez
        let skip = s.on("captcha_skip_bedrock") && name.starts_with('.');
        if skip || self.verified_map().contains_key(&name.to_lowercase()) || self.is_bot(name) {
            return;
        }
        let now = Instant::now();
        let w = Waiting {
            name: name.to_owned(),
            ip,
            since: now.checked_sub(EARLY).unwrap_or(now),
            until: now + Duration::from_secs(s.number("captcha_grace").clamp(3, 600) as u64),
        };
        if !self.passed(&w) {
            self.0.st.lock().unwrap().waiting.insert(name.to_lowercase(), w);
        }
    }

    /// Aynı IP'den harcanmamış bir indirme varsa doğrular. Bir indirme yalnızca bir girişi doğrular: aynı IP'den gelen
    /// bot sürüsü tek indirmeyle geçemez.
    fn passed(&self, w: &Waiting) -> bool {
        let (all, local) = (self.0.host.downloads(self.0.profile.id()), local_addresses());
        let hit = {
            let mut st = self.0.st.lock().unwrap();
            let fresh = |d: &&crate::packhost::Download| d.at >= w.since && same_client(w.ip, d.ip, &local);
            let hit = all.iter().filter(fresh).map(|d| d.id).find(|id| !st.used.contains(id));
            hit.is_some_and(|id| st.used.insert(id))
        };
        if hit {
            let _ = self.mark(&w.name, "pack");
            self.log("captcha", &Text::new("Doğrulandı: {name}").with("name", &w.name));
        }
        hit
    }

    fn expire(&self, server: &ServerProcess, w: &Waiting) {
        let done = self.verified_map().contains_key(&w.name.to_lowercase());
        if !active(&self.0.profile, "captcha") || done || self.passed(w) {
            return;
        }
        let why = "Doğrulama başarısız: sunucunun kaynak paketi indirilmedi. Paketi kabul edip tekrar bağlan.";
        playermsg::kick(server, &w.name, why, &self.0.lang);
        self.log("captcha", &Text::new("Kaynak paketini indirmediği için atıldı: {name}").with("name", &w.name));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{i18n::Translator, Settings as Config};

    const PAPER: &str = "# a\nanticheat:\n  anti-xray:\n    # not\n    enabled: false # kapalı\n    engine-mode: 1\n    hidden-blocks:\n    - copper_ore\n    - minecraft:iron_ore\n    max-block-height: 64\n    replacement-blocks: []\n  x: 1\n";

    fn setup(dir: &Path) -> (ServerProfile, ServerProcess, PackHost, Guard) {
        let p = Config::open(dir.join("config.json")).unwrap().add_server(dir.to_str().unwrap(), "A").unwrap();
        let (server, host) = (ServerProcess::new(p.clone()), PackHost::default());
        let g = Guard::new(&server, &Lang::new(Translator::build("tr", &|_| Vec::new())), &host);
        (p, server, host, g)
    }

    #[test]
    fn anti_xray_is_widened_and_restored() {
        let d = tempfile::tempdir().unwrap();
        let sp = d.path();
        assert!(xray_state(sp).is_none() && set_xray(sp, true, 1, &Value::Null).is_err());
        fs::create_dir_all(sp.join("config")).unwrap();
        fs::write(sp.join(XRAY_FILE), PAPER).unwrap();
        assert_eq!(xray_state(sp), Some(Xray { on: false, engine: 1, weak: false }));
        let undo = set_xray(sp, true, 1, &Value::Null).unwrap();
        let t = fs::read_to_string(sp.join(XRAY_FILE)).unwrap();
        for w in [
            "enabled: true # kapalı\n",
            "max-block-height: 320\n",
            "    - minecraft:iron_ore\n    - ancient_debris\n",
            "  x: 1\n",
        ] {
            assert!(t.contains(w), "{w}\n{t}");
        }
        assert_eq!(xray_state(sp), Some(Xray { on: true, engine: 1, weak: false }));
        let same = set_xray(sp, true, 1, &undo).unwrap();
        assert_eq!((same.clone(), fs::read_to_string(sp.join(XRAY_FILE)).unwrap()), (undo, t));
        assert_eq!(set_xray(sp, false, 1, &same).unwrap(), json!({}));
        assert_eq!(fs::read_to_string(sp.join(XRAY_FILE)).unwrap(), PAPER);
        fs::write(sp.join(XRAY_FILE), PAPER.replace("enabled: false", "enabled: true")).unwrap();
        assert!(xray_state(sp).unwrap().weak);
    }

    #[test]
    fn panel_ops_are_allowed_and_players_are_verified_by_download() {
        let d = tempfile::tempdir().unwrap();
        let (p, server, host, g) = setup(d.path());
        fs::write(d.path().join("ops.json"), r#"[{"name": "Ali"}, {"name": "veli"}]"#).unwrap();
        assert_eq!(g.allow_current().unwrap(), ["Ali", "veli"]);
        g.sent("/op Can");
        g.sent("deop ali");
        g.sent("say op Ayse");
        assert_eq!(Settings::of(&p).allowed(), ["veli", "Can"]);

        set(&p, &[("captcha", true.into())]).unwrap();
        let login = |n: &str, ip: &str| {
            g.line(&format!("[10:00:00 INFO]: {n}[/{ip}:5000] logged in with entity id 1 at (0, 0, 0)"))
        };
        host.record(p.id(), "10.0.0.5".parse().unwrap());
        login("Ali", "10.0.0.5");
        login("Veli", "10.0.0.5"); // aynı indirme ikinci kişiyi doğrulamaz
        login(".Bedrock", "10.0.0.9");
        g.line("[10:00:00 INFO]: <Hile> x[/10.0.0.5:1] logged in");
        assert_eq!(g.verified(), ["Ali"]);
        let waiting: Vec<String> = g.0.st.lock().unwrap().waiting.keys().cloned().collect();
        assert_eq!(waiting, ["veli"]);
        host.record(p.id(), "::1".parse().unwrap());
        login("Yerel", "127.0.0.1");
        g.verify("Elle").unwrap();
        assert!(g.verify("a b").is_err());
        g.unverify("ALI").unwrap();
        assert_eq!(g.verified(), ["Elle", "Yerel"]);
        assert!(g.events().len() == 3 && g.events()[2].contains("Elle"));
        set(&p, &[("allow_cheats", true.into())]).unwrap();
        login("Yeni", "10.0.0.77");
        assert_eq!(g.0.st.lock().unwrap().waiting.len(), 1);
        drop(server);
        assert!(g.0.server.upgrade().is_none());
    }

    #[test]
    fn stamping_changes_the_pack_but_keeps_its_files() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("p.zip");
        let mut z = ZipWriter::new(fs::File::create(&file).unwrap());
        z.start_file("pack.mcmeta", SimpleFileOptions::default()).unwrap();
        z.write_all(b"{}").unwrap();
        z.finish().unwrap();
        let mut seen = vec![fs::read(&file).unwrap()];
        for _ in 0..2 {
            stamp_pack(&file).unwrap();
            let now = fs::read(&file).unwrap();
            assert!(!seen.contains(&now));
            seen.push(now);
        }
        let mut z = ZipArchive::new(fs::File::open(&file).unwrap()).unwrap();
        assert_eq!(z.len(), 2);
        let mut t = String::new();
        z.by_name("pack.mcmeta").unwrap().read_to_string(&mut t).unwrap();
        assert_eq!(t, "{}");
    }

    #[test]
    fn the_anticheat_plugin_is_switched_by_renaming() {
        let d = tempfile::tempdir().unwrap();
        assert!(anticheat(d.path()).is_none());
        fs::write(d.path().join("GrimAC-2.3.jar"), "").unwrap();
        set_anticheat(d.path(), false).unwrap();
        assert_eq!(anticheat(d.path()), Some(("GrimAC-2.3.jar.disabled".into(), false)));
        set_anticheat(d.path(), true).unwrap();
        assert_eq!(anticheat(d.path()), Some(("GrimAC-2.3.jar".into(), true)));
    }
}
