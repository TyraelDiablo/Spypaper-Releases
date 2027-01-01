//! İnternet istekleri: JSON/metin okuma ve doğrulanmış dosya indirme.
//! Sertifikalar işletim sisteminin deposundan okunur (HTTPS tarayan antivirüsler ve şirket ağları kendi sertifikasını
//! oraya ekler); depo boşsa ya da yoksa gömülü liste kullanılır. HTTPS_PROXY ortam değişkenine uyulur.
use crate::error::{Error, Result};
use serde_json::Value;
use sha1::Sha1;
use sha2::{Digest, Sha256, Sha512};
use std::fs;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::{Arc, LazyLock};
use std::time::Duration;
use ureq::tls::{Certificate, RootCerts, TlsConfig};
use ureq::{http, Agent, Body};

/// Yanıt metni için üst sınır; indirmeler bununla sınırlı değildir.
const TEXT_LIMIT: u64 = 64 * 1024 * 1024;

/// İndirilen dosyanın beklenen özeti (onaltılık).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Check {
    /// Sağlayıcı özet vermiyor; yalnızca boyuta bakılır.
    #[default]
    None,
    Sha1(String),
    Sha256(String),
    Sha512(String),
}

impl Check {
    pub fn sha1(hex: &str) -> Self {
        if hex.is_empty() {
            Check::None
        } else {
            Check::Sha1(hex.to_lowercase())
        }
    }

    pub fn sha512(hex: &str) -> Self {
        if hex.is_empty() {
            Check::None
        } else {
            Check::Sha512(hex.to_lowercase())
        }
    }

    pub fn sha256(hex: &str) -> Self {
        if hex.is_empty() {
            Check::None
        } else {
            Check::Sha256(hex.to_lowercase())
        }
    }
}

enum Hasher {
    None,
    Sha1(Sha1),
    Sha256(Sha256),
    Sha512(Sha512),
}

#[derive(Clone)]
pub struct Net {
    agent: Agent,
    /// Tarayıcı kimliği: PaperMC'ye iletişim bilgisiyle, diğerlerine onsuz.
    paper_agent: String,
    user_agent: String,
    mirror: Option<String>,
}

fn roots() -> RootCerts {
    static ROOTS: LazyLock<Option<Arc<Vec<Certificate<'static>>>>> = LazyLock::new(|| {
        let found = rustls_native_certs::load_native_certs().certs;
        let list: Vec<_> = found.iter().map(|c| Certificate::from_der(c).to_owned()).collect();
        (!list.is_empty()).then(|| Arc::new(list))
    });
    ROOTS.clone().map_or(RootCerts::WebPki, RootCerts::Specific)
}

impl Net {
    /// `contact`: kullanıcının isteğe bağlı iletişim bilgisi; PaperMC isteklerde bunu bekler. Başka siteye gönderilmez.
    pub fn new(contact: &str) -> Self {
        let agent = Agent::config_builder()
            .tls_config(TlsConfig::builder().root_certs(roots()).build())
            .timeout_connect(Some(Duration::from_secs(20)))
            .timeout_recv_response(Some(Duration::from_secs(60)))
            .build()
            .new_agent();
        // satır sonu gibi karakterler isteği bozmasın
        let contact: String = contact.chars().filter(|c| c.is_ascii_graphic() || *c == ' ').collect();
        let contact = if contact.trim().is_empty() { "not set" } else { contact.trim() };
        let paper_agent = format!("Spypaper/{} (Minecraft server panel; contact: {contact})", crate::VERSION);
        let user_agent = format!("TyraelDiablo/Spypaper/{} (github.com/TyraelDiablo)", crate::VERSION);
        Self { agent, paper_agent, user_agent, mirror: None }
    }

    /// Testler için: `https://site/yol` yerine `{base}/site/yol` okunur.
    #[doc(hidden)]
    pub fn with_mirror(mut self, base: &str) -> Self {
        self.mirror = Some(base.to_owned());
        self
    }

    fn address(&self, url: &str) -> (String, &str) {
        let real = match &self.mirror {
            Some(base) => format!("{base}/{}", url.trim_start_matches("https://")),
            None => url.to_owned(),
        };
        let h = host(url);
        let paper = h == "papermc.io" || h.ends_with(".papermc.io");
        (real, if paper { &self.paper_agent } else { &self.user_agent })
    }

    fn open(&self, url: &str, limit: Duration) -> std::result::Result<http::Response<Body>, String> {
        let (real, agent) = self.address(url);
        let req = self.agent.get(&real).header("User-Agent", agent).header("Accept-Language", "en-US");
        req.config().timeout_global(Some(limit)).build().call().map_err(|e| reason(&e))
    }

    /// Küçük yanıt (en çok `TEXT_LIMIT`); hata, sitenin verdiği nedendir ("HTTP 404 Not Found").
    pub(crate) fn bytes(&self, url: &str, limit: Duration) -> std::result::Result<Vec<u8>, String> {
        self.open(url, limit).and_then(read_small)
    }

    pub(crate) fn post(&self, url: &str, body: &Value) -> std::result::Result<Vec<u8>, String> {
        let (real, agent) = self.address(url);
        let req = self.agent.post(&real).header("User-Agent", agent).header("Content-Type", "application/json");
        let req = req.config().timeout_global(Some(Duration::from_secs(60))).build();
        req.send(body.to_string()).map_err(|e| reason(&e)).and_then(read_small)
    }

    /// Yanıtın durum kodunu ve gövdesini verir; 4xx/5xx hata sayılmaz. `agent`: sitenin istediği tarayıcı kimliği.
    pub(crate) fn post_any(&self, url: &str, agent: &str, body: &Value) -> std::result::Result<(u16, Vec<u8>), String> {
        self.post_with(url, agent, None, body)
    }

    /// `auth`: Authorization başlığı.
    pub(crate) fn post_with(
        &self,
        url: &str,
        agent: &str,
        auth: Option<&str>,
        body: &Value,
    ) -> std::result::Result<(u16, Vec<u8>), String> {
        let (real, _) = self.address(url);
        let mut req = self.agent.post(&real).header("User-Agent", agent).header("Content-Type", "application/json");
        if let Some(a) = auth {
            req = req.header("Authorization", a);
        }
        let req = req.config().http_status_as_error(false).timeout_global(Some(Duration::from_secs(20))).build();
        let r = req.send(body.to_string()).map_err(|e| reason(&e))?;
        Ok((r.status().as_u16(), read_small(r)?))
    }

    /// Ek başlıkla (ör. API anahtarı) okur; durum kodunu da verir, 4xx/5xx hata sayılmaz.
    pub(crate) fn get_with(&self, url: &str, header: (&str, &str)) -> std::result::Result<(u16, Vec<u8>), String> {
        let (real, agent) = self.address(url);
        let req = self.agent.get(&real).header("User-Agent", agent).header(header.0, header.1);
        let req = req.config().http_status_as_error(false).timeout_global(Some(Duration::from_secs(30))).build();
        let r = req.call().map_err(|e| reason(&e))?;
        Ok((r.status().as_u16(), read_small(r)?))
    }

    /// Her türlü istek; 3xx, 4xx ve 5xx de yanıttır, yönlendirmeler izlenmez.
    pub(crate) fn send(
        &self,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: &[u8],
        limit: Duration,
    ) -> std::result::Result<(u16, http::HeaderMap, Vec<u8>), String> {
        let (real, agent) = self.address(url);
        let mut req = http::Request::builder().method(method).uri(&real).header("User-Agent", agent);
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        let req = req.body(body).map_err(|e| e.to_string())?;
        let config = self.agent.configure_request(req).http_status_as_error(false).max_redirects(0);
        let req = config.allow_non_standard_methods(true).timeout_global(Some(limit)).build();
        let r = self.agent.run(req).map_err(|e| reason(&e))?;
        Ok((r.status().as_u16(), r.headers().clone(), read_small(r)?))
    }

    pub fn text(&self, url: &str) -> Result<String> {
        let bytes = self.bytes(url, Duration::from_secs(60));
        bytes
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .map_err(|e| Error::new("{host} adresine bağlanılamadı: {e}").with("host", host(url)).with("e", e))
    }

    pub fn json(&self, url: &str) -> Result<Value> {
        serde_json::from_str(&self.text(url)?)
            .map_err(|e| Error::new("{host} beklenmeyen bir yanıt verdi: {e}").with("host", host(url)).with("e", e))
    }

    /// `dest`e indirir. Dosya tamamlanıp doğrulanana kadar `dest` değişmez (yanında `.part` olarak durur).
    /// `progress(alınan, toplam)` `false` dönerse iptal edilir; toplam bilinmiyorsa 0'dır.
    pub fn download(
        &self,
        url: &str,
        dest: &Path,
        check: &Check,
        progress: &mut dyn FnMut(u64, u64) -> bool,
    ) -> Result<()> {
        let mut part = dest.as_os_str().to_owned();
        part.push(".part");
        let part = Path::new(&part);
        let done = self
            .fetch(url, part, check, progress)
            .and_then(|()| fs::rename(part, dest).map_err(|e| Error::new("İndirme başarısız: {e}").with("e", e)));
        if done.is_err() {
            let _ = fs::remove_file(part);
        }
        done
    }

    fn fetch(&self, url: &str, to: &Path, check: &Check, progress: &mut dyn FnMut(u64, u64) -> bool) -> Result<()> {
        let fail = |e: String| Error::new("İndirme başarısız: {e}").with("e", e);
        let io = |e: std::io::Error| fail(e.to_string());
        let res = self.open(url, Duration::from_secs(2 * 3600)).map_err(fail)?;
        let total = res.body().content_length().unwrap_or(0);
        let mut body = res.into_body().into_reader();
        let mut out = fs::File::create(to).map_err(io)?;
        let mut hash = match check {
            Check::None => Hasher::None,
            Check::Sha1(_) => Hasher::Sha1(Sha1::new()),
            Check::Sha256(_) => Hasher::Sha256(Sha256::new()),
            Check::Sha512(_) => Hasher::Sha512(Sha512::new()),
        };
        let (mut buf, mut got) = (vec![0; 256 * 1024], 0u64);
        loop {
            let n = body.read(&mut buf).map_err(io)?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n]).map_err(io)?;
            match &mut hash {
                Hasher::None => {}
                Hasher::Sha1(h) => h.update(&buf[..n]),
                Hasher::Sha256(h) => h.update(&buf[..n]),
                Hasher::Sha512(h) => h.update(&buf[..n]),
            }
            got += n as u64;
            if !progress(got, total) {
                return Err(Error::new("İndirme iptal edildi."));
            }
        }
        // bağlantı yarıda koptuysa eksik dosya sağlam sayılmasın
        if got < total {
            return Err(fail(format!("incomplete download ({got}/{total})")));
        }
        out.sync_all().map_err(io)?;
        let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
        let (name, ok) = match (hash, check) {
            (Hasher::Sha1(h), Check::Sha1(want)) => ("SHA-1", hex(&h.finalize()) == *want),
            (Hasher::Sha256(h), Check::Sha256(want)) => ("SHA-256", hex(&h.finalize()) == *want),
            (Hasher::Sha512(h), Check::Sha512(want)) => ("SHA-512", hex(&h.finalize()) == *want),
            _ => ("", true),
        };
        if !ok {
            return Err(
                Error::new("Dosya doğrulanamadı ({algo} uyuşmuyor). Güncelleme iptal edildi.").with("algo", name)
            );
        }
        Ok(())
    }
}

fn read_small(mut r: http::Response<Body>) -> std::result::Result<Vec<u8>, String> {
    r.body_mut().with_config().limit(TEXT_LIMIT).read_to_vec().map_err(|e| reason(&e))
}

fn host(url: &str) -> &str {
    url.split("://").nth(1).unwrap_or(url).split('/').next().unwrap_or("")
}

fn reason(e: &ureq::Error) -> String {
    match e {
        ureq::Error::StatusCode(c) => {
            let text = http::StatusCode::from_u16(*c).ok().and_then(|s| s.canonical_reason()).unwrap_or("");
            format!("HTTP {c} {text}").trim_end().to_owned()
        }
        ureq::Error::Timeout(_) => "timeout".into(),
        e => e.to_string(),
    }
}
/// Bu bilgisayarın ağdaki adresleri: önce ev ağı, sonra Tailscale (100.64/10), sonra genel adres.
pub fn local_addresses() -> Vec<std::net::IpAddr> {
    use std::net::IpAddr;
    let all = sysinfo::Networks::new_with_refreshed_list();
    let rank = |ip: &IpAddr| match ip {
        IpAddr::V4(v) if v.is_loopback() || v.is_link_local() || v.is_unspecified() => None,
        IpAddr::V4(v) if v.octets()[0] == 100 && v.octets()[1] & 0xc0 == 64 => Some(1),
        IpAddr::V4(v) if v.is_private() => Some(if v.octets()[0] == 172 { 2 } else { 0 }), // 172 çoğunlukla Docker ve WSL
        IpAddr::V4(_) => Some(3),
        IpAddr::V6(_) => None,
    };
    let ips = all.values().flat_map(|n| n.ip_networks()).map(|n| n.addr);
    let mut out: Vec<(i32, IpAddr)> = ips.filter_map(|ip| Some((rank(&ip)?, ip))).collect();
    out.sort();
    out.dedup();
    out.into_iter().map(|x| x.1).collect()
}
