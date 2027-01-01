//! BlueMap: algılama, Modrinth'ten kurulum ve ayarları (core/bluemap.py). Sunucu yazılımına göre eklenti ya da moddur;
//! ayarları `plugins/BlueMap` ya da `config/bluemap` klasöründedir. Dokuları Mojang'dan indirmesi için `core.conf`taki
//! izin yalnızca kullanıcı onaylayınca açılır.
use crate::error::{Error, Result};
use crate::modrinth::{self, Version};
use crate::net::Net;
use crate::util::{read_text, write_atomic};
use regex::Regex;
use serde::Serialize;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

pub const PORT: u16 = 8100;
const PROJECT: &str = "bluemap";

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Status {
    pub installed: bool,
    /// Ayar dosyaları oluşmuş mu (ilk açılışta oluşur)?
    pub configured: bool,
    pub accepted: bool,
    pub port: u16,
    pub web: bool,
}

pub fn folder(server: &Path, modded: bool) -> PathBuf {
    server.join(if modded { "mods" } else { "plugins" })
}

pub fn config_dir(server: &Path) -> Option<PathBuf> {
    [server.join("plugins").join("BlueMap"), server.join("config").join("bluemap")].into_iter().find(|d| d.is_dir())
}

/// HOCON'daki basit `anahtar: değer`; yorum satırları atlanır.
pub(crate) fn conf_value(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|l| {
        let v = l.trim().strip_prefix(key)?.trim_start().strip_prefix([':', '='])?.trim();
        let v = match v.strip_prefix('"') {
            Some(q) => q.split('"').next()?,
            None => v.split(['#', ' ', '\t']).next()?,
        };
        (!v.is_empty()).then(|| v.to_owned())
    })
}

pub fn status(server: &Path, modded: bool) -> Status {
    let installed = std::fs::read_dir(folder(server, modded)).into_iter().flatten().flatten().any(|e| {
        let n = e.file_name().to_string_lossy().to_lowercase();
        n.starts_with("bluemap") && n.ends_with(".jar")
    });
    let cfg = config_dir(server);
    let value = |file: &str, key: &str| conf_value(&read_text(&cfg.as_ref()?.join(file)).ok()?, key);
    Status {
        installed,
        configured: cfg.as_ref().is_some_and(|c| c.join("core.conf").is_file()),
        accepted: value("core.conf", "accept-download").is_some_and(|v| v.eq_ignore_ascii_case("true")),
        port: value("webserver.conf", "port").and_then(|p| p.parse().ok()).unwrap_or(PORT),
        web: value("webserver.conf", "enabled").is_none_or(|v| v.eq_ignore_ascii_case("true")),
    }
}

/// Anahtarın değerini değiştirir; satır yorumdaysa açar, yoksa ekler.
pub(crate) fn set_value(file: &Path, key: &str, value: &str) -> Result<()> {
    let fail = |e: std::io::Error| Error::new("İşlem başarısız: {e}").with("e", e);
    let text = read_text(file).map_err(fail)?;
    let line = Regex::new(&format!(r"(?m)^[ \t]*{}\s*[:=].*$", regex::escape(key))).unwrap();
    let off = Regex::new(&format!(r"(?m)^[ \t]*#[ \t]*{}\s*[:=].*$", regex::escape(key))).unwrap();
    let new = format!("{key}: {value}");
    let text = match line.find(&text).or_else(|| off.find(&text)) {
        Some(m) => format!("{}{new}{}", &text[..m.start()], &text[m.end()..]),
        None => format!("{}\n{new}\n", text.trim_end()),
    };
    write_atomic(file, text.as_bytes()).map_err(fail)
}

pub fn accept_download(server: &Path) -> Result<()> {
    let file = config_dir(server).map(|d| d.join("core.conf")).filter(|f| f.is_file());
    set_value(
        &file.ok_or_else(|| Error::new("BlueMap ayar dosyası (core.conf) güncellenemedi."))?,
        "accept-download",
        "true",
    )
}

/// Bu sunucuya uyan en yeni sürüm ve Minecraft sürümüne tam uyup uymadığı.
pub fn find(net: &Net, loaders: &[String], mc: &str) -> Result<(Version, bool)> {
    let exact = if mc.is_empty() { Vec::new() } else { modrinth::versions(net, PROJECT, loaders, mc)? };
    if let Some(v) = exact.into_iter().next() {
        return Ok((v, true));
    }
    let any = modrinth::versions(net, PROJECT, loaders, "")?.into_iter().next();
    any.map(|v| (v, false)).ok_or_else(|| Error::new("Modrinth'te uygun BlueMap sürümü bulunamadı."))
}

/// Konsola göre BlueMap'in durumu: yükleniyor (`true`), bitti (`false`) ya da henüz iz yok. Yüklenirken gelen
/// `bluemap reload` ilk yüklemeyi yarıda keser ve harita hiç açılmaz.
pub fn loading(console: &[String]) -> Option<bool> {
    static END: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?i)(?:BlueMap|\[BlueMap\]) (?:re)?loaded!|Failed to (?:re)?load bluemap|error (?:re)?loading BlueMap|simply reload the plugin using|BlueMap unloaded!",
        )
        .unwrap()
    });
    static START: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(?:Rel|L)oading BlueMap\.\.\.|\[BlueMap\] Loading\.\.\.|Enabling BlueMap v").unwrap()
    });
    console.iter().rev().find_map(|l| if END.is_match(l) { Some(false) } else { START.is_match(l).then_some(true) })
}

/// Harita adresinden yanıt geliyor mu? Yerel adreste sistem vekili kullanılmaz; https'te bağlantı yeter.
pub fn reachable(url: &str) -> bool {
    let wait = Duration::from_secs(2);
    let (plain, rest) = match url.strip_prefix("http://") {
        Some(r) => (true, r),
        None => (false, url.strip_prefix("https://").unwrap_or(url)),
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let has_port = host.rsplit_once(':').is_some_and(|(_, p)| p.parse::<u16>().is_ok());
    let addr = if has_port { host.to_owned() } else { format!("{host}:{}", if plain { 80 } else { 443 }) };
    let Ok(all) = addr.to_socket_addrs() else { return false };
    for a in all {
        let Ok(mut s) = TcpStream::connect_timeout(&a, wait) else { continue };
        if !plain {
            return true;
        }
        let _ = s.set_read_timeout(Some(wait));
        let mut head = [0; 12];
        let ok = write!(s, "GET / HTTP/1.0\r\nHost: {host}\r\n\r\n").is_ok() && s.read_exact(&mut head).is_ok();
        if ok && head.starts_with(b"HTTP/") && head[9] != b'5' {
            return true;
        }
    }
    false
}
