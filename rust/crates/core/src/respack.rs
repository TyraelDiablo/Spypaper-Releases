//! Sunucunun kaynak paketi ayarı (`server.properties`): oyuncular girerken indirmeleri istenen paket.
use crate::error::{Error, Result};
use crate::net::Net;
use crate::packhost::uuid5;
use crate::properties::Properties;
use sha1::{Digest, Sha1};

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct Current {
    pub url: String,
    pub sha1: String,
    pub required: bool,
}

pub fn current(p: &Properties) -> Current {
    let get = |k: &str| p.get(k).unwrap_or_default();
    Current {
        url: get("resource-pack").replace("\\:", ":").replace("\\=", "="),
        sha1: get("resource-pack-sha1"),
        required: get("require-resource-pack").eq_ignore_ascii_case("true"),
    }
}

pub(crate) fn valid_url(url: &str) -> Result<()> {
    let web = url.starts_with("https://") || url.starts_with("http://");
    if !web || url.contains(|c: char| c.is_whitespace() || c.is_control()) {
        return Err(Error::new("Geçersiz adres."));
    }
    Ok(())
}

pub fn set(p: &Properties, url: &str, sha1: &str, required: bool) -> Result<()> {
    valid_url(url)?;
    if !sha1.is_empty() && !(sha1.len() == 40 && sha1.bytes().all(|b| b.is_ascii_hexdigit())) {
        return Err(Error::new("SHA-1 40 karakterlik bir onaltılık değer olmalı."));
    }
    p.save(&[
        ("resource-pack", url),
        ("resource-pack-sha1", &sha1.to_lowercase()),
        ("require-resource-pack", if required { "true" } else { "false" }),
        ("resource-pack-id", &uuid5(&format!("{url}{sha1}"))),
    ])
}

pub fn clear(p: &Properties) -> Result<()> {
    p.save(&[
        ("resource-pack", ""),
        ("resource-pack-sha1", ""),
        ("require-resource-pack", "false"),
        ("resource-pack-id", ""),
        ("resource-pack-prompt", ""),
    ])
}

/// Adresteki dosyanın SHA-1 özeti; dosya geçici bir yere iner ve silinir.
pub fn sha1_of(net: &Net, url: &str, progress: &mut dyn FnMut(u64, u64) -> bool) -> Result<String> {
    valid_url(url)?;
    let id: u64 = u64::from_le_bytes(crate::random_bytes());
    let tmp = std::env::temp_dir().join(format!("spypaper-{id:x}.zip"));
    let done = net.download(url, &tmp, &crate::net::Check::None, progress);
    let data = done.and_then(|()| std::fs::read(&tmp).map_err(crate::content::fail));
    let _ = std::fs::remove_file(&tmp);
    Ok(Sha1::digest(data?).iter().map(|b| format!("{b:02x}")).collect())
}
