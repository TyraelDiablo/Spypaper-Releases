//! Spypaper'ın kendi güncellemesi (core/appupdate.py): GitHub Releases'taki son sürüm denetlenir; Windows'ta yeni exe
//! indirilip çalışanın yerine konur. Diğer sistemlerde yalnızca sürüm sayfası gösterilir.
use crate::error::{Error, Result};
use crate::net::{Check, Net};
use regex::Regex;
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

const API: &str = "https://api.github.com/repos/TyraelDiablo/Spypaper-Releases/releases/latest";
const PAGE: &str = "https://github.com/TyraelDiablo/Spypaper-Releases/releases/latest";

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub notes: String,
    pub page: String,
    /// Windows exe'si; yoksa boş.
    pub url: String,
    pub size: u64,
    #[serde(skip)]
    sha256: String,
}

/// "v2.10.1" -> 2.10.1; "3.0 Build 2" kararlı 3.0'dan, "3.1.0-dev.1" kararlı 3.1.0'dan eskidir.
fn key(v: &str) -> Vec<i64> {
    static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d+").unwrap());
    let low = v.to_lowercase();
    let cut = low.find(" build").or_else(|| low.find('-')).unwrap_or(low.len());
    let all = |s: &str| NUMBER.find_iter(s).filter_map(|m| m.as_str().parse().ok()).collect::<Vec<i64>>();
    let mut out = all(&low[..cut]);
    out.resize(out.len().max(4), 0);
    if cut < low.len() {
        out.push(-1);
        out.extend(all(&low[cut..]));
    }
    out
}

pub fn is_newer(remote: &str, local: &str) -> bool {
    let (mut a, mut b) = (key(remote), key(local));
    let n = a.len().max(b.len());
    a.resize(n, 0);
    b.resize(n, 0);
    a > b
}

pub fn check(net: &Net) -> Result<Release> {
    let v = net.json(API).map_err(|e| Error::new("Güncelleme denetlenemedi: {e}").with("e", e))?;
    let text = |v: &serde_json::Value| v.as_str().unwrap_or("").to_owned();
    let exe = v["assets"].as_array().into_iter().flatten().find(|a| text(&a["name"]).to_lowercase().ends_with(".exe"));
    let url = exe.map(|a| text(&a["browser_download_url"])).filter(|u| u.starts_with("https://github.com/"));
    let page = text(&v["html_url"]);
    Ok(Release {
        version: text(&v["tag_name"]).trim_start_matches(['v', 'V']).to_owned(),
        notes: text(&v["body"]).chars().take(4000).collect(),
        page: if page.starts_with("https://github.com/") { page } else { PAGE.to_owned() },
        url: url.unwrap_or_default(),
        size: exe.and_then(|a| a["size"].as_u64()).unwrap_or(0),
        sha256: exe
            .map(|a| text(&a["digest"]))
            .and_then(|d| d.strip_prefix("sha256:").map(str::to_owned))
            .unwrap_or_default(),
    })
}

fn beside(exe: &Path, ext: &str) -> PathBuf {
    let mut p = exe.as_os_str().to_owned();
    p.push(ext);
    p.into()
}

/// Yeni exe'yi indirir, doğrular ve çalışanın yerine koyar. Windows çalışan exe'yi sildirmez ama yeniden adlandırtır.
pub fn install(net: &Net, r: &Release, exe: &Path, progress: &mut dyn FnMut(u64, u64) -> bool) -> Result<()> {
    if r.url.is_empty() {
        return Err(Error::new("Bu sürümde indirilecek exe yok."));
    }
    if r.sha256.is_empty() {
        return Err(
            Error::new("Dosya doğrulanamadı ({algo} uyuşmuyor). Güncelleme iptal edildi.").with("algo", "SHA-256")
        );
    }
    let (new, old) = (beside(exe, ".new"), beside(exe, ".old"));
    net.download(&r.url, &new, &Check::sha256(&r.sha256), progress)?;
    let fail = |e: std::io::Error| Error::new("İşlem başarısız: {e}").with("e", e);
    if !fs::read(&new).map_err(fail)?.starts_with(b"MZ") {
        let _ = fs::remove_file(&new);
        return Err(Error::new("İndirilen dosya geçerli bir program değil."));
    }
    let _ = fs::remove_file(&old);
    fs::rename(exe, &old).map_err(fail)?;
    fs::rename(&new, exe).map_err(|e| {
        let _ = fs::rename(&old, exe);
        fail(e)
    })
}

/// Önceki güncellemeden kalanlar.
pub fn cleanup(exe: &Path) {
    for ext in [".old", ".new"] {
        let _ = fs::remove_file(beside(exe, ext));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_ordered() {
        for (a, b) in [
            ("3.1", "3.0.2"),
            ("v3.10", "3.9"),
            ("3.0", "3.0 Build 2"),
            ("3.0 Build 2", "3.0 Build 1"),
            ("3.1.0", "3.1.0-dev.1"),
            ("3.0 Build 1", "2.9"),
            ("3.1.0-dev.1", "3.0.1"),
        ] {
            assert!(is_newer(a, b) && !is_newer(b, a), "{a} > {b}");
        }
        assert!(!is_newer("3.0", "3.0.0"));
    }
}
