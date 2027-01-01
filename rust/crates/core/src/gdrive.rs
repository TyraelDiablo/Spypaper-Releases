//! Bulut yedekleme: Google Drive (core/gdrive.py).
//!
//! Bağlama: tarayıcıda Google girişi; kullanıcı izin verince Google tarayıcıyı `http://127.0.0.1:<port>/` adresine
//! yollar, Spypaper kodu oradan alır (OAuth 2.0 + PKCE). Panel başka bir cihazdan kullanılıyorsa o sayfa açılmaz;
//! adresi yapıştırmak yeter ([`Drive::paste`]). İzin yalnızca `drive.file`: Spypaper yalnızca kendi dosyalarını görür.
//! Yenileme anahtarı config.json'dan ayrı, gizli ve korunmuş bir dosyada durur.
use crate::error::{Error, Result};
use crate::net::Net;
use crate::secrets::{protect, unprotect};
use crate::util::{hide_file, random_bytes, write_atomic};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use ureq::http;

const CLIENT: &str = "gdrive_client.json";
const TOKENS: &str = "gdrive_token.json";
const SECRET: [&str; 2] = ["refresh_token", "access_token"];
const SCOPE: &str = "https://www.googleapis.com/auth/drive.file openid email";
const AUTH: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const TOKEN: &str = "https://oauth2.googleapis.com/token";
const REVOKE: &str = "https://oauth2.googleapis.com/revoke";
const API: &str = "https://www.googleapis.com/drive/v3";
const UPLOAD: &str = "https://www.googleapis.com/upload/drive/v3/files";
const ROOT: &str = "Spypaper Yedekleri";
const FOLDER: &str = "application/vnd.google-apps.folder";
const CHUNK: usize = 8 * 1024 * 1024;
/// Google girişi bu süre beklenir.
const WAIT: Duration = Duration::from_secs(600);
const SHORT: Duration = Duration::from_secs(60);

const NO_SCOPE: &str = "Google Drive izni verilmedi. Yeniden bağlan ve izin ekranında Google Drive kutusunu işaretle.";

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn encode(s: &str) -> String {
    let keep = |b: u8| b.is_ascii_alphanumeric() || b"-_.~".contains(&b);
    s.bytes().map(|b| if keep(b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn form(pairs: &[(&str, &str)]) -> String {
    pairs.iter().map(|(k, v)| format!("{k}={}", encode(v))).collect::<Vec<_>>().join("&")
}

fn decode(s: &str) -> String {
    let (b, mut out, mut i) = (s.as_bytes(), Vec::new(), 0);
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        out.push(hex.unwrap_or(if b[i] == b'+' { b' ' } else { b[i] }));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn query(address: &str) -> HashMap<String, String> {
    let q = address.trim().split_once('?').map_or("", |x| x.1);
    let q = q.split('#').next().unwrap_or("");
    q.split('&').filter_map(|p| p.split_once('=')).map(|(k, v)| (decode(k), decode(v))).collect()
}

/// Sunucunun son yüklemesi.
#[derive(Debug, Clone, PartialEq)]
pub enum Upload {
    Running { file: String, sent: u64, total: u64 },
    Done(String),
    Failed(Error),
}

/// Google girişi bekleniyor.
struct Flow {
    state: String,
    verifier: String,
    redirect: String,
    over: AtomicBool,
}

struct Inner {
    folder: PathBuf,
    flow: Mutex<Option<Arc<Flow>>>,
    /// Son bağlama denemesinin hatası.
    error: Mutex<Option<Error>>,
    uploads: Mutex<HashMap<String, Upload>>,
    /// Yüklemeler sırayla yapılır; anahtar dosyası da bu kilitle yazılır.
    queue: Mutex<()>,
    tokens: Mutex<()>,
}

#[derive(Clone)]
pub struct Drive(Arc<Inner>);

type Answer = (u16, http::HeaderMap, Value);

impl Drive {
    /// `folder`: Spypaper'ın klasörü.
    pub fn new(folder: &Path) -> Self {
        let me = Self(Arc::new(Inner {
            folder: folder.to_owned(),
            flow: Mutex::default(),
            error: Mutex::default(),
            uploads: Mutex::default(),
            queue: Mutex::default(),
            tokens: Mutex::default(),
        }));
        // eski sürümden kalan düz metin anahtar korunmuş hâliyle yazılsın
        let plain = me.file().is_file()
            && fs::read_to_string(me.file()).is_ok_and(|t| !t.contains("dpapi:") && !t.contains("b64:"));
        if plain {
            let _ = me.save(&me.load());
        }
        me
    }

    fn file(&self) -> PathBuf {
        self.0.folder.join(TOKENS)
    }

    /// İstemci bilgileri: Spypaper klasöründeki dosya ya da programa gömülü olan.
    fn client(&self) -> Option<(String, String)> {
        let own = fs::read_to_string(self.0.folder.join(CLIENT)).ok();
        let built = include_str!(concat!(env!("OUT_DIR"), "/gdrive_client.json"));
        [own.as_deref().unwrap_or("{}"), built].iter().find_map(|t| {
            let v: Value = serde_json::from_str(t).ok()?;
            let d = v.get("installed").unwrap_or(&v); // Google'ın indirdiği biçim
            let get = |k: &str| d[k].as_str().filter(|s| !s.is_empty()).map(str::to_owned);
            Some((get("client_id")?, get("client_secret")?))
        })
    }

    pub fn configured(&self) -> bool {
        self.client().is_some()
    }

    fn load(&self) -> Map<String, Value> {
        let text = fs::read_to_string(self.file()).unwrap_or_default();
        let Ok(Value::Object(mut d)) = serde_json::from_str(&text) else { return Map::new() };
        for k in SECRET {
            if let Some(v) = d.get(k).and_then(Value::as_str).map(unprotect) {
                d.insert(k.to_owned(), v.into());
            }
        }
        d
    }

    fn save(&self, d: &Map<String, Value>) -> Result<()> {
        let mut d = d.clone();
        for k in SECRET {
            if let Some(v) = d.get(k).and_then(Value::as_str).map(protect) {
                d.insert(k.to_owned(), v.into());
            }
        }
        let p = self.file();
        hide_file(&p, false, true);
        let text = serde_json::to_vec_pretty(&d).expect("anahtar dosyası");
        write_atomic(&p, &text).map_err(|e| Error::new("İşlem başarısız: {e}").with("e", e))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&p, fs::Permissions::from_mode(0o600));
        }
        hide_file(&p, true, true);
        Ok(())
    }

    /// Bağlı hesabın e-postası; bağlı değilse `None`.
    pub fn account(&self) -> Option<String> {
        let d = self.load();
        let text = |k: &str| d.get(k).and_then(Value::as_str).unwrap_or("").to_owned();
        let scope = d.get("scope").is_none_or(|s| s.as_str().is_none_or(|s| s.contains("auth/drive.file")));
        (scope && !text("refresh_token").is_empty()).then(|| text("email"))
    }

    pub fn waiting(&self) -> bool {
        self.0.flow.lock().unwrap().is_some()
    }

    /// Son bağlama denemesi başarısızsa nedeni.
    pub fn error(&self) -> Option<Error> {
        self.0.error.lock().unwrap().clone()
    }

    pub fn upload_of(&self, server: &str) -> Option<Upload> {
        self.0.uploads.lock().unwrap().get(server).cloned()
    }

    pub fn unlink(&self, net: &Net) {
        let key = self.load().get("refresh_token").and_then(Value::as_str).unwrap_or("").to_owned();
        if !key.is_empty() {
            let _ = post(net, REVOKE, &[("token", &key)]);
        }
        let _ = fs::remove_file(self.file());
    }

    // ------------------------------------------------------------------ bağlama
    /// Girişi başlatır ve açılacak Google adresini verir. `texts`: dönülen sayfanın yazıları (oldu, iptal).
    /// `linked`, bağlanınca bir kez çağrılır.
    pub fn link(&self, net: &Net, texts: [String; 2], linked: impl FnOnce() + Send + 'static) -> Result<String> {
        let missing = || Error::new("Google Drive istemci bilgileri eksik.");
        let (id, _) = self.client().ok_or_else(missing)?;
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .and_then(|l| l.set_nonblocking(true).map(|()| l))
            .map_err(|e| Error::new("İşlem başarısız: {e}").with("e", e))?;
        let port = listener.local_addr().map_or(0, |a| a.port());
        let flow = Arc::new(Flow {
            state: URL_SAFE_NO_PAD.encode(random_bytes::<16>()),
            verifier: URL_SAFE_NO_PAD.encode(random_bytes::<48>()),
            redirect: format!("http://127.0.0.1:{port}/"),
            over: AtomicBool::default(),
        });
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(&flow.verifier));
        let url = form(&[
            ("client_id", &id),
            ("redirect_uri", &flow.redirect),
            ("response_type", "code"),
            ("scope", SCOPE),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
            ("state", &flow.state),
            ("access_type", "offline"),
            ("prompt", "consent"),
        ]);
        if let Some(old) = self.0.flow.lock().unwrap().replace(flow.clone()) {
            old.over.store(true, Ordering::SeqCst);
        }
        *self.0.error.lock().unwrap() = None;
        let (me, net) = (self.clone(), net.clone());
        thread::spawn(move || {
            let end = Instant::now() + WAIT;
            while !flow.over.load(Ordering::SeqCst) {
                if Instant::now() > end {
                    me.end(&flow, Some(Error::new("Google'dan yanıt gelmedi (süre doldu ya da iptal edildi).")));
                    break;
                }
                match listener.accept() {
                    Ok((s, _)) => me.answer(&net, &flow, s, &texts),
                    Err(_) => thread::sleep(Duration::from_millis(200)),
                }
            }
            if me.account().is_some() && me.error().is_none() {
                linked();
            }
        });
        Ok(format!("{AUTH}?{url}"))
    }

    pub fn cancel(&self) {
        if let Some(f) = self.0.flow.lock().unwrap().take() {
            f.over.store(true, Ordering::SeqCst);
        }
    }

    /// Tarayıcının vardığı `http://127.0.0.1:…/?code=…` adresi; panel başka bir cihazdan kullanılıyorsa.
    pub fn paste(&self, net: &Net, address: &str) -> Result<()> {
        let flow = self.0.flow.lock().unwrap().clone();
        let flow = flow.ok_or_else(|| Error::new("Google'dan yanıt gelmedi (süre doldu ya da iptal edildi)."))?;
        let q = query(address);
        if q.get("state") != Some(&flow.state) {
            return Err(Error::new("Bu adres Google girişinin sonundaki adres değil."));
        }
        self.finish(net, &flow, &q)
    }

    fn end(&self, flow: &Arc<Flow>, error: Option<Error>) {
        let mut now = self.0.flow.lock().unwrap();
        if now.as_ref().is_some_and(|f| Arc::ptr_eq(f, flow)) {
            *now = None;
            *self.0.error.lock().unwrap() = error;
        }
        drop(now);
        flow.over.store(true, Ordering::SeqCst);
    }

    fn answer(&self, net: &Net, flow: &Arc<Flow>, mut s: TcpStream, texts: &[String; 2]) {
        let _ = s.set_nonblocking(false);
        let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
        let (mut head, mut buf) = (Vec::new(), [0; 2048]);
        while !head.windows(4).any(|w| w == b"\r\n\r\n") && head.len() < 32 * 1024 {
            match s.read(&mut buf) {
                Ok(n) if n > 0 => head.extend_from_slice(&buf[..n]),
                _ => break,
            }
        }
        let head = String::from_utf8_lossy(&head).into_owned();
        let q = query(head.split_whitespace().nth(1).unwrap_or(""));
        if q.get("state") != Some(&flow.state) {
            let _ = s.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"); // favicon vb.
            return;
        }
        let ok = self.finish(net, flow, &q).is_ok();
        let body = page(ok, &texts[usize::from(!ok)]);
        let _ = write!(
            s,
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
    }

    fn finish(&self, net: &Net, flow: &Arc<Flow>, q: &HashMap<String, String>) -> Result<()> {
        let r = self.exchange(net, flow, q);
        self.end(flow, r.as_ref().err().cloned());
        r
    }

    fn exchange(&self, net: &Net, flow: &Flow, q: &HashMap<String, String>) -> Result<()> {
        let Some(code) = q.get("code") else {
            return Err(Error::new("Google izni verilmedi: {e}").with("e", q.get("error").map_or("?", String::as_str)));
        };
        let (id, secret) = self.client().unwrap_or_default();
        let (status, tok) = post(
            net,
            TOKEN,
            &[
                ("client_id", &id),
                ("client_secret", &secret),
                ("code", code),
                ("code_verifier", &flow.verifier),
                ("grant_type", "authorization_code"),
                ("redirect_uri", &flow.redirect),
            ],
        )?;
        if status != 200 {
            return Err(refused(status, &tok));
        }
        let text = |k: &str| tok[k].as_str().unwrap_or("");
        let scope = Some(text("scope")).filter(|s| !s.is_empty()).or(q.get("scope").map(String::as_str)).unwrap_or("");
        let refresh = text("refresh_token");
        if !scope.contains("auth/drive.file") {
            // izin ekranında Drive kutusu işaretlenmemiş: yalnızca e-posta izni gelir
            let key = if refresh.is_empty() { text("access_token") } else { refresh };
            let _ = post(net, REVOKE, &[("token", key)]);
            return Err(Error::new(NO_SCOPE));
        }
        if refresh.is_empty() {
            return Err(Error::new("Google yenileme anahtarı vermedi. Bağlantıyı kesip yeniden dene."));
        }
        let email = text("id_token")
            .split('.')
            .nth(1)
            .and_then(|p| URL_SAFE_NO_PAD.decode(p.trim_end_matches('=')).ok())
            .and_then(|p| serde_json::from_slice::<Value>(&p).ok())
            .and_then(|v| Some(v["email"].as_str()?.to_owned()));
        let d = json!({"refresh_token": refresh, "access_token": text("access_token"), "email": email.unwrap_or_default(),
            "expires": now() + tok["expires_in"].as_u64().unwrap_or(3600), "scope": scope});
        let _one = self.0.tokens.lock().unwrap();
        self.save(d.as_object().expect("nesne"))
    }

    // ------------------------------------------------------------------ istekler
    fn access(&self, net: &Net) -> Result<String> {
        let _one = self.0.tokens.lock().unwrap();
        let mut d = self.load();
        let text = |d: &Map<String, Value>, k: &str| d.get(k).and_then(Value::as_str).unwrap_or("").to_owned();
        let refresh = text(&d, "refresh_token");
        if refresh.is_empty() {
            return Err(Error::new("Google Drive bağlı değil."));
        }
        let (access, expires) = (text(&d, "access_token"), d.get("expires").and_then(Value::as_f64).unwrap_or(0.0));
        if !access.is_empty() && expires > now() as f64 + 60.0 {
            return Ok(access);
        }
        let (id, secret) = self.client().unwrap_or_default();
        let (status, r) = post(
            net,
            TOKEN,
            &[
                ("client_id", &id),
                ("client_secret", &secret),
                ("refresh_token", &refresh),
                ("grant_type", "refresh_token"),
            ],
        )?;
        match status {
            200 => {}
            400 | 401 => {
                return Err(Error::new("Google Drive izni geri alınmış ya da süresi dolmuş. Yeniden bağla."));
            }
            s => return Err(refused(s, &r)),
        }
        let new = r["access_token"].as_str().unwrap_or("").to_owned();
        d.insert("access_token".into(), new.as_str().into());
        d.insert("expires".into(), (now() + r["expires_in"].as_u64().unwrap_or(3600)).into());
        self.save(&d)?;
        Ok(new)
    }

    fn call(&self, net: &Net, method: &str, url: &str, headers: &[(&str, &str)], body: &[u8]) -> Result<Answer> {
        let token = format!("Bearer {}", self.access(net)?);
        let mut all = vec![("Authorization", token.as_str())];
        all.extend(headers);
        let limit = if body.len() > 1 << 20 { Duration::from_secs(600) } else { SHORT };
        let (status, head, data) = net.send(method, url, &all, body, limit).map_err(offline)?;
        let text = String::from_utf8_lossy(&data);
        if status == 403
            && (text.contains("insufficientPermissions") || text.contains("insufficient authentication scopes"))
        {
            self.unlink(net);
            return Err(Error::new(NO_SCOPE));
        }
        let v = serde_json::from_slice(&data).unwrap_or(Value::Null);
        if status >= 400 {
            return Err(refused(status, &if v.is_null() { json!(text) } else { v }));
        }
        Ok((status, head, v))
    }

    fn folder(&self, net: &Net, name: &str, parent: Option<&str>) -> Result<String> {
        let quoted = name.replace('\\', "\\\\").replace('\'', "\\'");
        let mut q = format!("mimeType='{FOLDER}' and name='{quoted}' and trashed=false");
        if let Some(p) = parent {
            q += &format!(" and '{p}' in parents");
        }
        let url = format!("{API}/files?{}", form(&[("q", &q), ("fields", "files(id,name)"), ("spaces", "drive")]));
        if let Some(id) = self.call(net, "GET", &url, &[], b"")?.2["files"][0]["id"].as_str() {
            return Ok(id.to_owned());
        }
        let mut body = json!({"name": name, "mimeType": FOLDER});
        if let Some(p) = parent {
            body["parents"] = json!([p]);
        }
        let r = self.call(net, "POST", &format!("{API}/files?fields=id"), &[JSON], body.to_string().as_bytes())?.2;
        Ok(r["id"].as_str().unwrap_or("").to_owned())
    }

    /// Yedeği arka planda yükler. `id`, `name`: sunucu; `keep` > 0 ise Drive'da en yeni `keep` yedek kalır.
    pub fn upload(&self, net: Net, id: &str, name: &str, zip: &Path, keep: usize) {
        let (me, id, name, zip) = (self.clone(), id.to_owned(), name.to_owned(), zip.to_owned());
        let file = zip.file_name().unwrap_or_default().to_string_lossy().into_owned();
        me.note(&id, Upload::Running { file: file.clone(), sent: 0, total: 0 });
        thread::spawn(move || {
            let _one = me.0.queue.lock().unwrap_or_else(|e| e.into_inner());
            let done = me.send(&net, &id, &name, &zip, keep);
            me.note(&id, done.map_or_else(Upload::Failed, |()| Upload::Done(file)));
        });
    }

    fn note(&self, server: &str, u: Upload) {
        self.0.uploads.lock().unwrap().insert(server.to_owned(), u);
    }

    fn send(&self, net: &Net, id: &str, server: &str, zip: &Path, keep: usize) -> Result<()> {
        let io = |e: std::io::Error| Error::new("İşlem başarısız: {e}").with("e", e);
        let root = self.folder(net, ROOT, None)?;
        let parent = self.folder(net, if server.is_empty() { "Sunucu" } else { server }, Some(&root))?;
        let mut f = fs::File::open(zip).map_err(io)?;
        let size = f.metadata().map_err(io)?.len();
        let file = zip.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let meta = json!({"name": file, "parents": [parent]}).to_string();
        let length = size.to_string();
        let about = [JSON, ("X-Upload-Content-Type", "application/zip"), ("X-Upload-Content-Length", length.as_str())];
        let (_, head, _) =
            self.call(net, "POST", &format!("{UPLOAD}?uploadType=resumable"), &about, meta.as_bytes())?;
        let session = head.get("location").and_then(|l| l.to_str().ok());
        let session = session.ok_or_else(|| Error::new("Google Drive yükleme oturumu açılamadı."))?.to_owned();
        let (mut sent, mut tries) = (0, 0);
        let mut buf = Vec::with_capacity(CHUNK);
        loop {
            f.seek(SeekFrom::Start(sent)).map_err(io)?;
            buf.clear();
            (&mut f).take(CHUNK as u64).read_to_end(&mut buf).map_err(io)?;
            let range = format!("bytes {sent}-{}/{size}", (sent + buf.len() as u64).saturating_sub(1));
            let r = self.call(net, "PUT", &session, &[("Content-Range", &range)], &buf);
            match r {
                Ok((200 | 201, ..)) => break,
                Ok((_, head, _)) => (sent, tries) = (arrived(&head), 0),
                Err(e) => {
                    tries += 1;
                    if tries > 4 {
                        return Err(e);
                    }
                    thread::sleep(Duration::from_secs(5 * (tries - 1))); // ilk deneme hemen
                                                                         // kopan parçanın ne kadarı ulaştı?
                    let asked = self.call(net, "PUT", &session, &[("Content-Range", &format!("bytes */{size}"))], b"");
                    match asked {
                        Ok((200 | 201, ..)) => break,
                        Ok((_, head, _)) => sent = arrived(&head),
                        Err(_) => {}
                    }
                }
            }
            self.note(id, Upload::Running { file: file.clone(), sent, total: size });
        }
        if keep > 0 {
            let q = format!("'{parent}' in parents and trashed=false and mimeType!='{FOLDER}'");
            let what = [("q", &*q), ("fields", "files(id)"), ("orderBy", "createdTime desc"), ("pageSize", "200")];
            let all = self.call(net, "GET", &format!("{API}/files?{}", form(&what)), &[], b"")?.2;
            for old in all["files"].as_array().into_iter().flatten().skip(keep).filter_map(|f| f["id"].as_str()) {
                let _ = self.call(net, "DELETE", &format!("{API}/files/{old}"), &[], b"");
            }
        }
        Ok(())
    }
}

const JSON: (&str, &str) = ("Content-Type", "application/json; charset=UTF-8");

/// `Range: bytes=0-N` -> sıradaki bayt
fn arrived(head: &http::HeaderMap) -> u64 {
    let last = head.get("range").and_then(|r| r.to_str().ok()?.rsplit_once('-')?.1.parse::<u64>().ok());
    last.map_or(0, |n| n + 1)
}

fn offline(e: String) -> Error {
    Error::new("Google'a ulaşılamadı: {e}").with("e", e)
}

fn refused(code: u16, v: &Value) -> Error {
    let m = &v["error"]["message"];
    let m = m.as_str().or(v["error_description"].as_str()).or(v["error"].as_str()).or(v.as_str());
    let text: String = m.unwrap_or("").chars().take(300).collect();
    Error::new("Google Drive hatası ({code}): {msg}").with("code", code).with("msg", text)
}

fn post(net: &Net, url: &str, pairs: &[(&str, &str)]) -> Result<(u16, Value)> {
    let head = [("Content-Type", "application/x-www-form-urlencoded")];
    let (status, _, body) = net.send("POST", url, &head, form(pairs).as_bytes(), SHORT).map_err(offline)?;
    Ok((status, serde_json::from_slice(&body).unwrap_or(Value::Null)))
}

/// Google'dan dönülen sayfa.
fn page(ok: bool, text: &str) -> String {
    let (color, mark) = if ok { ("#3ddc84", "M30 52l14 14 28-30") } else { ("#e5484d", "M34 34l32 32M66 34L34 66") };
    let text = text.replace('&', "&amp;").replace('<', "&lt;");
    format!(
        r#"<!doctype html><html><head><meta charset="utf-8"><title>Spypaper</title><style>
body{{margin:0;height:100vh;display:flex;align-items:center;justify-content:center;flex-direction:column;background:#0d0f14;color:#e9edf5;font-family:"Segoe UI",system-ui,sans-serif;text-align:center}}
svg{{width:120px;fill:none;stroke:{color};stroke-width:5;stroke-linecap:round;stroke-linejoin:round}}
path,circle{{stroke-dasharray:283;stroke-dashoffset:283;animation:d .8s ease-out forwards}}path{{animation-delay:.5s}}
@keyframes d{{to{{stroke-dashoffset:0}}}}h1{{font-weight:600;font-size:26px;margin:22px 20px 6px}}p{{color:#9aa3b5;margin:0}}
</style></head><body><svg viewBox="0 0 100 100"><circle cx="50" cy="50" r="45"/><path d="{mark}"/></svg><h1>{text}</h1><p>Spypaper · Google Drive</p></body></html>"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};

    type Log = Arc<Mutex<Vec<(String, String, Vec<u8>)>>>;

    /// Google'ın yerine geçen sunucu. İkinci parça bir kez yarıda kalır.
    fn google(log: Log) -> String {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        let (b, mut broken) = (base.clone(), false);
        thread::spawn(move || {
            for s in l.incoming() {
                let mut s = s.unwrap();
                let mut r = BufReader::new(s.try_clone().unwrap());
                let (mut first, mut len, mut range) = (String::new(), 0, String::new());
                r.read_line(&mut first).unwrap();
                loop {
                    let mut h = String::new();
                    r.read_line(&mut h).unwrap();
                    let low = h.trim().to_lowercase();
                    if let Some(n) = low.strip_prefix("content-length: ") {
                        len = n.parse().unwrap();
                    }
                    if let Some(n) = low.strip_prefix("content-range: ") {
                        n.clone_into(&mut range);
                    }
                    if low.is_empty() {
                        break;
                    }
                }
                let mut body = vec![0; len];
                r.read_exact(&mut body).unwrap();
                let first = first.trim().trim_end_matches(" HTTP/1.1").to_owned();
                let (mut status, mut head, mut out) = ("200 OK", String::new(), json!({}));
                let id = URL_SAFE_NO_PAD.encode(r#"{"email":"ali@example.com"}"#);
                if first.contains("/token") {
                    let scope = if String::from_utf8_lossy(&body).contains("code=dar") { "email" } else { SCOPE };
                    out = json!({"access_token": "A", "refresh_token": "R", "expires_in": 10, "scope": scope, "id_token": format!("x.{id}.y")});
                } else if first.starts_with("POST") && first.contains("uploadType=resumable") {
                    head = format!("Location: {b}/oturum\r\n");
                } else if first.starts_with("PUT") {
                    let total: u64 = range.rsplit('/').next().unwrap().parse().unwrap();
                    let end = |r: &str| r.split(['-', '/']).nth(1).and_then(|n| n.parse::<u64>().ok());
                    if range.starts_with("bytes */") {
                        (status, head) = ("308 Resume Incomplete", format!("Range: bytes=0-{}\r\n", CHUNK + 99));
                    } else if range.starts_with(&format!("bytes {CHUNK}-")) && !std::mem::replace(&mut broken, true) {
                        status = "503 Service Unavailable";
                    } else if end(&range) != Some(total - 1) {
                        (status, head) =
                            ("308 Resume Incomplete", format!("Range: bytes=0-{}\r\n", end(&range).unwrap()));
                    }
                } else if first.starts_with("GET") && first.contains("createdTime") {
                    out = json!({"files": [{"id": "yeni"}, {"id": "eski1"}, {"id": "eski2"}]});
                } else if first.starts_with("GET") {
                    out = json!({"files": []});
                } else if first.starts_with("POST") && first.contains("/files") {
                    out = json!({"id": "K"});
                }
                log.lock().unwrap().push((first, range, body));
                let out = out.to_string();
                let _ = write!(
                    s,
                    "HTTP/1.1 {status}\r\n{head}Content-Length: {}\r\nConnection: close\r\n\r\n{out}",
                    out.len()
                );
            }
        });
        base
    }

    #[test]
    fn backups_reach_the_drive() {
        let d = tempfile::tempdir().unwrap();
        let log = Log::default();
        let net = Net::new("").with_mirror(&google(log.clone()));
        let drive = Drive::new(d.path());
        assert!(drive.account().is_none());
        fs::write(d.path().join(CLIENT), r#"{"installed": {"client_id": "C", "client_secret": "S"}}"#).unwrap();
        let link = || drive.link(&net, ["oldu".into(), "iptal".into()], || {}).unwrap();

        // Drive kutusu işaretlenmemiş
        let q = query(&link());
        assert!(drive.paste(&net, "http://127.0.0.1/?code=x&state=yanlis").is_err() && drive.waiting());
        let back = |q: &HashMap<String, String>, code: &str| {
            format!("{}?state={}&code={code}", q["redirect_uri"], encode(&q["state"]))
        };
        assert_eq!(drive.paste(&net, &back(&q, "dar")).unwrap_err().template, NO_SCOPE);
        assert!(!drive.waiting() && drive.account().is_none() && drive.error().is_some());

        // tarayıcı geri döner
        let q = query(&link());
        let port = q["redirect_uri"].trim_end_matches('/').rsplit(':').next().unwrap().to_owned();
        let mut s = TcpStream::connect(format!("127.0.0.1:{port}")).unwrap();
        write!(s, "GET /?state={}&code=iyi%2F1 HTTP/1.1\r\n\r\n", encode(&q["state"])).unwrap();
        let mut page = String::new();
        s.read_to_string(&mut page).unwrap();
        assert!(page.contains("oldu") && !drive.waiting() && drive.error().is_none());
        assert_eq!(drive.account().as_deref(), Some("ali@example.com"));
        let text = fs::read_to_string(d.path().join(TOKENS)).unwrap();
        assert!(!text.contains("\"R\""), "{text}");
        let sent = log.lock().unwrap().iter().rfind(|r| r.0.contains("/token")).map(|r| r.2.clone());
        let sent = String::from_utf8(sent.unwrap()).unwrap();
        assert!(sent.contains("code=iyi%2F1") && sent.contains("code_verifier="), "{sent}");

        // iki buçuk parça; ikincisi yarıda kalıp kaldığı yerden sürer
        let data: Vec<u8> = (0..CHUNK * 2 + 777).map(|i| (i / 7) as u8).collect();
        let zip = d.path().join("world_backup_1.zip");
        fs::write(&zip, &data).unwrap();
        log.lock().unwrap().clear();
        drive.upload(net, "s1", "Ali'nin sunucusu", &zip, 1);
        let end = Instant::now() + Duration::from_secs(30);
        while matches!(drive.upload_of("s1"), Some(Upload::Running { .. })) && Instant::now() < end {
            thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(drive.upload_of("s1"), Some(Upload::Done("world_backup_1.zip".into())));
        let log = log.lock().unwrap();
        assert!(log.iter().any(|r| r.0.contains("Ali%5C%27nin%20sunucusu")));
        let mut got = vec![0; data.len()];
        for (_, range, body) in log.iter().filter(|r| r.0.starts_with("PUT") && !r.1.starts_with("bytes */")) {
            let at: usize = range[6..].split('-').next().unwrap().parse().unwrap();
            got[at..at + body.len()].copy_from_slice(body);
        }
        assert!(got == data);
        let ranges: Vec<&str> = log.iter().filter(|r| r.0.starts_with("PUT")).map(|r| r.1.as_str()).collect();
        assert_eq!(ranges.len(), 5, "{ranges:?}");
        let gone: Vec<&str> = log.iter().filter(|r| r.0.starts_with("DELETE")).map(|r| &*r.0).collect();
        assert_eq!(gone.len(), 2, "{gone:?}");
    }
}
