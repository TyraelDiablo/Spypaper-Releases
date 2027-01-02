//! Süreç yönetimi testleri. Bu program "nogui" parametresiyle çağrılınca sahte bir Minecraft sunucusu gibi davranır;
//! böylece testler üç işletim sisteminde de Java olmadan çalışır.
mod common;

use spypaper_core::error::Text;
use spypaper_core::net::{Check, Net};
use spypaper_core::perf::Status;
use spypaper_core::scheduler::{Action, Task};
use spypaper_core::software::{self, Build, Kind};
use spypaper_core::upgrade::{self, Options, Outcome, Watch};
use spypaper_core::{attach, backup::SavePause, App, Event, Lang, ServerProcess, Settings, State};
use std::fs::{self, OpenOptions};
use std::io::{BufRead, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "nogui") {
        return fake_server(&args);
    }
    if args.iter().any(|a| a == "--installServer") {
        return fake_installer(&args);
    }
    if args.iter().any(|a| a == "uyu") {
        return std::thread::sleep(Duration::from_secs(20));
    }
    let tests: [(&str, fn()); 17] = [
        ("lifecycle", lifecycle),
        ("chat_cannot_change_state", chat_cannot_change_state),
        ("crash_is_reported", crash_is_reported),
        ("stop_while_starting", stop_while_starting),
        ("start_errors", start_errors),
        ("command_injection", command_injection),
        ("leftover_child_does_not_block", leftover_child_does_not_block),
        ("hooks_and_filters", hooks_and_filters),
        ("attach_to_running_server", attach_to_running_server),
        ("live_backup_pauses_saving", live_backup_pauses_saving),
        ("scheduled_tasks_run", scheduled_tasks_run),
        ("maintenance_kicks_and_restores", maintenance_kicks_and_restores),
        ("watchdog_restarts_after_a_crash", watchdog_restarts_after_a_crash),
        ("tps_is_measured_quietly", tps_is_measured_quietly),
        ("players_can_ask_in_chat", players_can_ask_in_chat),
        ("loader_is_installed", loader_is_installed),
        ("updates_are_tried_on_a_copy", updates_are_tried_on_a_copy),
    ];
    for (name, f) in tests {
        let t = Instant::now();
        f();
        println!("test {name} ... ok ({:.1} sn)", t.elapsed().as_secs_f32());
    }
}

// ------------------------------------------------------------------ sahte sunucu
fn fake_server(args: &[String]) {
    let has = |a: &str| args.iter().any(|x| x == a);
    let log = Arc::new(Mutex::new(()));
    let say = {
        let log = log.clone();
        move |msg: &str| {
            let _g = log.lock().unwrap();
            println!("[12:00:00 INFO]: {msg}");
            let _ = fs::create_dir_all("logs");
            if let Ok(mut f) = OpenOptions::new().create(true).append(true).open("logs/latest.log") {
                let _ = writeln!(f, "[12:00:00] [Server thread/INFO]: {msg}");
            }
        }
    };
    say("Starting minecraft server version 26.4.1");
    let jar = args.iter().find(|a| a.ends_with(".jar")).and_then(|a| fs::read_to_string(a).ok());
    if jar.is_some_and(|t| t == "bozuk") {
        println!("[12:00:01 ERROR]: Could not load 'plugins/Dukkan-2.1.jar' in folder 'plugins'");
        std::process::exit(1);
    }
    if has("-Dcok=1") {
        std::process::exit(3);
    }
    if has("-Dcocuk=1") {
        #[allow(clippy::zombie_processes)] // bilerek geride bırakılıyor
        Command::new(std::env::current_exe().unwrap()).arg("uyu").stdin(Stdio::null()).spawn().unwrap();
    }
    // 26.4 gibi: "Done" gelene kadar konsol komutlarını reddeder
    let ready = Arc::new(Mutex::new(false));
    let (r2, s2) = (ready.clone(), say.clone());
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(700));
        let mut r = r2.lock().unwrap();
        s2("Done (0.7s)! For help, type \"help\"");
        *r = true;
    });
    if let Some((port, pass)) = attach::rcon_settings(Path::new(".")) {
        let s3 = say.clone();
        std::thread::spawn(move || fake_rcon(port, &pass, s3));
    }
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        if !*ready.lock().unwrap() {
            say(&format!("REDDEDILDI {line}"));
            continue;
        }
        match line.as_str() {
            "stop" => {
                say("Stopping the server");
                say("Stopping server");
                std::process::exit(0);
            }
            "sohbet" => say("<Ali> Stopping server"),
            "cok" => std::process::exit(7),
            "gir" => ["Ali", "Opcu"].iter().for_each(|p| say(&format!("{p} joined the game"))),
            "save-all flush" => {
                say("KOMUT save-all flush");
                std::thread::sleep(Duration::from_millis(400));
                say("Saved the game");
            }
            "tick query" => {
                say("The game is running normally");
                say("Target tick rate: 20.0 per second.");
                say("Average time per tick: 62.5ms (Target: 50.0ms)");
            }
            l if l.starts_with("sohbet ") => say(&format!("<Ali> {}", &l[7..])),
            l => say(&format!("KOMUT {l}")),
        }
    }
    loop {
        std::thread::sleep(Duration::from_secs(1)); // stdin kapandı ama sunucu yaşar (Spypaper kapanmış gibi)
    }
}

/// NeoForge/Forge kurulum programı gibi: çalışma klasörüne dosyaları koyar.
fn fake_installer(args: &[String]) {
    let jar = args.iter().find(|a| a.ends_with(".jar")).unwrap();
    println!("kuruluyor: {jar}");
    eprintln!("hata akışı da görünür");
    if jar.contains("bozuk") {
        std::process::exit(4);
    }
    fs::write(format!("{jar}.log"), "x").unwrap();
    if jar.contains("neoforge") {
        let dir = Path::new("libraries/net/neoforged/neoforge/21.1.77");
        fs::create_dir_all(dir).unwrap();
        ["win_args.txt", "unix_args.txt"].iter().for_each(|f| fs::write(dir.join(f), "x").unwrap());
    } else {
        fs::write("minecraft_server.1.16.5.jar", "x").unwrap();
        fs::write("forge-1.16.5-36.2.34.jar", "x").unwrap();
    }
}

fn fake_rcon(port: u16, pass: &str, say: impl Fn(&str)) {
    for sock in TcpListener::bind(("127.0.0.1", port)).unwrap().incoming() {
        let mut s = sock.unwrap();
        let mut head = [0u8; 12];
        while s.read_exact(&mut head).is_ok() {
            let n = |i: usize| i32::from_le_bytes(head[i..i + 4].try_into().unwrap());
            let (size, id, kind) = (n(0) as usize, n(4), n(8));
            let mut body = vec![0u8; size - 8];
            s.read_exact(&mut body).unwrap();
            let cmd = String::from_utf8_lossy(&body[..size - 10]).into_owned();
            let mut reply = |id: i32, text: &[u8]| {
                let mut p = Vec::new();
                for x in [text.len() as i32 + 10, id, 0] {
                    p.extend(x.to_le_bytes());
                }
                p.extend(text);
                p.extend([0, 0]);
                s.write_all(&p).unwrap();
            };
            match (kind, cmd.as_str()) {
                (3, c) => reply(if c == pass { id } else { -1 }, b""),
                (2, "uzun") => {
                    let text = "x".repeat(4095) + "\n" + &"y".repeat(5000) + "\nSON";
                    text.as_bytes().chunks(4096).for_each(|c| reply(id, c));
                }
                (2, "stop") => {
                    say("Stopping server");
                    std::process::exit(0);
                }
                (2, c) => reply(id, format!("YANIT {c}").as_bytes()),
                (k, _) => reply(id, format!("Unknown request {k:x}").as_bytes()),
            }
        }
    }
}

// ------------------------------------------------------------------ yardımcılar
struct Env {
    dir: tempfile::TempDir,
    settings: Settings,
    server: ServerProcess,
    events: Receiver<Event>,
    seen: Mutex<Vec<Event>>,
}

fn setup(java_args: &str) -> Env {
    let dir = tempfile::tempdir().unwrap();
    let sp = dir.path().join("sunucu ğü");
    fs::create_dir(&sp).unwrap();
    fs::write(sp.join("server.jar"), "").unwrap();
    // süreç adında "java" geçsin: yeniden bağlanma süreci adından tanır
    let java = dir.path().join(if cfg!(windows) { "java.exe" } else { "java" });
    fs::copy(std::env::current_exe().unwrap(), &java).unwrap();
    let settings = Settings::open(dir.path().join("config.json")).unwrap();
    let p = settings.add_server(sp.to_str().unwrap(), "Deneme").unwrap();
    p.set("java_path", java.to_str().unwrap()).unwrap();
    p.set("java_args", java_args).unwrap();
    let server = ServerProcess::new(p);
    let events = server.subscribe();
    Env { dir, settings, server, events, seen: Mutex::default() }
}

impl Env {
    fn path(&self) -> PathBuf {
        self.dir.path().join("sunucu ğü")
    }

    fn wait(&self, what: &str, f: impl Fn(&Event) -> bool) {
        let end = Instant::now() + Duration::from_secs(15);
        loop {
            let left = end.saturating_duration_since(Instant::now());
            match self.events.recv_timeout(left) {
                Ok(e) => {
                    let hit = f(&e);
                    self.seen.lock().unwrap().push(e);
                    if hit {
                        return;
                    }
                }
                Err(_) => panic!("beklenen olay gelmedi: {what}\n{:#?}", self.seen.lock().unwrap()),
            }
        }
    }

    fn wait_state(&self, s: State) {
        self.wait(s.as_str(), |e| *e == Event::State(s));
    }

    fn wait_line(&self, text: &str) {
        self.wait(text, |e| matches!(e, Event::Line(l) if l.contains(text)));
    }

    fn states(&self) -> Vec<State> {
        let seen = self.seen.lock().unwrap();
        seen.iter().filter_map(|e| if let Event::State(s) = e { Some(*s) } else { None }).collect()
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = self.server.kill();
        while self.server.is_running() && !self.server.is_external() && !std::thread::panicking() {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

// ------------------------------------------------------------------ testler
fn lifecycle() {
    let e = setup("");
    e.server.start().unwrap();
    assert!(e.server.start().unwrap_err().to_string().contains("zaten"));
    e.server.send("/say merhaba ğüşİ").unwrap(); // açılırken verilen komut sırada bekler
    e.wait_state(State::Running);
    e.wait_line("KOMUT say merhaba ğüşİ");
    assert!(e.server.can_send() && !e.server.is_external() && e.server.pid().is_some());
    e.server.stop().unwrap();
    e.wait_state(State::Stopped);
    assert_eq!(e.states(), [State::Starting, State::Running, State::Stopping, State::Stopped]);
    assert!(!e.server.crashed());
    assert_eq!(e.server.exit_code(), Some(0));
    assert!(!e.server.history().iter().any(|l| l.contains("REDDEDILDI")));
    assert!(e.server.send("x").is_err());
    // yeniden başlatılabilir, geçmiş temizlenir
    e.server.start().unwrap();
    e.wait_state(State::Running);
    assert_eq!(e.server.run_id(), 2);
    assert!(!e.server.history().iter().any(|l| l.contains("merhaba")));
    e.server.stop().unwrap();
    e.wait_state(State::Stopped);
}

fn chat_cannot_change_state() {
    let e = setup("");
    e.server.start().unwrap();
    e.wait_state(State::Running);
    e.server.send("sohbet").unwrap();
    e.wait_line("<Ali> Stopping server");
    assert_eq!(e.server.state(), State::Running);
    e.server.kill().unwrap();
    e.wait_state(State::Stopped);
}

fn crash_is_reported() {
    let e = setup("-Dcok=1");
    e.server.start().unwrap();
    e.wait_state(State::Stopped);
    assert!(e.server.crashed());
    assert_eq!(e.server.exit_code(), Some(3));
    // kapanmadan önce yazdığı son satır kaybolmaz
    assert!(e.server.history().iter().any(|l| l.contains("Starting minecraft server")));
}

fn stop_while_starting() {
    let e = setup("");
    e.server.start().unwrap();
    e.server.stop().unwrap();
    e.wait_state(State::Stopped);
    assert!(!e.server.crashed());
    assert_eq!(e.states(), [State::Starting, State::Stopping, State::Stopped]);
}

fn start_errors() {
    let e = setup("-Xmx1G");
    assert!(e.server.start().unwrap_err().to_string().contains("RAM"));
    let p = e.server.profile();
    p.set("java_args", "").unwrap();
    p.set("java_path", "/boyle/bir/java/yok").unwrap();
    assert!(e.server.start().unwrap_err().to_string().starts_with("Sunucu başlatılamadı"));
    p.set("jar_name", "yok.jar").unwrap();
    assert!(e.server.start().unwrap_err().to_string().contains("yok.jar"));
    assert_eq!(e.server.state(), State::Stopped); // hatadan sonra yeniden denenebilir
    assert!(e.states().is_empty());
    assert_eq!(e.settings.servers().len(), 1);
}

fn command_injection() {
    let e = setup("");
    e.server.start().unwrap();
    e.wait_state(State::Running);
    e.server.send("say a\nstop\r\nop Ali").unwrap();
    e.wait_line("KOMUT say a stop  op Ali");
    assert_eq!(e.server.state(), State::Running);
    e.server.send("   ").unwrap();
    e.server.send("//pos1 1,2,3").unwrap();
    e.wait_line("KOMUT /pos1 1,2,3"); // WorldEdit komutu konsolda tek / ile çalışır
    e.server.stop().unwrap();
    e.wait_state(State::Stopped);
}

fn leftover_child_does_not_block() {
    let e = setup("-Dcocuk=1");
    e.server.start().unwrap();
    e.wait_state(State::Running);
    let t = Instant::now();
    e.server.stop().unwrap();
    e.wait_state(State::Stopped);
    assert!(t.elapsed() < Duration::from_secs(8), "{:?}", t.elapsed());
}

fn hooks_and_filters() {
    let e = setup("");
    let log: Arc<Mutex<Vec<String>>> = Arc::default();
    let add = |tag: &'static str| {
        let log = log.clone();
        move |x: &str| log.lock().unwrap().push(format!("{tag}:{x}"))
    };
    e.server.before_start(|p| vec![format!("not {}", p.is_dir())]);
    e.server.add_filter(|l| l.contains("gizli"));
    e.server.on_line(add("satir"));
    e.server.on_send(add("komut"));
    let st = add("durum");
    e.server.on_state(move |s| st(s.as_str()));
    // kancanın içinden komut göndermek kilitlenmemeli
    let s2 = e.server.clone();
    e.server.on_line(move |l| {
        if l.contains("KOMUT bir") {
            s2.send("iki").unwrap();
        }
    });
    e.server.start().unwrap();
    e.server.send("gizli").unwrap();
    e.server.send("bir").unwrap();
    e.wait_line("KOMUT iki");
    e.server.stop().unwrap();
    e.wait_state(State::Stopped);
    let log = log.lock().unwrap().join("\n");
    assert!(log.contains("satir:[Spypaper] not true") && log.contains("komut:gizli") && log.contains("durum:stopped"));
    assert!(!log.contains("KOMUT gizli"), "{log}");
}

fn attach_to_running_server() {
    let e = setup("");
    // boş bir port bul; ensure_rcon oyun portu + 10 kullanır
    let free = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    fs::write(e.path().join("server.properties"), format!("server-port={}\n", free - 10)).unwrap();
    let other = ServerProcess::new(e.server.profile().clone());
    assert!(!other.attach(), "çalışmayan sunucuya bağlanıldı");
    e.server.start().unwrap();
    e.wait_state(State::Running);
    assert!(attach::rcon_settings(&e.path()).is_some_and(|(p, pw)| p == free && pw.len() == 32));

    let events = other.subscribe();
    assert!(other.attach());
    assert!(other.is_external() && other.can_send());
    assert_eq!(other.pid(), e.server.pid());
    assert!(other.history().iter().any(|l| l == "[12:00:00 INFO]: Done (0.7s)! For help, type \"help\""));
    let line = |want: &str| {
        let end = Instant::now() + Duration::from_secs(10);
        while let Ok(ev) = events.recv_timeout(end.saturating_duration_since(Instant::now())) {
            if matches!(&ev, Event::Line(l) if l.contains(want))
                || ev == Event::State(State::Stopped) && want.is_empty()
            {
                return;
            }
        }
        panic!("gelmedi: {want}");
    };
    other.send("list").unwrap();
    line("YANIT list");
    other.send("uzun").unwrap(); // birden çok pakete bölünen yanıt
    line("SON");
    e.server.send("konsoldan").unwrap();
    line("[12:00:00 INFO]: KOMUT konsoldan"); // logdan izlenir
    other.stop().unwrap();
    line("");
    assert!(!other.crashed());
    e.wait_state(State::Stopped);
}

fn commands(s: &ServerProcess) -> Vec<String> {
    s.history().iter().filter_map(|l| l.split_once("KOMUT ").map(|x| x.1.to_owned())).collect()
}

fn live_backup_pauses_saving() {
    let e = setup("");
    drop(SavePause::begin(&e.server)); // kapalı sunucuda hemen döner
    e.server.start().unwrap();
    e.wait_state(State::Running);
    let pause = SavePause::begin(&e.server);
    // "Saved the game" gelene kadar beklenmiş olmalı
    assert!(e.server.history().iter().any(|l| l.contains("Saved the game")));
    assert_eq!(commands(&e.server), ["save-off", "save-all flush"]);
    drop(pause);
    e.wait_line("KOMUT save-on");
}

fn app_of(e: &Env) -> Arc<App> {
    App::new(e.server.profile().clone(), &Lang::default(), &Default::default())
}

fn until(what: &str, f: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(15);
    while !f() {
        assert!(Instant::now() < end, "beklenen olmadı: {what}");
        std::thread::sleep(Duration::from_millis(30));
    }
}

fn scheduled_tasks_run() {
    let e = setup("");
    fs::create_dir(e.path().join("world")).unwrap();
    fs::write(e.path().join("world/level.dat"), "x").unwrap();
    let app = app_of(&e);
    let (sch, srv) = (&app.scheduler, &app.server);
    let notes: Arc<Mutex<Vec<String>>> = Arc::default();
    let n2 = notes.clone();
    sch.set_notify(move |name, status| n2.lock().unwrap().push(format!("{name}|{status}")));
    let now = chrono::Local::now().naive_local();
    let run = |t: &Task| sch.run(t, now).to_string();

    let mut cmd = Task::new(Action::Command);
    assert_eq!(run(&cmd), "Atlandı: sunucu kapalı.");
    assert_eq!(run(&Task::new(Action::Start)), "Başlatıldı.");
    until("açılma", || srv.state() == State::Running);
    assert_eq!(run(&Task::new(Action::Start)), "Atlandı: sunucu zaten açık.");
    assert_eq!(run(&cmd), "Atlandı: komut yok.");
    cmd.command = "/say a\n\n  op Ali \n".into();
    srv.profile().set("safe_mode", 2).unwrap();
    assert_eq!(run(&cmd), "1 komut gönderildi, 1 komut güvenli mod yüzünden engellendi.");
    srv.profile().set("safe_mode", 0).unwrap();
    assert_eq!(run(&cmd), "2 komut gönderildi.");
    until("komutlar", || commands(srv) == ["say a", "say a", "op Ali"]);

    // zamanlayıcı: geri sayım uyarısı, sonra görevin kendisi, yalnızca bir kez
    let day = now.date().and_hms_opt(12, 0, 0).unwrap();
    let at = |s: i64| day + chrono::Duration::seconds(s);
    let mut stop = Task::new(Action::Stop);
    stop.time = (12, 1);
    stop.name = "Öğlen".into();
    sch.upsert(stop.clone()).unwrap();
    assert!(!sch.tick(at(0))); // 60 sn kala uyarının anı ilk turda kaçtı, geçilir
    assert!(!sch.tick(at(1)));
    assert!(!sch.tick(at(50)));
    until("uyarı", || commands(srv).iter().any(|c| c.contains("spypaper.stop.warn.10")));
    assert!(!commands(srv).iter().any(|c| c.contains("warn.60")));
    assert!(sch.tick(at(60)));
    assert!(!sch.tick(at(61)));
    until("kapanma", || !srv.is_running());
    assert!(!srv.crashed());
    assert_eq!(sch.tasks()[0].last_run, at(60).format("%Y-%m-%dT%H:%M:%S").to_string());
    assert_eq!(sch.result(&stop.id).unwrap().1.to_string(), "Durduruldu.");
    // uykudan uyanınca aradakiler çalışmaz
    stop.time = (13, 0);
    sch.upsert(stop.clone()).unwrap();
    assert!(!sch.tick(at(7200)) && !sch.tick(at(7201)));
    sch.remove(&stop.id).unwrap();

    srv.start().unwrap();
    until("açılma", || srv.state() == State::Running);
    assert_eq!(run(&Task::new(Action::Backup)), "Yedek alınıyor…");
    until("yedek", || app.backups().list().len() == 1 && commands(srv).last().is_some_and(|c| c == "save-on"));
    until("yedek bildirimi", || {
        notes.lock().unwrap().last().unwrap().starts_with("Yedek al|Yedek alındı: world_backup_")
    });
    let (restart, id) = (Task::new(Action::Restart), srv.run_id());
    assert_eq!(run(&restart), "Yeniden başlatılıyor.");
    assert_eq!(run(&restart), "Atlandı: önceki çalışma sürüyor.");
    until("yeniden başlama", || srv.run_id() == id + 1 && srv.state() == State::Running);
    srv.stop().unwrap();
    until("kapanma", || !srv.is_running());
}

fn maintenance_kicks_and_restores() {
    use spypaper_core::maintenance::Change;
    let e = setup("");
    let sp = e.path();
    let wl = r#"[{"uuid":"u1","name":"Ali"}]"#;
    fs::write(sp.join("server.properties"), "motd=Eski\nwhite-list=false\n").unwrap();
    fs::write(sp.join("whitelist.json"), wl).unwrap();
    fs::write(sp.join("ops.json"), r#"[{"name":"opcu"}]"#).unwrap();
    let app = app_of(&e);
    let (m, srv) = (&app.maintenance, &app.server);
    srv.profile().set("rcon_attach", false).unwrap();
    srv.start().unwrap();
    until("açılma", || srv.state() == State::Running);
    srv.send("gir").unwrap();
    until("giriş", || {
        app.logs.lock().unwrap().poll();
        app.online_players() == ["Ali", "Opcu"]
    });
    m.enable_now().unwrap();
    m.enable_now().unwrap(); // ikinci kez bir şey yapmaz
    until("atma", || commands(srv).len() == 3);
    assert_eq!(commands(srv)[..2], ["whitelist reload", "whitelist on"]);
    assert!(commands(srv)[2].starts_with("kick Ali "), "{:?}", commands(srv)); // OP atılmaz
    assert_eq!(fs::read_to_string(sp.join("whitelist.json")).unwrap().trim(), "[]");
    m.disable().unwrap();
    until("bitiş", || commands(srv).len() == 5);
    assert_eq!(commands(srv)[3..], ["whitelist reload", "whitelist off"]);
    assert!(fs::read_to_string(sp.join("whitelist.json")).unwrap().contains("Ali"));
    assert_eq!(app.properties().get("motd").unwrap(), "Eski");

    // okunamayan whitelist boş sanılmaz: bakım başlamaz, dosyaya dokunulmaz
    fs::write(sp.join("whitelist.json"), "[{bozuk").unwrap();
    assert!(m.enable_now().unwrap_err().to_string().contains("whitelist.json"));
    assert!(!m.active());
    assert_eq!(fs::read_to_string(sp.join("whitelist.json")).unwrap(), "[{bozuk");
    fs::write(sp.join("whitelist.json"), wl).unwrap();

    // planlı bakım: uyarı, başlama, kendiliğinden bitme; aynı pencere yeniden başlamaz
    let mut plan = m.plan();
    (plan.enabled, plan.days, plan.time, plan.duration, plan.backup) = (true, (0..7).collect(), (4, 0), 30, false);
    m.set_plan(&plan).unwrap();
    let day = chrono::NaiveDate::from_ymd_opt(2027, 1, 1).unwrap();
    let t = |h, mi, s| day.and_hms_opt(h, mi, s).unwrap();
    assert_eq!(m.next_start(t(3, 0, 0)), Some(t(4, 0, 0)));
    assert_eq!(m.tick(t(3, 59, 1)).unwrap(), None);
    until("uyarı", || commands(srv).iter().any(|c| c.contains("maint.warn.60")));
    assert_eq!(m.tick(t(4, 0, 0)).unwrap(), Some(Change::Started));
    assert_eq!(m.until(), Some(t(4, 30, 0)));
    assert_eq!(m.tick(t(4, 29, 59)).unwrap(), None);
    assert_eq!(m.tick(t(4, 30, 0)).unwrap(), Some(Change::Ended));
    assert_eq!(m.tick(t(4, 29, 0)).unwrap(), None);
    assert_eq!(m.next_start(t(4, 10, 0)), Some(t(4, 0, 0) + chrono::Duration::days(1)));
    srv.stop().unwrap();
    until("kapanma", || !srv.is_running());
}

fn watchdog_restarts_after_a_crash() {
    let e = setup("");
    let app = app_of(&e);
    let srv = &app.server;
    let t0 = Instant::now();
    let at = |s: u64| t0 + Duration::from_secs(s);
    let crash = || {
        until("açılma", || srv.state() == State::Running);
        srv.send("cok").unwrap();
        until("çökme", || !srv.is_running());
        assert!(srv.crashed());
    };
    srv.start().unwrap();
    crash();
    app.watch_crashes(at(20)); // ayar kapalı: yeniden başlatılmaz
    app.watch_crashes(at(60));
    assert!(!srv.is_running());

    srv.profile().set("auto_restart", true).unwrap();
    srv.start().unwrap();
    crash();
    app.watch_crashes(at(100));
    app.watch_crashes(at(105));
    assert!(!srv.is_running());
    app.watch_crashes(at(111));
    assert!(srv.is_running());
    crash();
    app.watch_crashes(at(200));
    app.watch_crashes(at(211));
    crash();
    app.watch_crashes(at(300)); // 10 dakikada üçüncü: vazgeçilir
    app.watch_crashes(at(400));
    assert!(!srv.is_running());
    assert!(srv.history().last().unwrap().contains("otomatik yeniden başlatma durduruldu"));
    // isteyerek durdurma çökme sayılmaz
    srv.start().unwrap();
    until("açılma", || srv.state() == State::Running);
    srv.stop().unwrap();
    until("kapanma", || !srv.is_running());
    app.watch_crashes(at(2000));
    app.watch_crashes(at(2100));
    assert!(!srv.is_running());
}

fn tps_is_measured_quietly() {
    let e = setup("");
    let app = app_of(&e);
    let (srv, perf) = (&app.server, &app.perf);
    let time = chrono::NaiveDate::from_ymd_opt(2027, 1, 1).unwrap().and_hms_opt(0, 0, 0).unwrap();
    perf.tick(Instant::now(), time);
    assert_eq!(perf.status(), Status::Stopped);
    srv.start().unwrap();
    until("açılma", || srv.state() == State::Running);
    let t0 = Instant::now();
    let tick = |s: u64| perf.tick(t0 + Duration::from_secs(s), time);
    tick(1);
    assert_eq!(perf.status(), Status::Waiting);
    tick(7); // sorar
    srv.send("isaret").unwrap(); // kullanıcı komutu gizlemeyi bitirir
    until("komut", || commands(srv).contains(&"isaret".to_string()));
    tick(12);
    tick(22); // yeniden sorar, bu kez araya giren yok
    let replies = || fs::read_to_string(srv.profile().path().join("logs/latest.log")).unwrap();
    until("yanıt", || replies().matches("Average time per tick").count() == 2);
    std::thread::sleep(Duration::from_millis(300));
    tick(27);
    assert_eq!(perf.status(), Status::Ok);
    let s = perf.latest().unwrap();
    assert_eq!((s.tps, s.mspt), (Some(16.0), Some(62.5)));
    let shown = srv.history().iter().filter(|l| l.contains("Average time")).count();
    assert!(shown <= 1, "{:?}", srv.history());
    srv.profile().set("perf_monitor", false).unwrap();
    tick(60);
    assert_eq!(perf.status(), Status::Off);
    srv.stop().unwrap();
    until("kapanma", || !srv.is_running());
}

/// Yapay zekanın yanıtı yalnızca sohbet metnine ve sabit bot komutlarına dönüşür.
fn players_can_ask_in_chat() {
    let e = setup("");
    let path = e.path();
    fs::create_dir(path.join("mods")).unwrap();
    fs::write(path.join("mods/fabric-carpet-1.jar"), "").unwrap();
    fs::create_dir(path.join(".fabric")).unwrap();
    fs::write(path.join("fabric-server-launch.jar"), "").unwrap();
    let app = app_of(&e);
    let on = serde_json::json!({"enabled": true, "bots": true, "cooldown": 0});
    app.profile().set("ingame_ai", on).unwrap();
    app.bots.put(spypaper_core::bots::Bot { name: "FarmBot".into(), ..Default::default() }).unwrap();
    app.ingame.connect(Arc::new(|system, question| {
        assert!(question.starts_with("Ali: "));
        Ok(if system.contains("You are FarmBot") { "Geldim!\nACTION: come" } else { "**Kaz**\n/op Ali\nACTION: op" }
            .into())
    }));
    let srv = &app.server;
    srv.start().unwrap();
    until("açılma", || srv.state() == State::Running);
    srv.send("sohbet @esplora elmas nerede?").unwrap();
    srv.send("sohbet merhaba FarmBot").unwrap();
    srv.send("sohbet FarmBot, gel").unwrap();
    until("bot komutu", || commands(srv).contains(&"tp FarmBot Ali".to_string()));
    until("yanıt", || commands(srv).iter().any(|c| c.contains("Kaz /op Ali")));
    let all = commands(srv);
    assert_eq!(all.len(), 3, "{all:?}");
    assert_eq!(all.iter().filter(|c| c.starts_with("tellraw @a ")).count(), 2, "{all:?}");
    srv.stop().unwrap();
    until("kapanma", || !srv.is_running());
}

fn loader_is_installed() {
    let body = || common::Page::from(b"kurulum".to_vec());
    let web = common::serve(["neo", "forge", "bozuk"].map(|n| (format!("https://s/{n}"), body())).into());
    let net = spypaper_core::net::Net::new("").with_mirror(&web.base);
    let java = std::env::current_exe().unwrap().to_string_lossy().into_owned();
    let run = |kind, url: &str, version: &str, label: &str, file: &str| {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join("paper-1.jar"), "eski").unwrap();
        let b = Build {
            kind,
            version: version.into(),
            label: label.into(),
            url: format!("https://s/{url}"),
            file: file.into(),
            check: spypaper_core::net::Check::None,
            size: 0,
            beta: false,
        };
        let mut lines = Vec::new();
        let log = &mut |l: &str| lines.push(l.to_owned());
        let got = software::install(&net, &b, d.path(), "paper-1.jar", &java, &mut |_, _| true, log);
        assert!(lines.iter().any(|l| l.starts_with("kuruluyor")) && lines.iter().any(|l| l.contains("hata akışı")));
        assert!(!d.path().join(file).exists() && !d.path().join(format!("{file}.log")).exists());
        (got, d.path().join("paper-1.jar").exists())
    };
    let args = if cfg!(windows) { "win_args.txt" } else { "unix_args.txt" };
    let neo = run(Kind::NeoForge, "neo", "1.21.1", "21.1.77", "neoforge-21.1.77-installer.jar");
    assert_eq!(neo, (Ok(format!("libraries/net/neoforged/neoforge/21.1.77/{args}")), false));
    let old = run(Kind::Forge, "forge", "1.16.5", "36.2.34", "forge-1.16.5-36.2.34-installer.jar");
    assert_eq!(old, (Ok("forge-1.16.5-36.2.34.jar".into()), false));
    let (e, kept) = run(Kind::Forge, "bozuk", "1.16.5", "1", "bozuk-installer.jar");
    assert!(e.unwrap_err().to_string().contains("çıkış kodu 4") && kept); // eski jar yerinde kalır
}

#[derive(Default)]
struct Steps(Mutex<Vec<String>>);

impl Watch for Steps {
    fn progress(&self, _: u64, _: u64) -> bool {
        true
    }
    fn files(&self, _: usize, _: usize) {}
    fn stage(&self, text: Text) {
        self.0.lock().unwrap().push(text.to_string());
    }
    fn log(&self, _: &str) {}
    fn alive(&self) -> bool {
        true
    }
}

/// Yeni yazılım önce kopyada açılır: açılmazsa asıl sunucu olduğu gibi kalır.
fn updates_are_tried_on_a_copy() {
    let e = setup("");
    let sp = e.path();
    for (f, text) in [
        ("server.properties", "level-name=world\nserver-port=25565\n"),
        ("plugins/Dukkan-2.1.jar", "x"),
        ("world/level.dat", "x"),
        ("world_nether/DIM-1/region/r.0.0.mca", "x"),
        ("logs/latest.log", "x"),
    ] {
        fs::create_dir_all(sp.join(f).parent().unwrap()).unwrap();
        fs::write(sp.join(f), text).unwrap();
    }
    let app = app_of(&e);
    app.profile().set("jar_name", "paper-26.4-5.jar").unwrap();
    fs::rename(sp.join("server.jar"), sp.join("paper-26.4-5.jar")).unwrap();
    let pages = [("https://s/iyi.jar", "iyi"), ("https://s/bozuk.jar", "bozuk")];
    let web = common::serve(pages.map(|(u, b)| (u.to_owned(), b.as_bytes().to_vec().into())).into());
    let net = Net::new("").with_mirror(&web.base);
    let build = |name: &str| Build {
        kind: Kind::Fabric,
        version: "26.4".into(),
        label: "0.18".into(),
        url: format!("https://s/{name}.jar"),
        file: "fabric-server-mc.26.4-loader.0.18-launcher.1.jar".into(),
        check: Check::None,
        size: 0,
        beta: false,
    };
    let java = app.profile().text("java_path");
    let o = Options { migrate: true, trial: true, backup: true };
    let steps = Steps::default();
    match upgrade::run(&net, &app, &build("bozuk"), &java, o, &steps).unwrap() {
        Outcome::TrialFailed { lines, .. } => assert!(lines[0].contains("Could not load 'plugins/Dukkan")),
        r => panic!("{r:?}"),
    }
    assert_eq!(app.profile().text("jar_name"), "paper-26.4-5.jar");
    assert!(sp.join("plugins/Dukkan-2.1.jar").is_file() && !sp.join("backups").exists());
    assert!(!fs::read_dir(e.dir.path()).unwrap().flatten().any(|d| d.file_name().to_string_lossy().contains("trial")));

    let Outcome::Done { jar, moved } = upgrade::run(&net, &app, &build("iyi"), &java, o, &steps).unwrap() else {
        panic!("deneme başarısız")
    };
    assert_eq!((app.profile().text("jar_name"), jar.starts_with("fabric-server")), (jar.clone(), true));
    assert!(moved.unwrap().join("plugins/Dukkan-2.1.jar").is_file());
    assert!(sp.join("world/DIM-1/region/r.0.0.mca").is_file() && sp.join("backups/jars").is_dir());
    assert!(fs::read_to_string(sp.join("server.properties")).unwrap().contains("server-port=25565"));
    assert!(steps.0.lock().unwrap().iter().any(|s| s.starts_with("Deneme başarılı")));
    assert!(app.server.check_idle().is_ok());
}
