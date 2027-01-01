//! Süreç yönetimi testleri. Bu program "nogui" parametresiyle çağrılınca sahte bir Minecraft sunucusu gibi davranır;
//! böylece testler üç işletim sisteminde de Java olmadan çalışır.
use spypaper_core::{attach, Event, ServerProcess, Settings, State};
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
    if args.iter().any(|a| a == "uyu") {
        return std::thread::sleep(Duration::from_secs(20));
    }
    let tests: [(&str, fn()); 9] = [
        ("lifecycle", lifecycle),
        ("chat_cannot_change_state", chat_cannot_change_state),
        ("crash_is_reported", crash_is_reported),
        ("stop_while_starting", stop_while_starting),
        ("start_errors", start_errors),
        ("command_injection", command_injection),
        ("leftover_child_does_not_block", leftover_child_does_not_block),
        ("hooks_and_filters", hooks_and_filters),
        ("attach_to_running_server", attach_to_running_server),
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
            l => say(&format!("KOMUT {l}")),
        }
    }
    loop {
        std::thread::sleep(Duration::from_secs(1)); // stdin kapandı ama sunucu yaşar (Spypaper kapanmış gibi)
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
