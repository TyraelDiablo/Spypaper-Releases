//! Sunucu sürecini başlatma, durdurma ve konsolu (core/server.py).
//!
//! Arayüzden bağımsızdır: [`ServerProcess::subscribe`] ile olaylar bir kanaldan okunur. Çekirdeğin diğer parçaları
//! (hile koruması, Discord…) kancalarla bağlanır; kancalar hiçbir kilit tutulmadan çağrılır.
use crate::attach::{self, LogTail};
use crate::bedrock;
use crate::logline::{self, Phase};
use crate::rcon::Rcon;
use crate::{detect, javaargs, webrtc, Error, Result, ServerProfile};
use std::collections::VecDeque;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, PipeReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};
use std::thread;
use std::time::{Duration, Instant};

const HISTORY: usize = 5000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Stopped,
    Starting,
    Running,
    Stopping,
}

impl State {
    pub fn as_str(self) -> &'static str {
        match self {
            State::Stopped => "stopped",
            State::Starting => "starting",
            State::Running => "running",
            State::Stopping => "stopping",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Line(String),
    State(State),
}

type LineHook = Arc<dyn Fn(&str) + Send + Sync>;
type Filter = Arc<dyn Fn(&str) -> bool + Send + Sync>;
type StateHook = Arc<dyn Fn(State) + Send + Sync>;
/// Sunucu başlamadan hemen önce; döndürdüğü satırlar konsolun başında gösterilir.
type PrestartHook = Arc<dyn Fn(&Path) -> Vec<String> + Send + Sync>;
type BackupHook = Arc<dyn Fn(&Path) + Send + Sync>;

#[derive(Default)]
struct Hooks {
    line: RwLock<Vec<LineHook>>,
    sent: RwLock<Vec<LineHook>>,
    state: RwLock<Vec<StateHook>>,
    filter: RwLock<Vec<Filter>>,
    prestart: RwLock<Vec<PrestartHook>>,
    backup: RwLock<Vec<BackupHook>>,
}

#[derive(Clone)]
enum Input {
    Pipe(Arc<Mutex<ChildStdin>>),
    Rcon(Arc<Rcon>),
    /// Dışarıda açık kalmış, RCON'u kapalı sunucu: konsol yalnızca okunur.
    ReadOnly,
}

struct Running {
    input: Input,
    child: Option<Arc<Mutex<Child>>>,
    pid: u32,
    bedrock: bool,
}

struct St {
    state: State,
    /// Tehlikeli Bölge dosyalarla uğraşırken sunucu (görev ya da çökme bekçisiyle de) başlatılamaz.
    held: bool,
    /// Süren yedekler; bitmeden dosyalara dokunulmaz.
    backups: usize,
    proc: Option<Running>,
    history: VecDeque<String>,
    pending: Vec<String>,
    stop_requested: bool,
    crashed: bool,
    exit_code: Option<i32>,
    run_id: u64,
}

struct Inner {
    profile: ServerProfile,
    st: Mutex<St>,
    hooks: Hooks,
    subs: Mutex<Vec<Sender<Event>>>,
}

/// Sunucunun kendi kancalarında kullanılan, onu ayakta tutmayan başvuru.
#[derive(Clone)]
pub(crate) struct WeakServer(std::sync::Weak<Inner>);

impl WeakServer {
    pub fn upgrade(&self) -> Option<ServerProcess> {
        self.0.upgrade().map(ServerProcess)
    }
}

pub(crate) struct Hold(ServerProcess);

impl Drop for Hold {
    fn drop(&mut self) {
        self.0.st().held = false;
    }
}

pub(crate) struct BackingUp(ServerProcess);

impl Drop for BackingUp {
    fn drop(&mut self) {
        self.0.st().backups -= 1;
    }
}

fn busy() -> Error {
    Error::new("Sunucunun dosyalarında bir işlem sürüyor; bitmesini bekle.")
}

/// Kopyalanabilir; bütün kopyalar aynı sunucuyu yönetir.
#[derive(Clone)]
pub struct ServerProcess(Arc<Inner>);

impl ServerProcess {
    pub fn new(profile: ServerProfile) -> Self {
        let st = St {
            state: State::Stopped,
            held: false,
            backups: 0,
            proc: None,
            history: VecDeque::new(),
            pending: Vec::new(),
            stop_requested: false,
            crashed: false,
            exit_code: None,
            run_id: 0,
        };
        Self(Arc::new(Inner { profile, st: Mutex::new(st), hooks: Hooks::default(), subs: Mutex::default() }))
    }

    pub(crate) fn downgrade(&self) -> WeakServer {
        WeakServer(Arc::downgrade(&self.0))
    }

    fn st(&self) -> MutexGuard<'_, St> {
        self.0.st.lock().unwrap_or_else(|e| e.into_inner())
    }

    // ---- bilgi
    pub fn profile(&self) -> &ServerProfile {
        &self.0.profile
    }

    pub fn state(&self) -> State {
        self.st().state
    }

    pub fn is_running(&self) -> bool {
        self.state() != State::Stopped
    }

    pub fn pid(&self) -> Option<u32> {
        self.st().proc.as_ref().map(|p| p.pid)
    }

    /// Spypaper'ın başlatmadığı, sonradan bağlanılan sunucu mu?
    pub fn is_external(&self) -> bool {
        self.st().proc.as_ref().is_some_and(|p| p.child.is_none())
    }

    /// Çalışan sunucu Bedrock mu? (kapalıyken false)
    pub fn is_bedrock(&self) -> bool {
        self.st().proc.as_ref().is_some_and(|p| p.bedrock)
    }

    pub fn can_send(&self) -> bool {
        self.st().proc.as_ref().is_some_and(|p| !matches!(p.input, Input::ReadOnly))
    }

    /// Son kapanış beklenmedik miydi (durdurulması istenmeden kapandı)?
    pub fn crashed(&self) -> bool {
        self.st().crashed
    }

    pub fn exit_code(&self) -> Option<i32> {
        self.st().exit_code
    }

    /// Her başlatmada artar.
    pub fn run_id(&self) -> u64 {
        self.st().run_id
    }

    pub fn history(&self) -> Vec<String> {
        self.st().history.iter().cloned().collect()
    }

    // ---- olaylar
    /// Bundan sonraki olaylar. Alıcı bırakılınca abonelik kendiliğinden biter.
    pub fn subscribe(&self) -> Receiver<Event> {
        let (tx, rx) = channel();
        self.0.subs.lock().unwrap().push(tx);
        rx
    }

    fn emit(&self, e: Event) {
        self.0.subs.lock().unwrap().retain(|s| s.send(e.clone()).is_ok());
    }

    /// Gösterilen her satırda.
    pub fn on_line(&self, f: impl Fn(&str) + Send + Sync + 'static) {
        self.0.hooks.line.write().unwrap().push(Arc::new(f));
    }

    /// Gönderilen her komutta.
    pub fn on_send(&self, f: impl Fn(&str) + Send + Sync + 'static) {
        self.0.hooks.sent.write().unwrap().push(Arc::new(f));
    }

    pub fn on_state(&self, f: impl Fn(State) + Send + Sync + 'static) {
        self.0.hooks.state.write().unwrap().push(Arc::new(f));
    }

    /// `true` dönerse satır panelin kendi sorgusunun yanıtıdır, gösterilmez.
    pub fn add_filter(&self, f: impl Fn(&str) -> bool + Send + Sync + 'static) {
        self.0.hooks.filter.write().unwrap().push(Arc::new(f));
    }

    /// Yedek alınınca (güvenlik yedekleri hariç) zip'in yoluyla çağrılır.
    pub fn on_backup(&self, f: impl Fn(&Path) + Send + Sync + 'static) {
        self.0.hooks.backup.write().unwrap().push(Arc::new(f));
    }

    pub(crate) fn backed_up(&self, zip: &Path) {
        for h in snapshot(&self.0.hooks.backup) {
            h(zip);
        }
    }

    pub fn before_start(&self, f: impl Fn(&Path) -> Vec<String> + Send + Sync + 'static) {
        self.0.hooks.prestart.write().unwrap().push(Arc::new(f));
    }

    fn set_state(&self, state: State) {
        self.st().state = state;
        for h in snapshot(&self.0.hooks.state) {
            h(state);
        }
        self.emit(Event::State(state));
    }

    fn filtered(&self, line: &str) -> bool {
        snapshot(&self.0.hooks.filter).iter().any(|f| f(line))
    }

    /// Konsola panelin kendi satırını yazar: "[Spypaper] …".
    pub fn note(&self, text: &str) {
        self.show(format!("[Spypaper] {text}"));
    }

    fn show(&self, line: String) {
        {
            let mut st = self.st();
            if st.history.len() == HISTORY {
                st.history.pop_front();
            }
            st.history.push_back(line.clone());
        }
        for h in snapshot(&self.0.hooks.line) {
            h(&line);
        }
        self.emit(Event::Line(line));
    }

    /// Sunucuyu kapalı tutar; dönen değer bırakılınca yeniden başlatılabilir. Sunucu açıksa ya da başka bir iş
    /// sürüyorsa hata.
    pub(crate) fn hold(&self) -> Result<Hold> {
        let mut st = self.st();
        if st.state != State::Stopped {
            return Err(Error::new("Önce sunucuyu durdur."));
        }
        if st.backups > 0 {
            return Err(Error::new("Yedek alınıyor; bitmesini bekle."));
        }
        if std::mem::replace(&mut st.held, true) {
            return Err(busy());
        }
        Ok(Hold(self.clone()))
    }

    /// Yedek sürerken dünya silinmesin ya da değiştirilmesin. Dosyalarda süren bir işlem varsa bitmesini bekler.
    pub(crate) fn backing_up(&self) -> BackingUp {
        loop {
            let mut st = self.st();
            if !st.held {
                st.backups += 1;
                return BackingUp(self.clone());
            }
            drop(st);
            thread::sleep(Duration::from_millis(200));
        }
    }

    /// Dosyalarda süren bir işlem ya da yedek varsa hata.
    pub fn check_idle(&self) -> Result<()> {
        let st = self.st();
        if st.held || st.backups > 0 {
            return Err(busy());
        }
        Ok(())
    }

    // ---- başlatma
    pub fn start(&self) -> Result<()> {
        {
            let mut st = self.st();
            if st.state != State::Stopped {
                return Err(Error::new("Sunucu zaten çalışıyor!"));
            }
            if st.held {
                return Err(busy());
            }
            st.state = State::Starting; // ikinci bir start() araya giremesin
            st.pending.clear();
        }
        let started = self.launch();
        if started.is_err() {
            self.st().state = State::Stopped;
        }
        started
    }

    fn launch(&self) -> Result<()> {
        let profile = &self.0.profile;
        let path = profile.path();
        let is_bedrock = bedrock::is_bedrock(&path);
        let file = if is_bedrock { bedrock::exe_name().to_owned() } else { profile.text("jar_name") };
        if file.is_empty() || !path.join(&file).is_file() {
            return Err(Error::new("Klasörde '{jar}' bulunamadı:\n{path}")
                .with("jar", file)
                .with("path", path.display()));
        }
        let mut notes = Vec::new();
        for h in snapshot(&self.0.hooks.prestart) {
            notes.extend(h(&path));
        }
        let mut cmd = if is_bedrock { bedrock_command(&path) } else { self.java_command(&path, &file)? };
        if !is_bedrock && profile.get("rcon_attach") != false {
            if let Err(e) = attach::ensure_rcon(&path) {
                eprintln!("[attach] {e}");
            }
        }
        let fail = |e: io::Error| Error::new("Sunucu başlatılamadı:\n{e}").with("e", e);
        let (out, writer) = io::pipe().map_err(fail)?;
        cmd.current_dir(&path).stdin(Stdio::piped()).stdout(writer.try_clone().map_err(fail)?).stderr(writer);
        detach(&mut cmd);
        let mut child = cmd.spawn().map_err(fail)?;
        drop(cmd); // borunun bizdeki yazma ucu kapansın; yoksa sunucu kapanınca okuma bitmez
        let stdin = child.stdin.take().expect("stdin boru olarak açıldı");
        let pid = child.id();
        let child = Arc::new(Mutex::new(child));
        // BDS log dosyası yazmaz; log sayfası ve çökme incelemesi için konsol logs/latest.log'a yazılır
        let log = is_bedrock.then(|| bedrock_log(&path)).flatten();
        self.begin(Running {
            input: Input::Pipe(Arc::new(Mutex::new(stdin))),
            child: Some(child.clone()),
            pid,
            bedrock: is_bedrock,
        });
        for n in notes {
            self.note(&n);
        }
        self.set_state(State::Starting);
        let me = self.clone();
        thread::spawn(move || me.watch_child(child, out, log));
        Ok(())
    }

    fn begin(&self, proc: Running) {
        let mut st = self.st();
        st.history.clear();
        st.stop_requested = false;
        st.crashed = false;
        st.exit_code = None;
        st.run_id += 1;
        st.proc = Some(proc);
    }

    fn java_command(&self, path: &Path, jar: &str) -> Result<Command> {
        let p = &self.0.profile;
        let mut cmd = Command::new(p.text("java_path"));
        cmd.arg(format!("-Xmx{}", p.text("ram_max"))).arg(format!("-Xms{}", p.text("ram_min"))).args([
            // Windows'ta Java konsolu yerel kod sayfasıyla (ör. cp1254) yazar; panel UTF-8 okur
            "-Dfile.encoding=UTF-8",
            "-Dstdout.encoding=UTF-8",
            "-Dstderr.encoding=UTF-8",
            // Türkçe Windows'ta "definition".upper() gibi dönüşümler noktasız ı/İ üretip mod/eklentileri bozar
            "-Duser.language=en",
            "-Duser.country=US",
        ]);
        let own = javaargs::parse(&p.text("java_args"))?;
        if cfg!(target_os = "android") && !own.iter().any(|a| a.contains("log4j.configuration")) {
            cmd.args(quiet_hardware(path, &detect::software(path)));
        }
        if !own.iter().any(|a| a.contains("libdatachannel.native")) {
            cmd.args(webrtc::argument(path).ok().flatten()); // olmazsa nedenini App konsola yazar
        }
        cmd.args(own);
        if jar.ends_with("_args.txt") {
            // Forge 1.17+ / NeoForge: jar yok, argüman dosyalarıyla başlatılır
            if path.join("user_jvm_args.txt").exists() {
                cmd.arg("@user_jvm_args.txt");
            }
            cmd.arg(format!("@{jar}"));
        } else {
            cmd.args(["-jar", jar]);
        }
        cmd.arg("nogui");
        Ok(cmd)
    }

    /// Sunucu klasöründe hâlâ çalışan bir java süreci varsa ona bağlanır.
    pub fn attach(&self) -> bool {
        if self.is_running() {
            return false;
        }
        let path = self.0.profile.path();
        let Some(found) = attach::find_process(&path) else { return false };
        let input = attach::connect_rcon(&path).map_or(Input::ReadOnly, |r| Input::Rcon(Arc::new(r)));
        let log = path.join("logs").join("latest.log");
        {
            let mut st = self.st();
            if st.state != State::Stopped {
                return false;
            }
            st.state = State::Running;
        }
        self.begin(Running { input, child: None, pid: found.pid, bedrock: false });
        let tail = LogTail::at_end(log.clone());
        let old: Vec<String> = attach::last_lines(&log, 300).into_iter().filter(|l| !self.filtered(l)).collect();
        self.st().history.extend(old);
        self.set_state(State::Running);
        let me = self.clone();
        thread::spawn(move || me.watch_external(found, tail));
        true
    }

    // ---- izleme
    fn watch_child(&self, child: Arc<Mutex<Child>>, out: PipeReader, mut log: Option<File>) {
        let (tx, drained) = channel::<()>();
        let me = self.clone();
        thread::spawn(move || {
            let mut r = BufReader::new(out);
            let mut buf = Vec::new();
            while matches!(r.read_until(b'\n', &mut buf), Ok(n) if n > 0) {
                let line = String::from_utf8_lossy(&buf).trim_end().to_owned();
                buf.clear();
                if let Some(f) = &mut log {
                    let _ = writeln!(f, "{line}");
                }
                me.handle(line);
            }
            drop(tx);
        });
        let code = loop {
            match child.lock().unwrap().try_wait() {
                Ok(Some(s)) => break s.code(),
                Ok(None) => {}
                Err(_) => break None,
            }
            thread::sleep(Duration::from_millis(100));
        };
        // Son satırlar okunsun. Sunucunun açtığı başka bir program boruyu açık tutuyorsa sonsuza dek beklenmez.
        let _ = drained.recv_timeout(Duration::from_secs(3));
        self.finish(code);
    }

    fn watch_external(&self, found: attach::Found, mut tail: LogTail) {
        let mut sys = sysinfo::System::new();
        loop {
            let alive = found.alive(&mut sys);
            tail.poll().into_iter().for_each(|l| self.handle(l));
            if !alive {
                break;
            }
            thread::sleep(Duration::from_millis(250));
        }
        self.finish(None);
    }

    fn handle(&self, line: String) {
        match logline::phase(&line) {
            Some(Phase::Ready) => self.ready(),
            Some(Phase::Stopping) => {
                // konsoldan ya da oyundan verilen /stop da isteyerek durdurmadır
                let changed = {
                    let mut st = self.st();
                    st.stop_requested = true;
                    st.state != State::Stopping
                };
                if changed {
                    self.set_state(State::Stopping);
                }
            }
            None => {}
        }
        if !self.filtered(&line) {
            self.show(line);
        }
    }

    fn ready(&self) {
        let (pending, stop) = {
            let mut st = self.st();
            match st.state {
                State::Starting => (std::mem::take(&mut st.pending), false),
                // açılırken durdurulması istendi; 26.4'ten beri sunucu açılırken komutları reddettiğinden yinelenir
                State::Stopping => (Vec::new(), true),
                _ => return,
            }
        };
        if stop {
            let _ = self.write("stop");
            return;
        }
        self.set_state(State::Running);
        for c in pending {
            let _ = self.send(&c);
        }
    }

    fn finish(&self, code: Option<i32>) {
        {
            let mut st = self.st();
            st.proc = None;
            st.pending.clear();
            st.exit_code = code;
            st.crashed = !st.stop_requested;
        }
        self.set_state(State::Stopped);
    }

    /// Durdurur, süreç kapanınca yeniden başlatır. Çağıran iş parçacığını bekletir.
    pub fn restart(&self, limit: Duration) -> Result<()> {
        self.stop()?;
        let end = Instant::now() + limit;
        while self.is_running() {
            if Instant::now() > end {
                return Err(Error::new("Hata: sunucu {s} saniyede kapanmadı.").with("s", limit.as_secs()));
            }
            thread::sleep(Duration::from_millis(200));
        }
        thread::sleep(Duration::from_secs(1)); // dosya kilitleri bırakılsın
        self.start()
    }

    // ---- komutlar
    pub fn stop(&self) -> Result<()> {
        {
            let mut st = self.st();
            if st.state == State::Stopped {
                return Ok(());
            }
            st.stop_requested = true;
        }
        let sent = self.send("stop");
        if sent.is_ok() {
            self.set_state(State::Stopping);
        } else {
            self.st().stop_requested = false;
        }
        sent
    }

    /// Kaydetmeden sonlandırır; yalnızca `stop`a yanıt vermeyen sunucu için. Dışarıdaki sürece uygulanmaz.
    pub fn kill(&self) -> Result<()> {
        let child = {
            let mut st = self.st();
            st.stop_requested = true;
            st.proc.as_ref().and_then(|p| p.child.clone())
        };
        let Some(child) = child else { return Err(Error::new("Sunucu kapalı iken komut gönderilemez!")) };
        let r = child.lock().unwrap().kill();
        r.map_err(|e| Error::new("Sunucu sonlandırılamadı: {e}").with("e", e))
    }

    /// Komut gönderir. Sunucu açılırken verilen komutlar sıraya alınır ve hazır olunca gönderilir.
    pub fn send(&self, command: &str) -> Result<()> {
        // tek satır: araya sokulan satır sonu ikinci bir komut çalıştıramasın
        let line = command.replace(['\r', '\n'], " ");
        let line = line.trim();
        let mut line = line.strip_prefix('/').unwrap_or(line).to_owned();
        let word = line.split_whitespace().next().unwrap_or("").to_lowercase();
        {
            let mut st = self.st();
            let Some(p) = &st.proc else { return Err(Error::new("Sunucu kapalı iken komut gönderilemez!")) };
            if word.is_empty() {
                return Ok(());
            }
            if p.bedrock && word == "save-all" {
                // Bedrock'ta save-all yok: yedek için yazma durdurulur, bir dakika sonra sürdürülür
                line = "save hold".into();
                let (me, run) = (self.clone(), st.run_id);
                thread::spawn(move || {
                    thread::sleep(Duration::from_secs(60));
                    if me.run_id() == run {
                        let _ = me.send("save resume");
                    }
                });
            }
            if st.state == State::Starting && word != "stop" && word != "end" {
                st.pending.push(line);
                return Ok(());
            }
        }
        self.write(&line)?;
        for h in snapshot(&self.0.hooks.sent) {
            h(&line);
        }
        Ok(())
    }

    fn write(&self, line: &str) -> Result<()> {
        let input = self.st().proc.as_ref().map(|p| p.input.clone());
        let fail = |e: io::Error| Error::new("Komut gönderilemedi: {e}").with("e", e);
        match input {
            None => Err(Error::new("Sunucu kapalı iken komut gönderilemez!")),
            Some(Input::ReadOnly) => Err(Error::new(
                "Bu sunucu Spypaper kapalıyken açık kaldı ve RCON kapalı; konsol yalnızca okunabilir. Komut \
                 gönderebilmek için sunucuyu bir kez Spypaper'dan yeniden başlat.",
            )),
            Some(Input::Pipe(p)) => {
                let mut p = p.lock().unwrap();
                p.write_all(format!("{line}\n").as_bytes()).and_then(|()| p.flush()).map_err(fail)
            }
            Some(Input::Rcon(r)) => match r.command(line) {
                Ok(reply) => {
                    reply.lines().filter(|l| !l.trim().is_empty()).for_each(|l| self.handle(l.to_owned()));
                    Ok(())
                }
                // sunucu kapanırken bağlantının kopması beklenen durum
                Err(_) if matches!(line, "stop" | "end" | "restart") => Ok(()),
                Err(e) => Err(fail(e)),
            },
        }
    }
}

fn snapshot<T: Clone>(list: &RwLock<Vec<T>>) -> Vec<T> {
    list.read().unwrap().clone()
}

/// Minecraft 1.18+ açılırken donanım bilgisini oshi kitaplığıyla okur; Android'de kitaplık çalışmaz ve log'a 100
/// satırdan çok zararsız hata yazar. Sunucunun kendi log ayarına yalnızca bu kaynağı susturan bir dosya eklenir.
/// Ayarı denenmemiş yazılımlara dokunulmaz.
fn quiet_hardware(path: &Path, sw: &detect::Software) -> Option<String> {
    const FILE: &str = ".spypaper-log4j.xml";
    const TEXT: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Configuration>
  <Loggers>
    <Logger name="net.minecraft.SystemReport" level="off"/>
    <Logger name="oshi" level="off"/>
  </Loggers>
</Configuration>
"#;
    let known = ["Paper", "Purpur", "Folia", "Vanilla", "Fabric"].contains(&sw.name.as_str());
    if !known || crate::software::version_key(&sw.version) < vec![1, 18] {
        return None;
    }
    std::fs::write(path.join(FILE), TEXT).ok()?;
    Some(format!("-Dlog4j.configurationFile=classpath:log4j2.xml,{FILE}"))
}

fn bedrock_command(path: &Path) -> Command {
    let mut cmd = Command::new(path.join(bedrock::exe_name()));
    if !cfg!(windows) {
        cmd.env("LD_LIBRARY_PATH", OsString::from(path));
    }
    cmd
}

fn bedrock_log(path: &Path) -> Option<File> {
    let logs = path.join("logs");
    fs::create_dir_all(&logs).ok()?;
    if let Err(e) = archive_latest(&logs) {
        eprintln!("[log] {e}");
    }
    File::create(logs.join("latest.log")).ok()
}

/// logs/latest.log -> logs/YYYY-MM-DD-n.log.gz (Java sunucularının yaptığı gibi).
fn archive_latest(logs: &Path) -> io::Result<()> {
    let src = logs.join("latest.log");
    let meta = match fs::metadata(&src) {
        Ok(m) if m.len() > 0 => m,
        _ => return Ok(()),
    };
    let day = chrono::DateTime::<chrono::Local>::from(meta.modified()?).format("%Y-%m-%d").to_string();
    let target = (1..).map(|n| logs.join(format!("{day}-{n}.log.gz"))).find(|p| !p.exists()).unwrap();
    let mut gz = flate2::write::GzEncoder::new(File::create(target)?, flate2::Compression::default());
    io::copy(&mut File::open(&src)?, &mut gz)?;
    gz.finish()?.sync_all()
}

/// Sunucu kendi süreç grubunda çalışır: Spypaper'a gelen Ctrl+C ya da Spypaper'ın kapanması onu kaydetmeden öldürmesin.
#[cfg(unix)]
fn detach(cmd: &mut Command) {
    std::os::unix::process::CommandExt::process_group(cmd, 0);
}

#[cfg(windows)]
fn detach(cmd: &mut Command) {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::os::windows::process::CommandExt::creation_flags(cmd, CREATE_NO_WINDOW);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hardware_errors_are_silenced_only_where_tried() {
        let d = tempfile::tempdir().unwrap();
        let arg = |name: &str, version: &str| {
            quiet_hardware(d.path(), &detect::Software { version: version.into(), name: name.into() })
        };
        for (n, v) in [("Forge", "26.3"), ("Velocity", "3.5"), ("Paper", "1.17.1"), ("Paper", ""), ("", "26.3")] {
            assert_eq!(arg(n, v), None, "{n} {v}");
        }
        assert!(!d.path().join(".spypaper-log4j.xml").exists());
        assert!(
            arg("Paper", "26.3").unwrap().ends_with("log4j2.xml,.spypaper-log4j.xml")
                && arg("Vanilla", "1.18").is_some()
        );
        assert!(d.path().join(".spypaper-log4j.xml").exists());
    }
}
