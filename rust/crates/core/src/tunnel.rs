//! Port açmadan bağlanma: playit.gg tüneli (core/tunnel.py, core/playit.py).
//!
//! playit programı GitHub'daki resmî sürümünden indirilir (bilgisayarda zaten kuruluysa o kullanılır). Hesap,
//! kullanıcının playit.gg'de onayladığı tek kullanımlık kodla bağlanır; anahtar playit'in kendi dosyasında durur.
//! Anahtar bir paroladır: kayda yazılmaz, arayüze verilmez.
use crate::net::{Check, Net};
use crate::util::{random_bytes, write_atomic};
use crate::{Error, Result};
use regex::Regex;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::env;
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

const API: &str = "https://api.playit.gg";
const RELEASE: &str = "https://api.github.com/repos/playit-cloud/playit-agent/releases/latest";
const AGENT: &str = "Spypaper";
const LOG: usize = 300;
/// Kullanıcının tarayıcıda onaylaması için.
const CLAIM_LIMIT: Duration = Duration::from_secs(600);
/// Programın playit'e ilk kez bağlanması için.
const READY_LIMIT: Duration = Duration::from_secs(45);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Game {
    Java,
    Bedrock,
}

impl Game {
    fn name(self) -> &'static str {
        match self {
            Game::Java => "Spypaper Java",
            Game::Bedrock => "Spypaper Bedrock",
        }
    }

    fn kind(self) -> (&'static str, &'static str) {
        match self {
            Game::Java => ("minecraft-java", "tcp"),
            Game::Bedrock => ("minecraft-bedrock", "udp"),
        }
    }
}

/// Bu sistem için yayımlanan program; yoksa `None`.
fn asset() -> Option<&'static str> {
    Some(match (env::consts::OS, env::consts::ARCH) {
        ("windows", "x86_64") => "playit-windows-x86_64.exe",
        ("linux", "x86_64") => "playit-linux-amd64",
        ("linux" | "android", "aarch64") => "playit-linux-aarch64",
        _ => return None,
    })
}

/// Bilgisayarda kurulu playit (Windows hizmeti ya da PATH).
fn service() -> Option<PathBuf> {
    if cfg!(target_os = "android") {
        return None; // Termux'ta arka plan hizmeti yok; oradaki paketin sürümü de eski
    }
    let name = if cfg!(windows) { "playit.exe" } else { "playit" };
    let on_path =
        env::split_paths(&env::var_os("PATH").unwrap_or_default()).map(|d| d.join(name)).find(|p| p.is_file());
    on_path.or_else(|| {
        let bases = ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"];
        let found = bases.iter().filter_map(env::var_os).flat_map(|b| {
            [r"playit_gg\bin\playit.exe", r"playit_gg\playit.exe", r"playit\playit.exe"]
                .map(|r| PathBuf::from(&b).join(r))
        });
        found.into_iter().find(|p| cfg!(windows) && p.is_file())
    })
}

/// Spypaper'ın indirdiği programın okuduğu anahtar dosyası.
fn own_secret() -> PathBuf {
    let home = || env::home_dir().unwrap_or_default();
    let base = match env::var_os("LOCALAPPDATA") {
        Some(d) if cfg!(windows) => PathBuf::from(d),
        _ if cfg!(target_os = "macos") => home().join("Library/Application Support"),
        _ => env::var_os("XDG_CONFIG_HOME").map_or_else(|| home().join(".config"), PathBuf::from),
    };
    base.join("playit_gg").join("playit.toml")
}

fn parse_secret(text: &str) -> Option<String> {
    static KEY: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"(?m)^\s*secret_key\s*=\s*"([0-9a-fA-F]{32,128})""#).unwrap());
    KEY.captures(text).map(|c| c[1].to_owned())
}

fn secret() -> Option<String> {
    secret_file().map(|(_, key)| key)
}

fn secret_file() -> Option<(PathBuf, String)> {
    let mut all = Vec::new();
    if let Some(s) = service() {
        let out = quiet(&mut Command::new(s)).arg("secret-path").stdin(Stdio::null()).output();
        let text = out.ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
        all.extend(text.and_then(|t| t.trim().lines().next_back().map(|l| PathBuf::from(l.trim()))));
    }
    all.extend(env::var_os("PROGRAMDATA").map(|d| PathBuf::from(d).join("playit_gg").join("playit.toml")));
    all.push(own_secret());
    all.push("/etc/playit/playit.toml".into());
    all.into_iter().find_map(|p| {
        let key = parse_secret(&fs::read_to_string(&p).ok()?)?;
        Some((p, key))
    })
}

#[cfg(windows)]
fn quiet(c: &mut Command) -> &mut Command {
    std::os::windows::process::CommandExt::creation_flags(c, 0x0800_0000) // pencere açılmasın
}

#[cfg(not(windows))]
fn quiet(c: &mut Command) -> &mut Command {
    c
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct State {
    pub supported: bool,
    pub installed: bool,
    pub linked: bool,
    pub running: bool,
    /// Kurulu playit hizmeti tünelleri kendisi taşıyor; başlatılıp durdurulmaz.
    pub service: bool,
}

#[derive(Default)]
struct Inner {
    child: Mutex<Option<Child>>,
    log: Mutex<VecDeque<String>>,
    /// Android'deki ara bağlantının portu
    relay: OnceLock<u16>,
}

/// Bütün sunucular için ortak tek ajan.
#[derive(Clone)]
pub struct Tunnel {
    dir: PathBuf,
    inner: Arc<Inner>,
}

impl Tunnel {
    /// `base`: Spypaper'ın klasörü; program `tools/playit/` altına iner.
    pub fn new(base: &Path) -> Self {
        Self { dir: base.join("tools").join("playit"), inner: Arc::default() }
    }

    fn program(&self) -> PathBuf {
        self.dir.join(asset().unwrap_or("playit"))
    }

    pub fn state(&self) -> State {
        let service = service().is_some();
        let installed = service || self.program().is_file();
        State {
            supported: service || asset().is_some(),
            installed,
            linked: installed && secret().is_some(),
            running: self.running(),
            service,
        }
    }

    fn running(&self) -> bool {
        let mut child = self.inner.child.lock().unwrap();
        match child.as_mut().map(Child::try_wait) {
            Some(Ok(None)) => true,
            Some(Ok(Some(status))) => {
                *child = None;
                drop(child);
                self.note(format!("playit: {status}")); // kendi kendine kapandı
                false
            }
            _ => false,
        }
    }

    pub fn log(&self) -> Vec<String> {
        self.inner.log.lock().unwrap().iter().cloned().collect()
    }

    pub fn note(&self, line: impl Into<String>) {
        let mut l = self.inner.log.lock().unwrap();
        if l.len() >= LOG {
            l.pop_front();
        }
        l.push_back(line.into());
    }

    // ---- program
    /// İndirir ve sürüm adını döndürür.
    pub fn install(&self, net: &Net, progress: &mut dyn FnMut(u64, u64) -> bool) -> Result<String> {
        let missing = || Error::new("playit bu sistem için bir program yayımlamıyor.");
        let want = asset().ok_or_else(missing)?;
        let rel = net.json(RELEASE)?;
        let all = rel["assets"].as_array().map_or(&[][..], Vec::as_slice);
        let a = all.iter().find(|a| a["name"] == want).ok_or_else(missing)?;
        let url = a["browser_download_url"].as_str().filter(|u| u.starts_with("https://github.com/playit-cloud/"));
        let sum = a["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).unwrap_or("");
        fs::create_dir_all(&self.dir).map_err(|e| Error::new("İndirme başarısız: {e}").with("e", e))?;
        net.download(url.ok_or_else(missing)?, &self.program(), &Check::sha256(sum), progress)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(self.program(), fs::Permissions::from_mode(0o755));
        }
        let tag = rel["tag_name"].as_str().unwrap_or("").to_owned();
        self.note(format!("playit {tag}"));
        Ok(tag)
    }

    // ---- hesap
    /// Hesap bağlamayı başlatır. `show(adres)`: kullanıcının açıp onaylayacağı sayfa. Onaylanana kadar bekler.
    pub fn claim(&self, net: &Net, show: impl Fn(&str), wait: impl Fn() -> bool) -> Result<()> {
        match service() {
            Some(s) => self.claim_service(&s, show, wait),
            None => self.claim_own(net, show, wait),
        }
    }

    fn claim_own(&self, net: &Net, show: impl Fn(&str), wait: impl Fn() -> bool) -> Result<()> {
        let code: String = random_bytes::<5>().iter().map(|b| format!("{b:02x}")).collect();
        let url = format!("https://playit.gg/claim/{code}");
        self.note(format!("claim: {url}"));
        show(&url);
        let end = Instant::now() + CLAIM_LIMIT;
        while wait() && Instant::now() < end {
            let body = json!({"code": code, "agent_type": "self-managed", "version": "Spypaper"});
            let st = self.call(net, "/claim/setup", &body, None)?;
            match st.as_str() {
                Some("UserAccepted") => {
                    let key = self.call(net, "/claim/exchange", &json!({"code": code}), None)?;
                    let key = key["secret_key"].as_str().unwrap_or("").to_owned();
                    let text = format!("secret_key = \"{key}\"\n");
                    parse_secret(&text).ok_or_else(|| Error::new("Hesap bağlanamadı."))?;
                    return save_secret(&text);
                }
                Some("UserRejected") => return Err(Error::new("Bağlantı isteği playit sayfasında reddedildi.")),
                _ => thread::sleep(Duration::from_secs(2)),
            }
        }
        Err(Error::new("Onay beklerken süre doldu."))
    }

    /// Kurulu hizmet anahtarını kendisi alır: `playit setup` onay adresini yazar.
    fn claim_service(&self, program: &Path, show: impl Fn(&str), wait: impl Fn() -> bool) -> Result<()> {
        static URL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)https://playit\.gg/claim/[0-9a-f]+").unwrap());
        let fail = |e: std::io::Error| Error::new("playit başlatılamadı: {e}").with("e", e);
        let mut cmd = Command::new(program);
        quiet(&mut cmd).arg("setup").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
        let mut child = cmd.spawn().map_err(fail)?;
        let (tx, rx) = std::sync::mpsc::channel();
        let out = child.stdout.take().expect("stdout boru olarak açıldı");
        thread::spawn(move || {
            BufReader::new(out)
                .lines()
                .map_while(std::io::Result::ok)
                .take_while(|l| tx.send(l.clone()).is_ok())
                .count()
        });
        let (end, mut last, mut shown, mut ok) = (Instant::now() + CLAIM_LIMIT, String::new(), false, false);
        loop {
            match rx.recv_timeout(Duration::from_millis(500)) {
                Ok(l) => {
                    if let Some(m) = URL.find(&l).filter(|_| !shown) {
                        shown = true;
                        show(m.as_str());
                    }
                    let low = l.to_lowercase();
                    ok |= low.contains("setup is complete") || low.contains("already has a configured secret");
                    if !l.trim().is_empty() {
                        last = l;
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                Err(_) if !wait() || Instant::now() > end => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(Error::new("Onay beklerken süre doldu."));
                }
                Err(_) => {}
            }
        }
        if ok || child.wait().is_ok_and(|s| s.success()) {
            return Ok(());
        }
        Err(Error::new("playit: {e}").with("e", last.chars().take(200).collect::<String>()))
    }

    /// Tüneli durdurur ve bu bilgisayardaki anahtarı siler. Kurulu hizmetin anahtarına dokunulmaz.
    pub fn unlink(&self) {
        self.stop();
        let _ = fs::remove_file(own_secret());
    }

    // ---- tüneller
    fn call(&self, net: &Net, path: &str, body: &Value, key: Option<&str>) -> Result<Value> {
        let auth = key.map(|k| format!("Agent-Key {k}"));
        let (code, raw) = net
            .post_with(&format!("{API}{path}"), AGENT, auth.as_deref(), body)
            .map_err(|e| Error::new("Playit'e bağlanılamadı: {e}").with("e", e))?;
        let text = String::from_utf8_lossy(&raw);
        // yanıtta anahtar olabilir
        let clip: String = if path == "/claim/exchange" { "…".into() } else { text.chars().take(300).collect() };
        self.note(format!("{path}: {code} {clip}"));
        let v: Value = serde_json::from_slice(&raw).unwrap_or_default();
        if v["status"] == "success" {
            return Ok(v["data"].clone());
        }
        Err(match code {
            429 => Error::new("playit çok fazla istek aldı, biraz sonra tekrar dene."),
            401 | 403 => Error::new("Playit anahtarı geçersiz. Hesabı yeniden bağla."),
            _ => Error::new("Playit hatası: {e}").with("e", if v.is_null() { clip } else { clip_json(&v["data"]) }),
        })
    }

    /// Programı başlatır, sonra her oyun için bir tünel bulur ya da oluşturur; oyunculara verilecek adresler
    /// (henüz atanmadıysa boş).
    pub fn prepare(&self, net: &Net, games: &[(Game, u16)]) -> Result<Vec<(Game, String)>> {
        let key = secret().ok_or_else(|| Error::new("playit hesabı bağlı değil."))?;
        self.start()?;
        self.prepare_with(net, &key, games)
    }

    #[doc(hidden)]
    pub fn prepare_with(&self, net: &Net, key: &str, games: &[(Game, u16)]) -> Result<Vec<(Game, String)>> {
        let run = self.call(net, "/v1/agents/rundata", &json!({}), Some(key))?;
        let agent = run["agent_id"].as_str().unwrap_or("").to_owned();
        let list = || Ok::<_, Error>(rows(&self.call(net, "/v1/tunnels/list", &json!({}), Some(key))?["tunnels"]));
        let all = list()?;
        for (g, port) in games {
            let Some(t) = pick(&all, *g, &agent) else {
                let up = || self.running() || service().is_some();
                when_ready(|| self.create(net, key, &agent, *g, *port), up, READY_LIMIT, Duration::from_secs(3))?;
                continue;
            };
            let o = origin(t);
            let conf = if o["config_data"].is_object() { &o["config_data"] } else { &o["config"] };
            let now = rows(&conf["fields"]).iter().find(|f| f["name"] == "local_port").map(|f| f["value"].clone());
            if now.is_some_and(|v| v.as_str() != Some(port.to_string().as_str())) || o["agent_id"] != agent.as_str() {
                let body = json!({"tunnel_id": t["id"], "new_agent_id": agent, "new_config": local(*port)});
                // olmazsa adres yine verilir; yerel port playit sitesinden düzeltilebilir
                if let Err(e) = self.call(net, "/v1/tunnels/config", &body, Some(key)) {
                    self.note(format!("! {e}"));
                }
            }
        }
        let (all, shown) = (list()?, rows(&run["tunnels"]));
        let address = |t: &Value| {
            let old = || shown.iter().find(|s| s["id"] == t["id"]).and_then(|s| s["display_address"].as_str());
            address(t).or_else(|| old().map(str::to_owned)).unwrap_or_default()
        };
        Ok(games.iter().filter_map(|(g, _)| Some((*g, address(pick(&all, *g, &agent)?)))).collect())
    }

    /// Önce güncel gövde; playit onu anlamazsa eskisi.
    fn create(&self, net: &Net, key: &str, agent: &str, g: Game, port: u16) -> Result<()> {
        let (kind, proto) = g.kind();
        let new = json!({
            "name": g.name(), "ports": {"type": "tunnel-type", "details": kind}, "enabled": true, "alloc": null,
            "firewall_id": null, "origin": {"type": "agent", "data": {"agent_id": agent, "config": local(port)}},
        });
        match self.call(net, "/v1/tunnels/create", &new, Some(key)) {
            Err(e) if e.to_string().contains("parse") => {}
            r => return r.map(drop),
        }
        let old = json!({
            "name": g.name(), "tunnel_type": kind, "port_type": proto, "port_count": 1, "enabled": true, "alloc": null,
            "firewall_id": null, "proxy_protocol": null,
            "origin": {"type": "agent", "data": {"agent_id": agent, "local_ip": "127.0.0.1", "local_port": port}},
        });
        self.call(net, "/tunnels/create", &old, Some(key)).map(drop)
    }

    // ---- ajan
    /// Programı arka planda çalıştırır. Kurulu hizmet varsa bir şey yapmaz: tünelleri o taşır.
    pub fn start(&self) -> Result<()> {
        if self.running() || service().is_some() {
            return Ok(());
        }
        if !self.program().is_file() {
            return Err(Error::new("playit programı kurulu değil."));
        }
        let (file, _) = secret_file().ok_or_else(|| Error::new("playit hesabı bağlı değil."))?;
        let fail = |e: std::io::Error| Error::new("playit başlatılamadı: {e}").with("e", e);
        let mut cmd = Command::new(self.program());
        cmd.current_dir(&self.dir).stdout(Stdio::piped()).stderr(Stdio::piped());
        if cfg!(windows) {
            cmd.arg("-s").stdin(Stdio::null());
        } else {
            // Linux'taki dosya playit'in arka plan programıdır (playitd), `-s` bilmez. `stdio`: root isteyen
            // /run/playit'e dokunmaz, Spypaper kapanınca (girdi kapanınca) kendisi de durur.
            cmd.arg("--secret-path").arg(file).args(["--ipc", "stdio"]).stdin(Stdio::piped());
        }
        if cfg!(target_os = "android") {
            let port = self.relay().map_err(fail)?;
            cmd.env("HTTPS_PROXY", format!("http://127.0.0.1:{port}"));
        }
        let mut child = quiet(&mut cmd).spawn().map_err(fail)?;
        let pipes: [Option<Box<dyn std::io::Read + Send>>; 2] =
            [child.stdout.take().map(|p| Box::new(p) as _), child.stderr.take().map(|p| Box::new(p) as _)];
        for pipe in pipes.into_iter().flatten() {
            let me = self.clone();
            thread::spawn(move || {
                let lines = BufReader::new(pipe).lines().map_while(std::io::Result::ok);
                // `stdio`da standart çıktı programlar arası iletilerdir; kayıt hata çıktısındadır
                lines.filter(|l| !l.starts_with("{\"message_kind\"")).for_each(|l| me.note(l));
            });
        }
        *self.inner.child.lock().unwrap() = Some(child);
        Ok(())
    }

    fn relay(&self) -> io::Result<u16> {
        if let Some(p) = self.inner.relay.get() {
            return Ok(*p);
        }
        let port = relay(API.trim_start_matches("https://").to_owned() + ":443")?;
        Ok(*self.inner.relay.get_or_init(|| port))
    }

    pub fn stop(&self) {
        if let Some(mut c) = self.inner.child.lock().unwrap().take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

/// playit, sürümünü ancak program ilk kez bağlanınca öğrenir; o zamana kadar tünel isteğini `AgentVersionTooOld`
/// ("sürüm çok eski") ile geri çevirir. Program bağlanana kadar yinelenir.
fn when_ready(create: impl Fn() -> Result<()>, up: impl Fn() -> bool, limit: Duration, step: Duration) -> Result<()> {
    let end = Instant::now() + limit;
    loop {
        match create() {
            Err(e) if e.to_string().contains("AgentVersionTooOld") => {}
            r => return r,
        }
        if !up() {
            return Err(Error::new("playit programı açılmadı ya da hemen kapandı. Nedeni Tünel kaydında yazıyor."));
        }
        if Instant::now() > end {
            return Err(Error::new(
                "playit programı kendi sunucusuna bağlanamadı. Ağın UDP trafiğini engelliyor olabilir; biraz sonra yeniden dene.",
            ));
        }
        thread::sleep(step);
    }
}

/// Android'de /etc/resolv.conf yoktur: playit'in Linux programı playit.gg'nin adresini çözemez. Programın tek
/// alan adı bağlantısı (`to`) buradan geçer, adı Spypaper çözer. Başka yere bağlanmaz, içeriği (TLS) göremez.
fn relay(to: String) -> io::Result<u16> {
    let l = TcpListener::bind(("127.0.0.1", 0))?;
    let port = l.local_addr()?.port();
    thread::spawn(move || {
        for c in l.incoming().flatten() {
            let to = to.clone();
            thread::spawn(move || relay_one(c, &to));
        }
    });
    Ok(port)
}

fn relay_one(mut from: TcpStream, to: &str) -> io::Result<()> {
    from.set_read_timeout(Some(Duration::from_secs(10)))?;
    let (mut head, mut b) = (Vec::new(), [0]);
    while !head.ends_with(b"\r\n\r\n") {
        from.read_exact(&mut b)?;
        head.push(b[0]);
        if head.len() > 4096 {
            return Ok(());
        }
    }
    if !head.starts_with(format!("CONNECT {to} ").as_bytes()) {
        return from.write_all(b"HTTP/1.1 403 Forbidden\r\n\r\n");
    }
    let mut all = to.to_socket_addrs().into_iter().flatten();
    let Some(mut out) = all.find_map(|a| TcpStream::connect_timeout(&a, Duration::from_secs(8)).ok()) else {
        return from.write_all(b"HTTP/1.1 502 Bad Gateway\r\n\r\n");
    };
    from.set_read_timeout(None)?;
    from.write_all(b"HTTP/1.1 200 OK\r\n\r\n")?;
    let (mut from2, mut out2) = (from.try_clone()?, out.try_clone()?);
    let back = thread::spawn(move || {
        let _ = io::copy(&mut out2, &mut from2);
        let _ = from2.shutdown(std::net::Shutdown::Write);
    });
    let _ = io::copy(&mut from, &mut out);
    let _ = out.shutdown(std::net::Shutdown::Write);
    let _ = back.join();
    Ok(())
}

fn save_secret(text: &str) -> Result<()> {
    let p = own_secret();
    let fail = |e: std::io::Error| Error::new("Kaydedilemedi: {e}").with("e", e);
    fs::create_dir_all(p.parent().unwrap()).and_then(|()| write_atomic(&p, text.as_bytes())).map_err(fail)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&p, fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

fn clip_json(v: &Value) -> String {
    v.to_string().chars().take(200).collect()
}

fn rows(v: &Value) -> Vec<Value> {
    v.as_array().cloned().unwrap_or_default()
}

fn local(port: u16) -> Value {
    json!({"fields": [{"name": "local_ip", "value": "127.0.0.1"}, {"name": "local_port", "value": port.to_string()}]})
}

fn origin(t: &Value) -> &Value {
    let o = &t["origin"];
    if o["details"].is_object() {
        &o["details"]
    } else {
        &o["data"]
    }
}

/// Bu ajanın o oyun için tüneli; önce Spypaper'ın oluşturduğu.
fn pick<'a>(all: &'a [Value], g: Game, agent: &str) -> Option<&'a Value> {
    let mine = |t: &Value| origin(t)["agent_id"].as_str().is_none_or(|a| a == agent);
    let named = |t: &Value| t["name"] == g.name();
    let mut same: Vec<&Value> =
        all.iter().filter(|t| (t["tunnel_type"] == g.kind().0 && mine(t)) || named(t)).collect();
    same.sort_by_key(|t| (!named(t), origin(t)["agent_id"] != agent));
    same.first().copied()
}

/// Oyunculara verilecek adres: önce otomatik ad (xyz.joinmc.link), sonra alan adı, sonra IP:port.
fn address(t: &Value) -> Option<String> {
    const ORDER: [&str; 6] = ["auto", "domain", "addr4", "ip4", "addr6", "ip6"];
    let rank = |k: &Value| ORDER.iter().position(|o| k == o).unwrap_or(ORDER.len());
    let all = rows(&t["connect_addresses"]).into_iter().filter_map(|a| {
        let v = if a["value"].is_object() { &a["value"] } else { &a["details"] };
        let host = v["address"].as_str().filter(|h| !h.is_empty())?;
        let port = v["default_port"].as_u64().filter(|_| a["type"] == "ip4" || a["type"] == "ip6");
        Some((rank(&a["type"]), port.map_or(host.to_owned(), |p| format!("{host}:{p}"))))
    });
    all.min_by_key(|(r, _)| *r).map(|(_, a)| a)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tunnel_waits_until_playit_knows_the_program() {
        let old = || Error::new("Playit hatası: {e}").with("e", "\"AgentVersionTooOld\"");
        let n = std::cell::Cell::new(0);
        let third = || {
            n.set(n.get() + 1);
            if n.get() < 3 {
                Err(old())
            } else {
                Ok(())
            }
        };
        let (long, none) = (Duration::from_secs(60), Duration::ZERO);
        when_ready(third, || true, long, none).unwrap();
        assert_eq!(n.get(), 3);
        let e = when_ready(|| Err(old()), || false, long, none).unwrap_err().to_string();
        assert!(e.contains("hemen kapandı"), "{e}");
        let e = when_ready(|| Err(old()), || true, none, Duration::from_millis(5)).unwrap_err().to_string();
        assert!(e.contains("UDP"), "{e}");
        let e = when_ready(|| Err(Error::new("Hesap bağlanamadı.")), || true, long, none).unwrap_err().to_string();
        assert_eq!(e, "Hesap bağlanamadı.");
    }

    #[test]
    fn relay_only_reaches_its_target() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let to = l.local_addr().unwrap().to_string();
        thread::spawn(move || {
            let (mut c, _) = l.accept().unwrap();
            let mut b = [0; 4];
            c.read_exact(&mut b).unwrap();
            c.write_all(&[b"re:", &b[..]].concat()).unwrap();
        });
        let port = relay(to.clone()).unwrap();
        let ask = |host: &str, body: &[u8]| {
            let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
            c.write_all(format!("CONNECT {host} HTTP/1.1\r\nHost: {host}\r\n\r\n").as_bytes()).unwrap();
            c.write_all(body).unwrap();
            let mut s = String::new();
            let _ = c.read_to_string(&mut s);
            s
        };
        assert!(ask("example.com:443", b"").starts_with("HTTP/1.1 403"));
        assert_eq!(ask(&to, b"ping"), "HTTP/1.1 200 OK\r\n\r\nre:ping");
    }
}
