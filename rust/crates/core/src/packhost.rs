//! Kaynak paketini oyunculara sunar (core/packhost.py). Yalnızca kayıtlı paketler verilir:
//! `GET /<sunucu kimliği>/<sha1>.zip`. Tamamı gönderilen indirmeler, Bot Doğrulaması (guard) için hatırlanır.
use crate::properties::Properties;
use crate::settings::{truthy, whole};
use crate::{guard, Error, Result, ServerProfile};
use sha1::{Digest, Sha1};
use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

pub const PORT: u16 = 8766;
const REMEMBER: usize = 1000;
const BUSY: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Download {
    pub ip: IpAddr,
    pub at: Instant,
    /// Aynı indirme iki girişi doğrulayamasın diye harcananlar bununla tanınır.
    pub id: u64,
}

#[derive(Default)]
struct Inner {
    /// sunucu kimliği -> (sha1, dosya)
    files: Mutex<HashMap<String, (String, PathBuf)>>,
    downloads: Mutex<(u64, VecDeque<(String, Download)>)>,
    port: Mutex<Option<(u16, Arc<()>)>>,
    busy: AtomicUsize,
}

/// Bütün sunucular için ortak.
#[derive(Clone, Default)]
pub struct PackHost(Arc<Inner>);

impl PackHost {
    pub fn port(&self) -> Option<u16> {
        self.0.port.lock().unwrap().as_ref().map(|p| p.0)
    }

    /// Dinlemeye başlar; başka porttaysa oradan taşınır.
    pub fn start(&self, port: u16) -> std::io::Result<()> {
        let mut now = self.0.port.lock().unwrap();
        if now.as_ref().is_some_and(|p| p.0 == port) {
            return Ok(());
        }
        let l = TcpListener::bind(("0.0.0.0", port))?;
        l.set_nonblocking(true)?;
        let alive = Arc::new(());
        let (me, weak) = (self.clone(), Arc::downgrade(&alive));
        *now = Some((port, alive)); // eski dinleyici, tanıtıcısı düşünce durur
        thread::spawn(move || {
            while weak.strong_count() > 0 {
                match l.accept() {
                    Ok((s, _)) => me.accept(s),
                    Err(_) => thread::sleep(Duration::from_millis(100)),
                }
            }
        });
        Ok(())
    }

    pub fn stop(&self) {
        *self.0.port.lock().unwrap() = None;
    }

    pub fn register(&self, server: &str, file: &Path, sha1: &str) {
        self.0.files.lock().unwrap().insert(server.to_owned(), (sha1.to_owned(), file.to_owned()));
    }

    pub fn unregister(&self, server: &str) {
        self.0.files.lock().unwrap().remove(server);
    }

    /// Bu sunucunun paketini sonuna kadar indirenler.
    pub fn downloads(&self, server: &str) -> Vec<Download> {
        self.0.downloads.lock().unwrap().1.iter().filter(|(s, _)| s == server).map(|(_, d)| *d).collect()
    }

    #[doc(hidden)]
    pub fn record(&self, server: &str, ip: IpAddr) {
        let mut d = self.0.downloads.lock().unwrap();
        d.0 += 1;
        let id = d.0;
        if d.1.len() >= REMEMBER {
            d.1.pop_front();
        }
        d.1.push_back((server.to_owned(), Download { ip, at: Instant::now(), id }));
    }

    fn accept(&self, s: TcpStream) {
        if self.0.busy.fetch_add(1, Ordering::SeqCst) >= BUSY {
            self.0.busy.fetch_sub(1, Ordering::SeqCst);
            return;
        }
        let me = self.clone();
        thread::spawn(move || {
            let _ = me.serve(s);
            me.0.busy.fetch_sub(1, Ordering::SeqCst);
        });
    }

    fn serve(&self, s: TcpStream) -> std::io::Result<()> {
        s.set_nonblocking(false)?;
        s.set_read_timeout(Some(Duration::from_secs(10)))?;
        s.set_write_timeout(Some(Duration::from_secs(60)))?;
        let ip = s.peer_addr()?.ip();
        let mut r = BufReader::new(s.try_clone()?.take(8192));
        let mut head = String::new();
        while r.read_line(&mut head)? > 2 {}
        let mut words = head.split(' ');
        let (method, path) = (words.next().unwrap_or(""), words.next().unwrap_or(""));
        let path = path.split('?').next().unwrap_or("").trim_start_matches('/');
        let found = path.strip_suffix(".zip").and_then(|p| p.split_once('/')).and_then(|(id, sha)| {
            let f = self.0.files.lock().unwrap().get(id).cloned()?;
            (f.0 == sha && (method == "GET" || method == "HEAD")).then(|| (id.to_owned(), f.1))
        });
        let mut out = s;
        let opened = found.and_then(|(id, f)| Some((id, std::fs::File::open(f).ok()?)));
        let Some((id, mut file)) = opened else {
            return out.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        };
        let size = file.metadata()?.len();
        write!(
            out,
            "HTTP/1.1 200 OK\r\nContent-Type: application/zip\r\nContent-Length: {size}\r\nCache-Control: no-store\r\n\
             Connection: close\r\n\r\n"
        )?;
        if method == "GET" {
            std::io::copy(&mut file, &mut out)?;
            self.record(&id, ip);
        }
        Ok(())
    }
}

// ------------------------------------------------------------------ paylaşım
/// İçerik editörünün ürettiği kaynak paketi.
pub const PACK: &str = "spypaper_resourcepack.zip";

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Addan türetilen sabit kimlik (UUID v5, Python'daki `uuid5(NAMESPACE_URL, …)`).
pub(crate) fn uuid5(name: &str) -> String {
    const URL: [u8; 16] = [0x6b, 0xa7, 0xb8, 0x11, 0x9d, 0xad, 0x11, 0xd1, 0x80, 0xb4, 0, 0xc0, 0x4f, 0xd4, 0x30, 0xc8];
    let mut b: [u8; 20] = Sha1::new().chain_update(URL).chain_update(name).finalize().into();
    b[6] = b[6] & 0x0f | 0x50;
    b[8] = b[8] & 0x3f | 0x80;
    let h = hex(&b[..16]);
    [&h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..]].join("-")
}

/// Paylaşım açıksa ve paket varsa yayınlar. `announce`: adres ve özet server.properties'e de yazılır (paket ya da ayar
/// değiştiğinde). Paylaşılıyorsa `true`.
pub fn share(p: &ServerProfile, host: &PackHost, announce: bool) -> Result<bool> {
    let cfg = p.get("content_share");
    let text = |k: &str| cfg[k].as_str().unwrap_or("").trim().to_owned();
    let (file, address) = (p.path().join(PACK), text("address"));
    if !truthy(&cfg["enabled"]) || address.is_empty() || !file.is_file() {
        host.unregister(p.id());
        return Ok(false);
    }
    let port = whole(&cfg["port"]).and_then(|n| u16::try_from(n).ok()).filter(|n| *n > 0).unwrap_or(PORT);
    host.start(port).map_err(|e| Error::new("Port {port} açılamadı: {e}").with("port", port).with("e", e))?;
    let fail = |e: std::io::Error| Error::new("İşlem başarısız: {e}").with("e", e);
    let sha = hex(&Sha1::digest(std::fs::read(&file).map_err(fail)?));
    host.register(p.id(), &file, &sha);
    let props = Properties::new(&p.path());
    if announce && props.exists() {
        let name = if address.contains(':') { format!("[{address}]") } else { address };
        let url = format!("http://{name}:{port}/{}/{sha}.zip", p.id());
        // Bot Doğrulaması paketi zorunlu kılar
        let must = truthy(&cfg["required"]) || guard::active(p, "captcha");
        props.save(&[
            ("resource-pack", &url),
            ("resource-pack-sha1", &sha),
            ("require-resource-pack", if must { "true" } else { "false" }),
            ("resource-pack-id", &uuid5(&format!("{url}{sha}"))),
        ])?;
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Settings;

    fn get(port: u16, path: &str) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(s, "GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        out
    }

    #[test]
    fn only_the_shared_pack_is_served() {
        let d = tempfile::tempdir().unwrap();
        let p =
            Settings::open(d.path().join("config.json")).unwrap().add_server(d.path().to_str().unwrap(), "A").unwrap();
        let host = PackHost::default();
        std::fs::write(d.path().join("server.properties"), "resource-pack=\n").unwrap();
        std::fs::write(d.path().join(PACK), "paket").unwrap();
        assert!(!share(&p, &host, true).unwrap());
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        p.set("content_share", serde_json::json!({"enabled": true, "address": "127.0.0.1", "port": port})).unwrap();
        assert!(share(&p, &host, true).unwrap());
        let url = Properties::new(d.path()).get("resource-pack").unwrap();
        let path = url.split_once(&format!(":{port}")).unwrap().1.to_owned();
        assert!(get(port, &path).ends_with("\r\n\r\npaket"));
        for bad in ["/", "/config.json", &path.replace(".zip", ""), &format!("/{}/../config.json", p.id())] {
            assert!(get(port, bad).starts_with("HTTP/1.1 404"), "{bad}");
        }
        assert_eq!(host.downloads(p.id()).len(), 1);
        assert_eq!(uuid5("http://example.com/"), "0a300ee9-f9e4-5697-a51a-efc7fafaba67");
        p.set("content_share", serde_json::json!({})).unwrap();
        assert!(!share(&p, &host, false).unwrap() && get(port, &path).starts_with("HTTP/1.1 404"));
    }
}
