//! Tek bir sunucunun bütün servisleri ve saniyelik işleri. Arayüz (pencere, tarayıcı, komut satırı) yalnızca bununla
//! konuşur; arayüz hiç açık olmasa da görevler, bakım ve çökme bekçisi çalışır.
use crate::bots::Bots;
use crate::danger::Danger;
use crate::discord::Discord;
use crate::error::{Result, Text};
use crate::gamelang::{self, GameLang};
use crate::guard::Guard;
use crate::ingame_ai::IngameAi;
use crate::livemap::LiveMap;
use crate::logtrans::LogTranslator;
use crate::logwatch::LogWatcher;
use crate::maintenance::Maintenance;
use crate::metrics::Metrics;
use crate::packhost::PackHost;
use crate::perf::Perf;
use crate::perfhist::{PerfHistory, Values};
use crate::players::Players;
use crate::plugins::PluginStore;
use crate::pregen::Pregen;
use crate::report::{self, Report};
use crate::sanctions::Sanctions;
use crate::scheduler::{local_now, Scheduler};
use crate::settings::truthy;
use crate::spark::Spark;
use crate::webrtc;
use crate::{
    backup::Backups, bedrock_players, blame, detect, height, maps, modcompat, playermsg, properties::Properties,
    software, velocity, Lang, ServerProcess, ServerProfile, State,
};
use chrono::NaiveDateTime;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, RwLock, Weak};
use std::thread;
use std::time::{Duration, Instant};

const CRASH_LIMIT: usize = 3;
const CRASH_WINDOW: Duration = Duration::from_secs(600);
const RESTART_DELAY: Duration = Duration::from_secs(10);

pub struct App {
    pub server: ServerProcess,
    pub logs: Arc<Mutex<LogWatcher>>,
    pub plugins: PluginStore,
    pub pregen: Pregen,
    pub discord: Discord,
    pub guard: Guard,
    pub bots: Bots,
    /// Oyun içi yapay zeka; soruları panelin bağladığı sağlayıcıya sorar.
    pub ingame: IngameAi,
    pub map: LiveMap,
    pub spark: Spark,
    pub sanctions: Sanctions,
    pub scheduler: Scheduler,
    pub maintenance: Maintenance,
    pub perf: Perf,
    pub perf_history: PerfHistory,
    /// Log iletilerini panel diline çevirir.
    pub translator: LogTranslator,
    pub metrics: Mutex<Metrics>,
    game_lang: RwLock<Arc<GameLang>>,
    /// Oyuncu adı (küçük harf) -> oyun dili; SpypaperMessages eklentisi bildirir.
    pub player_locales: Arc<Mutex<HashMap<String, String>>>,
    lang: Lang,
    watchdog: Mutex<Watchdog>,
}

#[derive(Default)]
struct Watchdog {
    /// Kapanışı işlenmiş son çalıştırma.
    handled: u64,
    crashes: Vec<Instant>,
    restart_at: Option<Instant>,
}

impl App {
    pub fn new(profile: ServerProfile, lang: &Lang, packs: &PackHost) -> Arc<Self> {
        let server = ServerProcess::new(profile.clone());
        let logs = Arc::new(Mutex::new(LogWatcher::new(&profile.path())));
        let player_locales: Arc<Mutex<HashMap<String, String>>> = Arc::default();
        let locales = player_locales.clone();
        server.add_filter(move |line| match playermsg::parse_locale(line) {
            Some((name, loc)) => {
                locales.lock().unwrap().insert(name.to_lowercase(), loc);
                true // konsolda gösterilmez
            }
            None => false,
        });
        let l = lang.clone();
        server.before_start(move |path| match velocity::apply_pending(path) {
            Ok(_) => Vec::new(),
            Err(e) => vec![l.text(&e)],
        });
        let l = lang.clone();
        server.before_start(move |path| match bedrock_players::apply_pending(path) {
            Ok(()) => Vec::new(),
            Err(e) => vec![l.text(&e)],
        });
        server.before_start(|path| {
            height::refresh_lava(path);
            if let Ok(level) = Properties::new(path).level_name() {
                maps::mirror_settings(&path.join(level)); // yazılım Paper ile değiştirilmiş olabilir
            }
            Vec::new()
        });
        let me = server.downgrade();
        server.on_line(move |line| {
            if let Some(s) = me.upgrade().filter(ServerProcess::is_bedrock) {
                bedrock_players::on_line(&s.profile().path(), line);
            }
        });
        let pregen = Pregen::default();
        let p = pregen.clone();
        server.on_line(move |line| p.feed(line));
        let (l, p) = (lang.clone(), profile.clone());
        server.before_start(move |path| check_mods(&p, path, &l));
        let l = lang.clone();
        server.before_start(move |path| webrtc::argument(path).err().map(|e| l.text(&e)).into_iter().collect());
        let bots = Bots::new(&server);
        let (s2, l2, b2) = (server.downgrade(), logs.clone(), bots.clone());
        let online = move || {
            if !s2.upgrade().is_some_and(|s| s.is_running()) {
                return Vec::new();
            }
            let mut w = l2.lock().unwrap();
            w.poll();
            let all = w.online();
            drop(w);
            all.into_iter().filter(|n| !b2.is_bot(n)).collect()
        };
        let translator = LogTranslator::new(lang);
        let discord = Discord::new(&server, lang, &translator);
        let (scheduler, maintenance) = (Scheduler::new(&server, lang), Maintenance::new(&server, lang, online.clone()));
        let map = LiveMap::new(&server, lang, online);
        let guard = Guard::new(&server, lang, packs);
        let b = bots.clone();
        guard.set_is_bot(move |n| b.is_bot(n));
        let d = discord.clone();
        scheduler.set_notify(move |name, status| d.task(name, status));
        let d = discord.clone();
        maintenance.set_notify(move |c| d.maintenance(c));
        let app = Arc::new(Self {
            ingame: IngameAi::new(&server, &bots, lang),
            sanctions: Sanctions::new(profile.clone()),
            scheduler,
            maintenance,
            perf: Perf::new(&server),
            perf_history: PerfHistory::new(&profile.path()),
            translator,
            metrics: Mutex::default(),
            game_lang: RwLock::default(),
            plugins: PluginStore::new(profile),
            pregen,
            discord,
            guard,
            bots,
            map,
            spark: Spark::new(&server),
            server,
            logs,
            player_locales,
            lang: lang.clone(),
            watchdog: Mutex::default(),
        });
        let me = Arc::downgrade(&app);
        app.scheduler.set_reporter(move |hours| {
            let Some(app) = me.upgrade() else { return Ok(()) };
            app.report(hours).map(drop)
        });
        app
    }

    /// Dönemin raporunu hazırlar, kaydeder ve açıksa Discord'a gönderir.
    pub fn report(&self, hours: i64) -> Result<Report> {
        let r = report::build(self, hours, local_now());
        report::save(&self.profile().path(), &r, local_now())?;
        self.discord.report(&r);
        Ok(r)
    }

    pub fn lang(&self) -> &Lang {
        &self.lang
    }

    pub fn profile(&self) -> &ServerProfile {
        self.server.profile()
    }

    pub fn properties(&self) -> Properties {
        Properties::new(&self.profile().path())
    }

    pub fn backups(&self) -> Backups {
        Backups::of(&self.server)
    }

    pub fn danger(&self) -> Danger {
        Danger::new(&self.server)
    }

    pub fn players(&self) -> Players {
        Players::new(&self.profile().path())
    }

    /// Minecraft'ın dil dosyalarını panelin o anki dilinde yükler; panel dili değişince yeniden çağrılır.
    /// `base`: Spypaper'ın klasörü (`Translation/` orada aranır).
    pub fn load_game_lang(&self, base: &Path) -> gamelang::Status {
        let dirs = gamelang::dirs(base, &self.profile().path());
        let g = GameLang::load(&dirs, &gamelang::mc_code(self.lang.get().lang()));
        let status = g.status;
        self.translator.set_game(g.clone());
        *self.game_lang.write().unwrap() = Arc::new(g);
        status
    }

    /// Eşya, büyü ve başarım adları.
    pub fn game_lang(&self) -> Arc<GameLang> {
        self.game_lang.read().unwrap().clone()
    }

    /// Log'a göre şu an içeridekiler.
    pub fn online_players(&self) -> Vec<String> {
        if self.server.is_running() {
            self.logs.lock().unwrap().online()
        } else {
            Vec::new()
        }
    }

    /// Botlar dışındaki çevrimiçi oyuncular.
    pub fn real_players(&self) -> Vec<String> {
        self.online_players().into_iter().filter(|n| !self.bots.is_bot(n)).collect()
    }

    /// Saniyelik işleri arka planda yürütür; App bırakılınca kendiliğinden durur.
    pub fn run_in_background(self: &Arc<Self>) {
        let weak: Weak<Self> = Arc::downgrade(self);
        thread::spawn(move || {
            while let Some(app) = weak.upgrade() {
                app.tick();
                drop(app);
                thread::sleep(Duration::from_secs(1));
            }
        });
    }

    pub fn tick(&self) {
        self.logs.lock().unwrap().poll();
        let now = local_now();
        self.sanctions.tick(&self.server, now);
        self.scheduler.tick(now);
        if let Err(e) = self.maintenance.tick(now) {
            eprintln!("[bakım] {}: {}", self.profile().name(), self.lang.text(&e));
        }
        self.perf.tick(Instant::now(), now);
        if self.server.is_running() {
            if let Err(e) = self.perf_history.tick(now, || self.measure(now)) {
                eprintln!("[performans] {}: {e}", self.profile().name());
            }
        }
        self.pregen.tick(&self.server, || self.real_players().len());
        self.map.tick(Instant::now());
        self.guard.tick();
        self.watch_crashes(Instant::now());
    }

    fn measure(&self, now: NaiveDateTime) -> Values {
        let fresh = self.perf.latest().filter(|s| (now - s.time).num_minutes() < 5);
        let used = self.server.pid().and_then(|pid| self.metrics.lock().unwrap().sample(pid));
        Values {
            tps: fresh.and_then(|s| s.tps),
            mspt: fresh.and_then(|s| s.mspt),
            ram_mb: used.map(|u| u.ram_bytes as f64 / 1048576.0),
            cpu: used.map(|u| f64::from(u.cpu)),
            players: Some(self.online_players().len() as f64),
        }
    }

    /// Çökme bekçisi: "Çökünce otomatik yeniden başlat" açık sunucu beklenmedik kapanırsa 10 saniye sonra başlatılır;
    /// 10 dakikada 3 kez çökerse vazgeçilir.
    /// Sunucu kapalı ama birazdan kendiliğinden açılacak mı (zamanlanmış yeniden başlatma, çökme bekçisi)?
    pub fn expects_restart(&self) -> bool {
        self.scheduler.is_busy() || self.watchdog.lock().unwrap().restart_at.is_some()
    }

    /// `tick` çağırır; testler zamanı ileri alabilsin diye dışarı açıktır.
    #[doc(hidden)]
    pub fn watch_crashes(&self, now: Instant) {
        let mut w = self.watchdog.lock().unwrap();
        let run = self.server.run_id();
        if self.server.state() != State::Stopped {
            w.restart_at = None; // bu arada biri başlattı
            return;
        }
        if w.handled != run {
            w.handled = run;
            if !self.server.crashed() {
                return;
            }
            self.blame();
            if !truthy(&self.profile().get("auto_restart")) {
                return;
            }
            w.crashes.retain(|t| now.duration_since(*t) < CRASH_WINDOW);
            w.crashes.push(now);
            let msg = if w.crashes.len() >= CRASH_LIMIT {
                Text::new("Sunucu {n} dakikada {k} kez çöktü; otomatik yeniden başlatma durduruldu.")
                    .with("n", CRASH_WINDOW.as_secs() / 60)
                    .with("k", w.crashes.len())
            } else {
                w.restart_at = Some(now + RESTART_DELAY);
                Text::new("Sunucu beklenmedik şekilde kapandı; {s} saniye içinde yeniden başlatılıyor.")
                    .with("s", RESTART_DELAY.as_secs())
            };
            self.server.note(&self.lang.text(&msg));
        } else if w.restart_at.is_some_and(|t| now >= t) {
            w.restart_at = None;
            // beklerken ayar kapatılmış ya da bakım başlamış olabilir
            if self.maintenance.active() || !truthy(&self.profile().get("auto_restart")) {
                return;
            }
            if let Err(e) = self.server.start() {
                self.server.note(&self.lang.text(&e));
            }
        }
    }

    /// Çökmenin olası sebebini konsola yazar.
    fn blame(&self) {
        let path = self.profile().path();
        let found = blame::suspects(&blame::crash_text(&path, &self.server.history()), &path);
        if found.is_empty() {
            return;
        }
        let why = |s: &blame::Suspect| match s.named {
            true => self.lang.t("hatada adı geçiyor"),
            false => self.lang.text(&Text::new("yığın izinde {n} kez").with("n", s.score)),
        };
        let names: Vec<String> = found.iter().map(|s| format!("{} ({})", s.file, why(s))).collect();
        let text = Text::new(
            "Çökmenin olası sebebi: {names}. Bu eklentiyi/modu güncellemeyi ya da geçici olarak kaldırmayı dene.",
        );
        self.server.note(&self.lang.text(&text.with("names", names.join(", "))));
    }
}

/// Sunucunun sürümünü desteklemeyen modları kapatır; konsola yazılacak notlar.
fn check_mods(profile: &ServerProfile, path: &Path, lang: &Lang) -> Vec<String> {
    if !detect::is_modded(path) {
        return Vec::new();
    }
    let mc = software::installed(path, &profile.text("jar_name")).version;
    let (off, on) = modcompat::check(&PluginStore::new(profile.clone()).folder(), &mc);
    let mut notes: Vec<Text> = Vec::new();
    for (name, range) in &off {
        let t = Text::new("{name} Minecraft {mc} ile uyumsuz ({rng}); devre dışı bırakıldı.");
        notes.push(t.with("name", name).with("mc", &mc).with("rng", range));
    }
    if !off.is_empty() {
        notes.push(Text::new("Uyumlu sürümleri bulmak için Modlar sayfasında \"Güncellemeleri denetle\"ye bas. Güncellenen mod kendiliğinden yeniden açılır."));
    }
    for (name, _) in &on {
        let t = Text::new("{name} artık Minecraft {mc} ile uyumlu; yeniden etkinleştirildi.");
        notes.push(t.with("name", name).with("mc", &mc));
    }
    notes.iter().map(|t| lang.text(t)).collect()
}
