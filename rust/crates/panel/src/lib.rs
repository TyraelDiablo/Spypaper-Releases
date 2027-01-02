//! Panelin arayüzle konuşan katmanı.
//!
//! Arayüz (rust/ui) ne pencerede ne tarayıcıda Rust'ı doğrudan tanır: `call(yöntem, parametreler)` ile istek yapar,
//! `subscribe()` ile olayları dinler. Masaüstü (Tauri) ve penceresiz sürüm (HTTP) bu ikisini taşımaktan başka iş yapmaz;
//! kilit, PIN ve güvenli mod denetimi burada olduğu için ikisinde de aynıdır.
pub mod assets;
mod bds;
mod bots;
mod bus;
mod call;
mod content;
mod copies;
mod create;
mod danger;
mod dashboard;
mod discord;
mod esplora;
mod extras;
mod files;
mod game;
mod javas;
mod jobs;
mod logs;
mod map;
mod maps;
mod mods;
mod network;
mod people;
mod props;
mod protect;
mod proxy;
mod remote;
mod role;
mod slot;
mod system;
mod tasks;
mod teams;
mod upgrade;
mod upkeep;
pub mod web;

use bus::Bus;
pub use bus::BusEvent;
use serde_json::{json, Value};
use slot::{Console, Slot, Usage};
use spypaper_core::auth::{Limiter, PanelAuth};
use spypaper_core::bedrock_map::MapWeb;
use spypaper_core::gdrive::Drive;
use spypaper_core::i18n::{Translator, LANGUAGES};
use spypaper_core::net::Net;
use spypaper_core::packhost::{self, PackHost};
use spypaper_core::tunnel::{Game, Tunnel};
use spypaper_core::{playermsg, App, Error, Lang, ServerProfile, Settings};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Condvar, Mutex, OnceLock, Weak};
use std::thread;
use std::time::{Duration, Instant};

pub use call::{Code, Fail};
pub use mods::decode;
pub use role::Role;
pub use system::own_folder;

/// Kaynak grafiğinin uzunluğu: 2 saniye × 300 = 10 dakika.
const USAGE_KEEP: usize = 300;
const USAGE_EVERY: Duration = Duration::from_secs(2);
/// Çok satır yazan sunucuda satırlar tek tek değil, bu aralıkla topluca gönderilir.
const LINE_BATCH: Duration = Duration::from_millis(40);

/// Bir pencere ya da tarayıcı oturumu: panel kilidini ve hangi sunucuların PIN'ini açtığını hatırlar.
#[derive(Default)]
pub struct Session {
    unlocked: bool,
    /// Uzak cihazın yetkisi; masaüstünde ve konsol koduyla girende tam.
    pub(crate) role: Role,
    /// Uyku modunda: PIN ya da panel doğrulaması girilene kadar hiçbir şey gösterilmez.
    asleep: bool,
    /// Doğrulama ayarlarını değiştirebilir (şifre az önce girildi).
    trusted: Option<Instant>,
    /// Bağlanmakta olan kimlik doğrulama uygulamasının anahtarı.
    totp: String,
    pins: HashSet<String>,
    /// Tehlikeli Bölge'si açılmış sunucular ve son kullanım.
    danger: HashMap<String, Instant>,
}

#[derive(Clone)]
pub struct Panel(Arc<Inner>);

struct Inner {
    settings: Settings,
    /// Spypaper'ın klasörü: Translation/, Languages/, java/.
    base: PathBuf,
    lang: Lang,
    slots: Mutex<HashMap<String, Arc<Slot>>>,
    bus: Bus,
    /// Yanlış şifre, kod ve PIN denemeleri; bütün oturumlar için ortaktır.
    limiter: Mutex<Limiter>,
    /// İndirme ve kurulum gibi uzun işler.
    jobs: jobs::Jobs,
    /// Kaynak paketi paylaşımı ve playit tüneli bütün sunucular için ortaktır.
    packs: PackHost,
    map_web: MapWeb,
    tunnel: Tunnel,
    /// Google Drive bağlantısı bütün sunucular için ortaktır.
    drive: Drive,
    remote: Mutex<Option<remote::Running>>,
    /// En son alınan hazır harita listesi; kurulurken adres ve özet buradan okunur.
    maps: Mutex<Vec<Value>>,
    /// Masaüstü penceresinde mi çalışıyor?
    desktop: AtomicBool,
    /// Sunucu -> oyunculara verilecek tünel adresleri.
    addresses: Mutex<HashMap<String, Vec<(Game, String)>>>,
    /// Testlerde indirme sitelerinin yerine geçen sunucu.
    mirror: OnceLock<String>,
    /// Yeni konsol satırı var mı?
    dirty: (Mutex<bool>, Condvar),
}

impl Panel {
    pub fn new(settings: Settings) -> Self {
        let base = settings.path().parent().map(Path::to_owned).unwrap_or_default();
        let inner = Inner {
            lang: Lang::new(translator(&text_of(&settings, "language"), &base)),
            tunnel: Tunnel::new(&base),
            drive: Drive::new(&base),
            remote: Mutex::default(),
            packs: PackHost::default(),
            map_web: MapWeb::default(),
            maps: Mutex::default(),
            desktop: AtomicBool::default(),
            addresses: Mutex::default(),
            base,
            settings,
            slots: Mutex::default(),
            bus: Bus::default(),
            limiter: Mutex::default(),
            jobs: Default::default(),
            mirror: OnceLock::new(),
            dirty: Default::default(),
        };
        let me = Self(Arc::new(inner));
        me.background(LINE_BATCH, |p| {
            {
                let (flag, wake) = &p.dirty;
                let mut d = flag.lock().unwrap();
                while !*d {
                    let (g, timeout) = wake.wait_timeout(d, Duration::from_secs(1)).unwrap();
                    d = g;
                    if timeout.timed_out() {
                        return; // panel kapandıysa iş parçacığı da bitebilsin
                    }
                }
                *d = false;
            }
            p.flush_lines();
        });
        me.background(USAGE_EVERY, Inner::sample);
        me
    }

    /// `step`i `every` arayla yineler; panel bırakılınca biter.
    fn background(&self, every: Duration, step: impl Fn(&Inner) + Send + 'static) {
        let weak: Weak<Inner> = Arc::downgrade(&self.0);
        thread::spawn(move || {
            while let Some(p) = weak.upgrade() {
                step(&p);
                drop(p);
                thread::sleep(every);
            }
        });
    }

    /// Bütün sunucuların servislerini başlatır: görevler, bakım ve çökme bekçisi arayüz kapalıyken de çalışır.
    /// Açık kalmış sunuculara yeniden bağlanılır.
    pub fn start(&self) {
        for p in self.0.settings.servers() {
            self.slot(&p);
        }
        remote::resume(self);
    }

    pub fn settings(&self) -> &Settings {
        &self.0.settings
    }

    pub(crate) fn base(&self) -> &Path {
        &self.0.base
    }

    pub fn lang(&self) -> &Lang {
        &self.0.lang
    }

    #[doc(hidden)]
    pub fn use_mirror(&self, base: &str) {
        let _ = self.0.mirror.set(base.to_owned());
    }

    pub(crate) fn net(&self) -> Net {
        self.0.net()
    }

    pub fn subscribe(&self) -> Receiver<BusEvent> {
        self.0.bus.subscribe()
    }

    /// Masaüstü penceresinin oturumu: "Spypaper açılırken sor" kapalıysa kilitsiz başlar.
    pub fn desktop_session(&self) -> Session {
        self.0.desktop.store(true, Ordering::SeqCst);
        Session { unlocked: !PanelAuth::new(&self.0.settings).on_start(), ..Session::default() }
    }

    pub(crate) fn is_desktop(&self) -> bool {
        self.0.desktop.load(Ordering::SeqCst)
    }

    /// Oturum panel kilidini açmış mı (kilit yoksa her zaman)?
    pub fn is_open(&self, session: &Mutex<Session>) -> bool {
        let s = session.lock().unwrap();
        !s.asleep && (s.unlocked || !PanelAuth::new(&self.0.settings).enabled())
    }

    /// Bu oturum olayı görebilir mi?
    pub fn may_see(&self, session: &Mutex<Session>, e: &BusEvent) -> bool {
        let Some(id) = &e.private else { return self.is_open(session) };
        let pin = self.0.settings.server(id).is_some_and(|p| !p.text("pin_hash").is_empty());
        self.is_open(session) && (!pin || session.lock().unwrap().pins.contains(&**id))
    }

    /// Çalışan sunucuların adları.
    pub fn running(&self) -> Vec<String> {
        self.slots().iter().filter(|s| s.app.server.is_running()).map(|s| s.app.profile().name()).collect()
    }

    /// Çalışan bütün sunucuları düzgünce durdurur ve kapanmalarını bekler (en çok `limit`).
    /// `attached`: Spypaper'ın başlatmadığı, sonradan bağlanılan sunucular da durdurulsun mu?
    pub fn stop_all(&self, limit: Duration, attached: bool) -> bool {
        let all: Vec<_> = self.slots().into_iter().map(|s| s.app.server.clone()).collect();
        let mine: Vec<_> = all.into_iter().filter(|s| s.is_running() && (attached || !s.is_external())).collect();
        mine.iter().for_each(|s| drop(s.stop()));
        let end = Instant::now() + limit;
        while mine.iter().any(|s| s.is_running()) {
            if Instant::now() > end {
                return false;
            }
            thread::sleep(Duration::from_millis(100));
        }
        self.0.tunnel.stop();
        self.0.map_web.stop();
        remote::close(self);
        // "Sunucu kapandı" bildirimi yola çıkmadan program kapanmasın
        let end = Instant::now() + Duration::from_secs(5);
        for s in self.slots() {
            s.app.discord.flush(end.saturating_duration_since(Instant::now()));
        }
        true
    }

    fn slots(&self) -> Vec<Arc<Slot>> {
        self.0.slots.lock().unwrap().values().cloned().collect()
    }

    /// Sunucunun servisleri; ilk istekte kurulur.
    fn slot(&self, p: &ServerProfile) -> Arc<Slot> {
        let mut map = self.0.slots.lock().unwrap();
        if let Some(s) = map.get(p.id()) {
            return s.clone();
        }
        let app = App::new(p.clone(), &self.0.lang, &self.0.packs);
        let slot = Slot::new(app.clone());
        map.insert(p.id().to_owned(), slot.clone());
        drop(map);

        let id = p.id().to_owned();
        let (weak, w2, id2, s2) = (Arc::downgrade(&self.0), Arc::downgrade(&self.0), id.clone(), Arc::downgrade(&slot));
        app.server.on_line(move |line| {
            if let (Some(p), Some(s)) = (weak.upgrade(), s2.upgrade()) {
                s.console.lock().unwrap().push(line.to_owned(), p.console_limit());
                *p.dirty.0.lock().unwrap() = true;
                p.dirty.1.notify_one();
            }
        });
        app.server.on_state(move |st| {
            if let Some(p) = w2.upgrade() {
                p.bus.send(&json!({"t": "state", "s": id2, "v": st.as_str()}));
            }
        });
        let (profile, w4) = (p.clone(), Arc::downgrade(&self.0));
        app.server.on_backup(move |zip| {
            let on = profile.get("cloud_backup") == true;
            if let Some(p) = w4.upgrade().filter(|p| on && p.drive.account().is_some()) {
                let keep = profile.get("backup_keep").as_u64().unwrap_or(0) as usize;
                p.drive.upload(p.net(), profile.id(), &profile.name(), zip, keep);
            }
        });
        let (profile, tunnel, w3, id3) = (p.clone(), self.0.tunnel.clone(), Arc::downgrade(&self.0), p.id().to_owned());
        app.server.before_start(move |_| {
            if profile.get("tunnel_auto") == true {
                // kurulu playit'e sormak birkaç saniye sürebilir; sunucuyu bekletmesin
                let (tunnel, w, id) = (tunnel.clone(), w3.clone(), id3.clone());
                thread::spawn(move || {
                    if let (Err(e), Some(p)) = (tunnel.start(), w.upgrade()) {
                        p.notice(&id, &e);
                    }
                });
            }
            Vec::new()
        });
        let (profile, packs) = (p.clone(), self.0.packs.clone());
        thread::spawn(move || {
            if let Err(e) = packhost::share(&profile, &packs, false) {
                eprintln!("[paket] {}: {e}", profile.name());
            }
        });
        // eklenti kuruluysa bu sürümdeki hâline ve güncel metinlere getirilir
        let base = self.0.base.clone();
        app.server.before_start(move |path| {
            if !playermsg::plugin_installed(path) {
                return Vec::new();
            }
            message_plugin(&base, path).err().map(|e| e.to_string()).into_iter().collect()
        });
        esplora::connect(self, &slot);
        app.map.set_base(&self.0.base);
        app.load_game_lang(&self.0.base);
        let s3 = slot.clone();
        let limit = self.0.console_limit();
        thread::spawn(move || {
            if s3.app.server.attach() {
                let mut c = s3.console.lock().unwrap();
                if c.lines.is_empty() {
                    s3.app.server.history().into_iter().for_each(|l| c.push(l, limit));
                }
            }
            s3.app.run_in_background();
        });
        slot
    }
}

impl Inner {
    fn console_limit(&self) -> usize {
        self.settings.get("console_max_lines").as_u64().unwrap_or(5000).clamp(100, 100_000) as usize
    }

    fn show(&self, app: &App, raw: &str, translate: bool) -> String {
        if translate {
            app.translator.line(raw)
        } else {
            raw.to_owned()
        }
    }

    fn lines(&self, app: &App, c: &Console, after: u64) -> Vec<Value> {
        let translate = self.settings.get("translate_logs").as_bool().unwrap_or(true);
        let new = c.lines.iter().skip_while(|l| l.n <= after);
        new.map(|l| json!([l.n, l.kind.as_str(), self.show(app, &l.raw, translate)])).collect()
    }

    fn flush_lines(&self) {
        let slots: Vec<(String, Arc<Slot>)> =
            self.slots.lock().unwrap().iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        for (id, s) in slots {
            let mut c = s.console.lock().unwrap();
            if c.unsent < c.last {
                let v = self.lines(&s.app, &c, c.unsent);
                c.unsent = c.last;
                drop(c);
                self.bus.send_private("lines", &id, json!({"v": v}));
            }
        }
    }

    /// Kaynak kullanımı ve "log'da yeni olay var" bildirimi.
    fn sample(&self) {
        let slots: Vec<(String, Arc<Slot>)> =
            self.slots.lock().unwrap().iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        for (id, s) in slots {
            let used = s.app.server.pid().and_then(|pid| s.app.metrics.lock().unwrap().sample(pid));
            {
                let mut u = s.usage.lock().unwrap();
                match used {
                    Some(x) => {
                        if u.len() == USAGE_KEEP {
                            u.pop_front();
                        }
                        let at = chrono::Utc::now().timestamp_millis();
                        u.push_back(Usage { at, ram_bytes: x.ram_bytes, cpu: x.cpu });
                    }
                    None => u.clear(),
                }
            }
            let now = {
                let l = s.app.logs.lock().unwrap();
                (l.generation, l.events.len())
            };
            if std::mem::replace(&mut *s.seen.lock().unwrap(), now) != now {
                self.bus.send_private("log", &id, json!({}));
            }
        }
    }

    fn net(&self) -> Net {
        let net = Net::new(&text_of(&self.settings, "update_contact"));
        match self.mirror.get() {
            Some(m) => net.with_mirror(m),
            None => net,
        }
    }

    fn set_language(&self, code: &str) {
        self.lang.set(translator(code, &self.base));
        self.load_game_lang();
    }

    /// Minecraft'ın dil dosyaları değişti: açık sunucular yeniden okur.
    fn load_game_lang(&self) {
        for s in self.slots.lock().unwrap().values() {
            s.app.load_game_lang(&self.base);
        }
    }

    fn notice(&self, server: &str, e: &Error) {
        self.bus.send_private("notice", server, json!({"text": self.lang.text(e)}));
    }
}

/// Ayarların ve eklerin (Translation/, Languages/, java/) durduğu klasör: programın yanı. Oraya yazılamıyorsa (ör. Linux'ta
/// /usr/bin) kullanıcının veri klasörü.
fn base_dir() -> PathBuf {
    let here = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_owned)).unwrap_or_default();
    let probe = here.join(format!(".spypaper-{}", std::process::id()));
    if here.join("config.json").exists() || fs::write(&probe, "").is_ok() {
        let _ = fs::remove_file(probe);
        return here;
    }
    let home = std::env::home_dir().unwrap_or(here);
    let data = match std::env::var_os("XDG_DATA_HOME") {
        Some(d) if !d.is_empty() => PathBuf::from(d),
        _ if cfg!(windows) => home.join("AppData").join("Local"),
        _ if cfg!(target_os = "macos") => home.join("Library").join("Application Support"),
        _ => home.join(".local").join("share"),
    };
    let dir = data.join("spypaper");
    let _ = fs::create_dir_all(&dir);
    dir
}

/// Ayar dosyası. Geliştirme derlemesi 3.0'ın config.json'ına yazmaz: ilk açılışta kopyasını alıp onunla çalışır.
pub fn config_path() -> PathBuf {
    config_in(&base_dir(), spypaper_core::VERSION)
}

fn config_in(base: &Path, version: &str) -> PathBuf {
    let main = base.join("config.json");
    if !version.contains('-') {
        return main;
    }
    let dev = base.join("config-3.1-dev.json");
    if !dev.exists() && main.exists() {
        if let Err(e) = fs::copy(&main, &dev) {
            eprintln!("config.json kopyalanamadı: {e}");
        }
    }
    dev
}

fn text_of(s: &Settings, key: &str) -> String {
    s.get(key).as_str().unwrap_or("").to_owned()
}

/// Gömülü çeviri, üzerine Spypaper klasöründeki Languages/<kod>.json.
fn locale_texts(base: &Path, code: &str) -> Vec<String> {
    let own = fs::read_to_string(base.join("Languages").join(format!("{code}.json"))).ok();
    assets::locale(code).map(str::to_owned).into_iter().chain(own).collect()
}

pub fn translator(lang: &str, base: &Path) -> Translator {
    Translator::build(lang, &|code| locale_texts(base, code))
}

/// SpypaperMessages eklentisini (oyunculara kendi dillerinde ileti, bot motoru) kurar ya da yeniler.
fn message_plugin(base: &Path, server: &Path) -> Result<(), Error> {
    let codes: Vec<String> = languages(base).into_iter().map(|(c, _)| c).filter(|c| c != "tr").collect();
    playermsg::install_plugin(server, &codes, &|c| locale_texts(base, c))
        .map_err(|e| Error::new("İşlem başarısız: {e}").with("e", e))
}

/// (kod, ad): yerleşik diller ve Languages/ klasöründeki ekler (`_name` anahtarı dilin adıdır).
fn languages(base: &Path) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = LANGUAGES.iter().map(|(c, n)| ((*c).into(), (*n).into())).collect();
    let mut extra: Vec<PathBuf> =
        fs::read_dir(base.join("Languages")).into_iter().flatten().flatten().map(|e| e.path()).collect();
    extra.sort();
    for p in extra.iter().filter(|p| p.extension().is_some_and(|e| e == "json")) {
        let code = p.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_owned();
        if !code.is_empty() && !v.iter().any(|(c, _)| *c == code) {
            let json: Option<Value> = fs::read_to_string(p).ok().and_then(|t| serde_json::from_str(&t).ok());
            let name = json.as_ref().and_then(|j| j["_name"].as_str()).unwrap_or(&code).to_owned();
            v.push((code, name));
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dev_builds_leave_the_real_config_alone() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join("config.json"), r#"{"theme": "mor"}"#).unwrap();
        let dev = config_in(d.path(), "3.1.0-dev.1");
        Settings::open(&dev).unwrap().set("theme", "amber").unwrap();
        assert_eq!(config_in(d.path(), "3.1.0-dev.1"), dev); // ikinci açılışta üzerine yazılmaz
        assert_eq!(Settings::open(&dev).unwrap().get("theme"), "amber");
        assert_eq!(fs::read_to_string(d.path().join("config.json")).unwrap(), r#"{"theme": "mor"}"#);
        assert_eq!(config_in(d.path(), "3.1.0"), d.path().join("config.json"));
    }
}
