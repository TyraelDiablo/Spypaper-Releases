//! Spypaper'ın penceresiz sürümü: paneli tarayıcıda açar (`serve`) ya da tek tek komut çalıştırır.
use spypaper_core::java::{self, JavaManager};
use spypaper_core::net::Net;
use spypaper_core::software::{self, Kind, Latest};
use spypaper_core::{backup::SavePause, detect, App, Event, Lang, ServerProfile, Settings, State};
use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

const HELP: &str = "\
Kullanım: spypaper-headless [--config DOSYA] KOMUT

  serve [--port N] [--host ADRES]
                       paneli tarayıcıda açılacak biçimde çalıştırır; giriş adresini ekrana yazar.
                       Varsayılan: yalnızca bu cihazdan, 8767. Ctrl+C sunucuları durdurup çıkar
  list                 kayıtlı sunucular
  add KLASÖR [AD]      sunucu klasörünü listeye ekler
  detect KLASÖR        klasördeki yazılım, sürüm ve başlatılabilir dosyalar
  run SUNUCU           sunucuyu başlatır; yazılanlar konsola gider, Ctrl+C düzgünce durdurur
                       (sunucu zaten açıksa ona bağlanır). Zamanlanmış görevler, bakım ve
                       çökme bekçisi bu sırada çalışır
  backup SUNUCU        dünya yedeği alır (sunucu açıksa önce kaydettirir)
  players SUNUCU [AD]  oyuncular; ad verilirse envanteri ve istatistikleri
  versions YAZILIM     kurulabilir sürümler (paper, purpur, folia, vanilla, fabric, forge, neoforge,
                       bedrock, bedrock_preview, velocity)
  install SUNUCU YAZILIM [SÜRÜM]
                       sunucu yazılımını indirir ve kurar (sürüm verilmezse en yenisi)
  java SUNUCU          sunucuya uygun Java'yı seçer, yoksa indirir

SUNUCU: listedeki ad ya da kimlik. --config verilmezse programın yanındaki ayar dosyası kullanılır
(geliştirme sürümünde config.json'ın kopyası: config-3.1-dev.json).";

type Res<T> = Result<T, String>;

fn main() -> ExitCode {
    spypaper_core::clock::init();
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut config = None;
    if let Some(i) = args.iter().position(|a| a == "--config") {
        if i + 1 >= args.len() {
            eprintln!("--config için dosya yolu gerekli");
            return ExitCode::from(2);
        }
        config = Some(PathBuf::from(args.remove(i + 1)));
        args.remove(i);
    }
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let done = match words.as_slice() {
        ["now"] => {
            println!("{}", spypaper_core::clock::describe()); // saat dilimi sorunlarını denetlemek için
            Ok(())
        }
        ["detect", dir] => {
            detect_dir(Path::new(dir));
            Ok(())
        }
        ["serve", rest @ ..] => match serve_options(rest) {
            Some((host, port)) => open(config).and_then(|s| serve(s, &host, port)),
            None => {
                println!("{HELP}");
                return ExitCode::from(2);
            }
        },
        ["list"] => open(config).map(|s| list(&s)),
        ["add", dir] => open(config).and_then(|s| add(&s, dir, "")),
        ["add", dir, name] => open(config).and_then(|s| add(&s, dir, name)),
        ["run", who] => open(config).and_then(|s| run(&s, who)),
        ["backup", who] => open(config).and_then(|s| backup(&s, who)),
        ["players", who] => open(config).and_then(|s| players(&s, who, None)),
        ["players", who, name] => open(config).and_then(|s| players(&s, who, Some(name))),
        ["versions", kind] => open(config).and_then(|s| versions(&s, kind)),
        ["install", who, kind] => open(config).and_then(|s| install(&s, who, kind, None)),
        ["install", who, kind, version] => open(config).and_then(|s| install(&s, who, kind, Some(version))),
        ["java", who] => open(config).and_then(|s| choose_java(&s, who)),
        ["--version"] => {
            println!("{}", spypaper_core::VERSION);
            Ok(())
        }
        _ => {
            println!("{HELP}");
            return ExitCode::from(u8::from(!matches!(words.as_slice(), [] | ["--help" | "-h"])) * 2);
        }
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn open(config: Option<PathBuf>) -> Res<Settings> {
    let s = Settings::open(config.unwrap_or_else(spypaper_panel::config_path)).map_err(|e| e.to_string())?;
    if let Some(p) = s.broken_copy() {
        eprintln!("Ayar dosyası okunamadı; kopyası: {}", p.display());
    }
    Ok(s)
}

fn language(s: &Settings) -> Lang {
    Lang::new(spypaper_panel::translator(s.get("language").as_str().unwrap_or("tr"), &home(s)))
}

fn serve_options(rest: &[&str]) -> Option<(String, u16)> {
    let (mut host, mut port) = ("127.0.0.1".to_owned(), 8767);
    for pair in rest.chunks(2) {
        match pair {
            ["--port", n] => port = n.parse().ok()?,
            ["--host", h] => host = h.parse::<std::net::IpAddr>().ok()?.to_string(),
            _ => return None,
        }
    }
    Some((host, port))
}

/// Panel tarayıcıda. Ctrl+C: Spypaper'ın başlattığı sunucular düzgünce durdurulur, sonra çıkılır.
fn serve(s: Settings, host: &str, port: u16) -> Res<()> {
    let ip: std::net::IpAddr = host.parse().map_err(|_| host.to_owned())?;
    let server = tiny_http::Server::http((ip, port)).map_err(|e| format!("{host}:{port} açılamadı: {e}"))?;
    let shown = if ip.is_unspecified() {
        "127.0.0.1".into()
    } else if ip.is_ipv6() {
        format!("[{ip}]")
    } else {
        ip.to_string()
    };
    let panel = spypaper_panel::Panel::new(s);
    panel.start();
    let web = spypaper_panel::web::Web::new(panel.clone(), format!("http://{shown}:{port}"));
    println!("Spypaper çalışıyor. Tarayıcıda aç:\n  {}", web.invite());
    if !ip.is_loopback() {
        println!(
            "DİKKAT: panel ağdaki diğer cihazlara açık ve bağlantı şifresiz (HTTP). Yalnızca güvendiğin ev ağında ya da \
             VPN ile kullan; internete açma."
        );
    }
    println!("Kapatmak için Ctrl+C.");
    let presses = AtomicU32::new(0);
    ctrlc::set_handler(move || {
        if presses.fetch_add(1, Ordering::SeqCst) > 0 {
            std::process::exit(1);
        }
        let panel = panel.clone();
        std::thread::spawn(move || {
            if !panel.running().is_empty() {
                println!("Sunucular durduruluyor… (beklemeden çıkmak için yeniden Ctrl+C)");
            }
            let ok = panel.stop_all(std::time::Duration::from_secs(60), false);
            std::process::exit(i32::from(!ok));
        });
    })
    .map_err(|e| e.to_string())?;
    web.run(&server);
    Ok(())
}

fn find(s: &Settings, who: &str) -> Res<ServerProfile> {
    let all = s.servers();
    let by_id = all.iter().find(|p| p.id() == who);
    by_id.or_else(|| all.iter().find(|p| p.name() == who)).cloned().ok_or_else(|| format!("Sunucu bulunamadı: {who}"))
}

fn label(path: &Path) -> String {
    let sw = detect::software(path);
    let text = format!("{} {}", sw.name, sw.version).trim().to_owned();
    if text.is_empty() {
        "?".into()
    } else {
        text
    }
}

fn list(s: &Settings) {
    for p in s.servers() {
        println!("{}  {}  [{}]  {}", p.id(), p.name(), label(&p.path()), p.path().display());
    }
}

fn detect_dir(dir: &Path) {
    println!("{}", label(dir));
    println!("proxy: {}  modlu: {}", detect::is_proxy(dir), detect::is_modded(dir));
    for j in detect::jars(dir) {
        println!("  {j}");
    }
}

fn add(s: &Settings, dir: &str, name: &str) -> Res<()> {
    let full = Path::new(dir).canonicalize().map_err(|e| format!("{dir}: {e}"))?;
    let full = full.to_string_lossy();
    let p = s.add_server(full.strip_prefix(r"\\?\").unwrap_or(&full), name).map_err(|e| e.to_string())?;
    println!("{}  {}  {}", p.id(), p.name(), p.text("jar_name"));
    Ok(())
}

fn backup(s: &Settings, who: &str) -> Res<()> {
    let (p, lang) = (find(s, who)?, language(s));
    let keep = p.get("backup_keep").as_u64().unwrap_or(0) as usize;
    let app = App::new(p, &lang, &Default::default());
    app.server.attach();
    let pause = SavePause::begin(&app.server);
    let made = app.backups().create("world_backup", keep, |_, _| {});
    drop(pause);
    let b = made.map_err(|e| lang.text(&e))?;
    println!("{}  ({} dosya)", b.path.display(), b.files);
    b.skipped.iter().for_each(|f| eprintln!("okunamadı, yedekte yok: {f}"));
    b.pruned.iter().for_each(|f| println!("eski yedek silindi: {f}"));
    Ok(())
}

/// Ayar dosyasının klasörü: indirilen Java ve oyun dil dosyaları orada durur.
fn home(s: &Settings) -> PathBuf {
    s.path().parent().map(Path::to_owned).unwrap_or_default()
}

fn players(s: &Settings, who: &str, name: Option<&str>) -> Res<()> {
    let (profile, lang) = (find(s, who)?, language(s));
    let app = App::new(profile, &lang, &Default::default());
    app.load_game_lang(&home(s));
    let store = app.players();
    let all = store.list(None);
    let Some(name) = name else {
        all.iter().for_each(|p| println!("{} {}  {}", if p.online { "●" } else { " " }, p.uuid, p.name));
        return Ok(());
    };
    let p =
        all.iter().find(|p| p.name.eq_ignore_ascii_case(name)).ok_or_else(|| format!("Oyuncu bulunamadı: {name}"))?;
    let d = store.details(p, &app.game_lang()).map_err(|e| e.to_string())?;
    println!("{}  {}", p.name, p.uuid);
    println!("can {:.1}  açlık {}  düzey {}  zırh {}", d.health, d.food, d.xp_level, d.armor_points);
    if let Some(at) = &d.pos {
        println!("konum {} {} {} ({})", at.x, at.y, at.z, at.dimension);
    }
    if let Some(st) = store.stats(p) {
        println!("oynama {} dk  ölüm {}  canavar {}", st.play_time_sec / 60, st.deaths, st.mob_kills);
    }
    let worn = d.armor.iter().flatten().chain(&d.offhand);
    worn.chain(d.inventory.iter().map(|(_, i)| i)).for_each(|i| println!("  {} x{}", i.name, i.count));
    Ok(())
}

fn net(s: &Settings) -> Net {
    Net::new(s.get("update_contact").as_str().unwrap_or(""))
}

fn kind_of(key: &str) -> Res<Kind> {
    Kind::from_key(key).ok_or_else(|| format!("Bilinmeyen yazılım: {key}"))
}

fn versions(s: &Settings, kind: &str) -> Res<()> {
    let lang = language(s);
    let all = software::versions(&net(s), kind_of(kind)?).map_err(|e| lang.text(&e))?;
    all.iter().for_each(|v| println!("{v}"));
    Ok(())
}

/// İndirme yüzdesini aynı satırda gösterir.
fn show_progress() -> impl FnMut(u64, u64) -> bool {
    let mut last = u64::MAX;
    move |got, total| {
        let pct = (got * 100).checked_div(total).unwrap_or(0);
        if pct != last {
            last = pct;
            eprint!("\r%{pct}  {} MB ", got >> 20);
        }
        if got == total {
            eprintln!();
        }
        true
    }
}

fn install(s: &Settings, who: &str, kind: &str, version: Option<&str>) -> Res<()> {
    let (profile, lang, kind, net) = (find(s, who)?, language(s), kind_of(kind)?, net(s));
    let text = |e: spypaper_core::Error| lang.text(&e);
    let app = App::new(profile.clone(), &lang, &Default::default());
    if app.server.attach() {
        return Err("Önce sunucuyu durdur.".into());
    }
    let version = match version {
        Some(v) => v.to_owned(),
        None => software::versions(&net, kind).map_err(text)?.into_iter().next().ok_or("Sürüm bulunamadı.")?,
    };
    let build = match software::latest(&net, kind, &version, false).map_err(text)? {
        Latest::Build(b) => b,
        Latest::OnlyExperimental(e) => return Err(lang.text(&e)),
    };
    println!("{} {} ({})", kind.name(), build.version, build.label);
    let java = if kind.has_installer() {
        let best = JavaManager::new(&home(s)).best(java::required(&version));
        best.map_or(profile.text("java_path"), |j| j.path.to_string_lossy().into_owned())
    } else {
        String::new()
    };
    let old = profile.text("jar_name");
    let jar =
        software::install(&net, &build, &profile.path(), &old, &java, &mut show_progress(), &mut |l| println!("{l}"));
    let jar = jar.map_err(text)?;
    profile.set("jar_name", jar.as_str()).map_err(text)?;
    println!("Kuruldu: {jar}");
    Ok(())
}

fn choose_java(s: &Settings, who: &str) -> Res<()> {
    let (profile, lang) = (find(s, who)?, language(s));
    let text = |e: spypaper_core::Error| lang.text(&e);
    let Some(need) = java::check(&profile) else {
        println!("Bedrock sunucusu Java kullanmaz.");
        return Ok(());
    };
    let manager = JavaManager::new(&home(s));
    let path = match manager.best(need.required) {
        Some(j) => {
            println!("Java {} ({} {})", j.major, j.vendor, j.version);
            j.path
        }
        None => {
            let major = java::recommended(need.required);
            println!("Java {major} indiriliyor…");
            manager.download(&net(s), major, &mut show_progress()).map_err(text)?
        }
    };
    profile.set("java_path", path.to_string_lossy().as_ref()).map_err(text)?;
    println!("{}", path.display());
    Ok(())
}

/// Zamanlanmış yeniden başlatma ya da çökme bekçisi sunucuyu birazdan geri açacaksa program kapanmaz.
fn stays_closed(app: &App) -> bool {
    let step = || std::thread::sleep(std::time::Duration::from_millis(250));
    (0..6).for_each(|_| step()); // çökme bekçisi saniyede bir bakar
    while !app.server.is_running() && app.expects_restart() {
        step();
    }
    !app.server.is_running()
}

fn run(s: &Settings, who: &str) -> Res<()> {
    let (profile, lang) = (find(s, who)?, language(s));
    let app = App::new(profile, &lang, &Default::default());
    let server = app.server.clone();
    let events = server.subscribe();
    if server.attach() {
        server.history().iter().for_each(|l| println!("{l}"));
        let how = if server.can_send() { "komut gönderilebilir" } else { "yalnızca okunur, RCON kapalı" };
        println!("[Spypaper] Açık sunucuya bağlanıldı ({how}). Ctrl+C sunucuyu durdurmaz, yalnızca ayrılır.");
    } else {
        server.start().map_err(|e| lang.text(&e))?;
    }
    app.load_game_lang(&home(s));
    let translate = s.get("translate_logs").as_bool().unwrap_or(true);
    app.run_in_background();
    let external = server.is_external();
    let presses = Arc::new(AtomicU32::new(0));
    let s2 = server.clone();
    ctrlc::set_handler(move || match (external, presses.fetch_add(1, Ordering::SeqCst)) {
        (true, _) => std::process::exit(0),
        (false, 0) => {
            println!("[Spypaper] Sunucu durduruluyor… (zorla kapatmak için 3 kez daha Ctrl+C)");
            let _ = s2.stop();
        }
        (false, 1 | 2) => {}
        (false, _) => {
            let _ = s2.kill();
        }
    })
    .map_err(|e| e.to_string())?;
    let s3 = server.clone();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if let Err(e) = s3.send(&line) {
                eprintln!("{}", lang.text(&e));
            }
        }
    });
    for e in events {
        match e {
            Event::Line(l) if translate => println!("{}", app.translator.line(&l)),
            Event::Line(l) => println!("{l}"),
            Event::State(State::Stopped) if stays_closed(&app) => break,
            Event::State(st) => println!("[Spypaper] durum: {}", st.as_str()),
        }
    }
    if server.crashed() && !external {
        let code = server.exit_code().map_or("?".to_owned(), |c| c.to_string());
        return Err(format!("Sunucu beklenmedik şekilde kapandı (kod {code})"));
    }
    println!("[Spypaper] Sunucu kapandı.");
    Ok(())
}
