//! Spypaper'ın penceresiz sürümü. Şimdilik çekirdeği denemek için küçük bir komut satırı; web paneli sonraki aşamada.
use spypaper_core::{backup::SavePause, detect, i18n::Translator, App, Event, Lang, ServerProfile, Settings, State};
use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

const HELP: &str = "\
Kullanım: spypaper-headless [--config DOSYA] KOMUT

  list                 kayıtlı sunucular
  add KLASÖR [AD]      sunucu klasörünü listeye ekler
  detect KLASÖR        klasördeki yazılım, sürüm ve başlatılabilir dosyalar
  run SUNUCU           sunucuyu başlatır; yazılanlar konsola gider, Ctrl+C düzgünce durdurur
                       (sunucu zaten açıksa ona bağlanır). Zamanlanmış görevler, bakım ve
                       çökme bekçisi bu sırada çalışır
  backup SUNUCU        dünya yedeği alır (sunucu açıksa önce kaydettirir)

SUNUCU: listedeki ad ya da kimlik. --config verilmezse programın yanındaki config.json kullanılır.";

type Res<T> = Result<T, String>;

fn main() -> ExitCode {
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
        ["detect", dir] => {
            detect_dir(Path::new(dir));
            Ok(())
        }
        ["list"] => open(config).map(|s| list(&s)),
        ["add", dir] => open(config).and_then(|s| add(&s, dir, "")),
        ["add", dir, name] => open(config).and_then(|s| add(&s, dir, name)),
        ["run", who] => open(config).and_then(|s| run(&s, who)),
        ["backup", who] => open(config).and_then(|s| backup(&s, who)),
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

fn base_dir() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_owned)).unwrap_or_default()
}

fn open(config: Option<PathBuf>) -> Res<Settings> {
    let s = Settings::open(config.unwrap_or_else(|| base_dir().join("config.json"))).map_err(|e| e.to_string())?;
    if let Some(p) = s.broken_copy() {
        eprintln!("Ayar dosyası okunamadı; kopyası: {}", p.display());
    }
    Ok(s)
}

/// Exe'nin yanındaki locales/ ve Languages/ klasörleri.
fn language(s: &Settings) -> Lang {
    let lang = s.get("language");
    let dirs = [base_dir().join("locales"), base_dir().join("Languages")];
    Lang::new(Translator::load(lang.as_str().unwrap_or("tr"), &dirs))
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
    let app = App::new(p, &lang);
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
    let app = App::new(profile, &lang);
    let server = app.server.clone();
    let events = server.subscribe();
    if server.attach() {
        server.history().iter().for_each(|l| println!("{l}"));
        let how = if server.can_send() { "komut gönderilebilir" } else { "yalnızca okunur, RCON kapalı" };
        println!("[Spypaper] Açık sunucuya bağlanıldı ({how}). Ctrl+C sunucuyu durdurmaz, yalnızca ayrılır.");
    } else {
        server.start().map_err(|e| lang.text(&e))?;
    }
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
            Event::Line(l) => println!("{l}"),
            Event::State(State::Stopped) if stays_closed(&app) => break,
            Event::State(st) => println!("[Spypaper] durum: {}", st.as_str()),
        }
    }
    if server.crashed() && !external {
        return Err(format!("Sunucu beklenmedik şekilde kapandı (kod {:?})", server.exit_code()));
    }
    println!("[Spypaper] Sunucu kapandı.");
    Ok(())
}
