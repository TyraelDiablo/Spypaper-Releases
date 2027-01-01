//! Panelin tarayıcı sürümü: gömülü arayüzü ve `/api/<yöntem>` isteklerini sunar.
//!
//! Varsayılan olarak yalnızca bu cihazdan erişilir. Her tarayıcı bir kez, programın ekrana yazdığı tek kullanımlık kodla
//! giriş yapar; oturum çerezinin yalnızca özeti ayarlarda saklanır. İstekler ayrı bir başlık ister ve alan adıyla
//! gelen istekler reddedilir: kullanıcının açtığı başka bir site panele istek gönderemesin (CSRF, DNS rebinding).
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use spypaper_core::auth::Limiter;
use spypaper_panel::{assets, decode, Panel, Session};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::IpAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tiny_http::{Header, Method, Request, Response, Server};

const COOKIE: &str = "spypaper";
const DAYS: u64 = 30;
/// Girişten sonra: Yapılandırma editörü 2 MB'lık dosyaları da gönderebilir.
const BODY: u64 = 8 * 1024 * 1024;
const LOGIN_BODY: u64 = 1024;
const BUSY: usize = 64;
const POLICY: &str =
    "default-src 'self'; img-src 'self' data: https://cdn.modrinth.com; frame-src http: https:; frame-ancestors 'none'; base-uri 'none'; form-action 'self'";

pub struct Web {
    panel: Panel,
    code: Mutex<String>,
    limiter: Mutex<Limiter>,
    /// Çerezin özeti -> bu çalışmadaki oturum (panel kilidi, açılmış PIN'ler).
    sessions: Mutex<HashMap<String, Arc<Mutex<Session>>>>,
    url: String,
}

fn random<const N: usize>() -> [u8; N] {
    let mut b = [0; N];
    getrandom::fill(&mut b).expect("işletim sistemi rastgele sayı üretemedi");
    b
}

/// "K7QM-2XVT": karışan harfler (0/O, 1/I) yok.
fn new_code() -> String {
    const ABC: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let c: String = random::<8>().iter().map(|b| char::from(ABC[usize::from(b % 32)])).collect();
    format!("{}-{}", &c[..4], &c[4..])
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn digest(token: &str) -> String {
    hex(&Sha256::digest(token.as_bytes()))
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn header<'a>(r: &'a Request, name: &'static str) -> Option<&'a str> {
    r.headers().iter().find(|h| h.field.equiv(name)).map(|h| h.value.as_str())
}

/// "127.0.0.1:8765" -> true; alan adları (localhost dışında) false.
fn plain_host(host: &str) -> bool {
    let name = match host.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or(""),
        None => host.rsplit_once(':').map_or(host, |(h, _)| h),
    };
    name.eq_ignore_ascii_case("localhost") || name.parse::<IpAddr>().is_ok()
}

type Answer = Response<std::io::Cursor<Vec<u8>>>;

fn answer(status: u16, mime: &str, body: impl Into<Vec<u8>>) -> Answer {
    let mut r = Response::from_data(body).with_status_code(status);
    for (k, v) in [
        ("Content-Type", mime),
        ("Cache-Control", "no-cache"),
        ("Content-Security-Policy", POLICY),
        ("X-Content-Type-Options", "nosniff"),
        ("Referrer-Policy", "no-referrer"),
    ] {
        r.add_header(Header::from_bytes(k, v).expect("sabit başlık"));
    }
    r
}

fn json_answer(status: u16, v: &Value) -> Answer {
    answer(status, "application/json", v.to_string())
}

impl Web {
    pub fn new(panel: Panel, url: String) -> Arc<Self> {
        let code = Mutex::new(new_code());
        Arc::new(Self { panel, code, limiter: Mutex::default(), sessions: Mutex::default(), url })
    }

    /// Giriş adresi ve kodu (ekrana yazılır).
    pub fn invite(&self) -> String {
        let code = self.code.lock().unwrap();
        format!("{}/#k={code}\n  Giriş kodu: {code}", self.url)
    }

    pub fn run(self: &Arc<Self>, server: &Server) {
        let busy = Arc::new(AtomicUsize::new(0));
        for req in server.incoming_requests() {
            if busy.load(Ordering::SeqCst) >= BUSY {
                let _ = req.respond(answer(503, "text/plain", "busy"));
                continue;
            }
            let (me, busy) = (self.clone(), busy.clone());
            busy.fetch_add(1, Ordering::SeqCst);
            std::thread::spawn(move || {
                me.serve(req);
                busy.fetch_sub(1, Ordering::SeqCst);
            });
        }
    }

    fn serve(&self, mut req: Request) {
        if !header(&req, "Host").is_some_and(plain_host) {
            let _ = req.respond(answer(403, "text/plain", "host"));
            return;
        }
        let path = req.url().split('?').next().unwrap_or("").trim_start_matches('/').to_owned();
        let res = match (req.method(), path.as_str()) {
            (Method::Get, "events") => return self.events(req),
            (Method::Get, p) => match assets::file(p) {
                Some((data, mime)) => answer(200, mime, data),
                None => answer(404, "text/plain", "404"),
            },
            (Method::Post, p) => {
                let p = p.to_owned();
                self.post(&mut req, &p)
            }
            _ => answer(405, "text/plain", "405"),
        };
        let _ = req.respond(res);
    }

    fn post(&self, req: &mut Request, path: &str) -> Answer {
        // başka sitelerin formları bu başlığı ekleyemez; Origin varsa bu panel olmalı
        let host = header(req, "Host").unwrap_or("");
        let own = header(req, "Origin").is_none_or(|o| o.split("://").nth(1) == Some(host));
        if header(req, "X-Spypaper").is_none() || !own {
            return answer(403, "text/plain", "origin");
        }
        if let Some((server, name)) = path.strip_prefix("upload/").and_then(|p| p.split_once('/')) {
            let Some(session) = self.session(req) else { return json_answer(401, &json!({})) };
            return json_answer(200, &self.panel.upload(&session, server, &decode(name), req.as_reader()));
        }
        let login = path == "login";
        let session = self.session(req);
        if !login && session.is_none() {
            return json_answer(401, &json!({}));
        }
        let limit = if login { LOGIN_BODY } else { BODY };
        let mut body = String::new();
        let big = req.body_length().is_some_and(|n| n as u64 > limit);
        if big || req.as_reader().take(limit).read_to_string(&mut body).is_err() {
            return answer(413, "text/plain", "413");
        }
        let params: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
        if login {
            return self.login(params["code"].as_str().unwrap_or(""));
        }
        let Some(method) = path.strip_prefix("api/") else { return answer(404, "text/plain", "404") };
        let Some(session) = session else { return json_answer(401, &json!({})) };
        json_answer(200, &self.panel.call(&session, method, &params))
    }

    fn login(&self, code: &str) -> Answer {
        let t = Instant::now();
        if !self.limiter.lock().unwrap().wait(t).is_zero() {
            return json_answer(401, &json!({}));
        }
        let clean = |c: &str| c.to_uppercase().replace(['-', ' '], "");
        {
            let mut mine = self.code.lock().unwrap();
            if digest(&clean(code)) != digest(&clean(&mine)) {
                self.limiter.lock().unwrap().failed(t);
                return json_answer(401, &json!({}));
            }
            *mine = new_code();
        }
        self.limiter.lock().unwrap().ok();
        let token = hex(&random::<32>());
        let mut all = self.known();
        all.push((digest(&token), now() + DAYS * 86400));
        let list: Vec<Value> = all.iter().map(|(h, until)| json!([h, until])).collect();
        if let Err(e) = self.panel.settings().set("web_sessions", list) {
            eprintln!("{e}");
        }
        println!("Yeni bir tarayıcı giriş yaptı. Başka bir tarayıcı için:\n  {}", self.invite());
        let cookie = format!("{COOKIE}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age={}", DAYS * 86400);
        json_answer(200, &json!({"ok": true})).with_header(Header::from_bytes("Set-Cookie", cookie).expect("çerez"))
    }

    /// Süresi dolmamış oturumlar: (çerezin özeti, bitiş).
    fn known(&self) -> Vec<(String, u64)> {
        let v = self.panel.settings().get("web_sessions");
        let all = v.as_array().into_iter().flatten();
        all.filter_map(|s| Some((s[0].as_str()?.to_owned(), s[1].as_u64()?))).filter(|(_, t)| *t > now()).collect()
    }

    fn session(&self, req: &Request) -> Option<Arc<Mutex<Session>>> {
        let cookies = header(req, "Cookie")?;
        let token = cookies.split(';').find_map(|c| c.trim().strip_prefix(COOKIE)?.strip_prefix('='))?;
        let id = digest(token);
        self.known().iter().any(|(h, _)| *h == id).then(|| self.sessions.lock().unwrap().entry(id).or_default().clone())
    }

    /// Olay akışı (Server-Sent Events). Bağlantı, tarayıcı kapanınca yazma hatasıyla biter.
    fn events(&self, req: Request) {
        let session = self.session(&req).filter(|s| self.panel.is_open(s));
        let Some(session) = session else {
            let _ = req.respond(answer(401, "text/plain", "401"));
            return;
        };
        let rx = self.panel.subscribe();
        let mut w = req.into_writer();
        let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n: ok\n\n";
        if w.write_all(head.as_bytes()).and_then(|()| w.flush()).is_err() {
            return;
        }
        loop {
            let text = match rx.recv_timeout(Duration::from_secs(15)) {
                Ok(e) if self.panel.may_see(&session, &e) => format!("data: {}\n\n", e.json),
                Ok(_) => continue,
                Err(RecvTimeoutError::Timeout) => ":\n\n".into(),
                Err(RecvTimeoutError::Disconnected) => return,
            };
            if w.write_all(text.as_bytes()).and_then(|()| w.flush()).is_err() {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use spypaper_core::Settings;

    #[test]
    fn only_plain_hosts() {
        for ok in ["127.0.0.1:8765", "localhost", "LOCALHOST:1", "[::1]:8765", "192.168.1.5:80"] {
            assert!(plain_host(ok), "{ok}");
        }
        for bad in ["", "evil.example:8765", "127.0.0.1.evil.example", "localhost.evil:1", "[evil]:1"] {
            assert!(!plain_host(bad), "{bad}");
        }
    }

    struct Client(String);

    impl Client {
        /// (durum, başlıklar + gövde)
        fn send(&self, method: &str, path: &str, extra: &str, body: &str) -> (u16, String) {
            let mut s = std::net::TcpStream::connect(&self.0).unwrap();
            let host = if extra.contains("Host:") { String::new() } else { format!("Host: {}\r\n", self.0) };
            let req = format!(
                "{method} {path} HTTP/1.1\r\n{host}{extra}Connection: close\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
            s.write_all(req.as_bytes()).unwrap();
            let mut out = String::new();
            s.read_to_string(&mut out).unwrap();
            (out[9..12].parse().unwrap(), out)
        }
    }

    #[test]
    fn strangers_are_kept_out() {
        let d = tempfile::tempdir().unwrap();
        let panel = Panel::new(Settings::open(d.path().join("config.json")).unwrap());
        let server = Server::http("127.0.0.1:0").unwrap();
        let c = Client(server.server_addr().to_ip().unwrap().to_string());
        let web = Web::new(panel, format!("http://{}", c.0));
        let w2 = web.clone();
        std::thread::spawn(move || w2.run(&server));
        let x = "X-Spypaper: 1\r\n";

        assert_eq!(c.send("GET", "/", "", "").0, 200);
        assert!(c.send("GET", "/pages/console.js", "", "").1.contains("text/javascript"));
        for p in ["/../Cargo.toml", "/%2e%2e/Cargo.toml", "/yok.js"] {
            assert_eq!(c.send("GET", p, "", "").0, 404, "{p}");
        }
        assert_eq!(c.send("GET", "/", "Host: evil.example\r\n", "").0, 403);
        assert_eq!(c.send("POST", "/api/boot", x, "{}").0, 401);
        assert_eq!(c.send("POST", "/api/boot", "Cookie: spypaper=00\r\nX-Spypaper: 1\r\n", "{}").0, 401);
        assert_eq!(c.send("GET", "/events", "", "").0, 401);
        assert_eq!(c.send("POST", "/login", x, r#"{"code": "YANL-IS22"}"#).0, 401);

        let code = web.code.lock().unwrap().clone();
        let body = json!({"code": code.to_lowercase().replace('-', " ")}).to_string();
        assert_eq!(c.send("POST", "/login", "", &body).0, 403); // başlık yok
        assert_eq!(c.send("POST", "/login", &format!("{x}Origin: http://evil.example\r\n"), &body).0, 403);
        let (status, text) = c.send("POST", "/login", x, &body);
        assert_eq!(status, 200);
        assert!(text.contains("HttpOnly") && text.contains("SameSite=Strict"));
        assert_eq!(c.send("POST", "/login", x, &body).0, 401); // kod tek kullanımlık
        let token = text.split("spypaper=").nth(1).unwrap().split(';').next().unwrap();
        let mine = format!("Cookie: a=b; spypaper={token}\r\n");
        assert_eq!(c.send("POST", "/api/boot", &mine, "{}").0, 403);
        let (status, text) = c.send("POST", "/api/boot", &format!("{mine}{x}"), "{}");
        assert!(status == 200 && text.contains("\"version\""), "{text}");
        // ayar dosyasında çerezin kendisi değil özeti durur
        let saved = std::fs::read_to_string(d.path().join("config.json")).unwrap();
        assert!(saved.contains(&digest(token)) && !saved.contains(token));

        (0..5).for_each(|_| drop(c.send("POST", "/login", x, r#"{"code": "X"}"#)));
        let code = json!({"code": *web.code.lock().unwrap()}).to_string();
        assert_eq!(c.send("POST", "/login", x, &code).0, 401); // çok denemeden sonra doğru kod da bekler
    }
}
