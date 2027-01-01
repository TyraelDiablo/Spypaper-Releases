//! Bedrock Dedicated Server: tanıma, indirme ve güncelleme (core/bedrock.py).
use crate::error::{Error, Result};
use crate::net::{Check, Net};
use crate::properties::Properties;
use crate::software::{Build, Kind};
use crate::util::{read_text, write_atomic};
use regex::Regex;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::sync::LazyLock;

const META: &str = ".spypaper-bedrock.json";
const LINKS_API: &str = "https://net-secondary.web.minecraft-services.net/api/v1.0/download/links";
const DOWNLOAD_PAGE: &str = "https://www.minecraft.net/en-us/download/server/bedrock";
/// Güncellemede korunan ayar dosyaları; `worlds/` de korunur.
const KEEP: [&str; 4] = ["server.properties", "allowlist.json", "whitelist.json", "permissions.json"];

pub fn exe_name() -> &'static str {
    if cfg!(windows) {
        "bedrock_server.exe"
    } else {
        "bedrock_server"
    }
}

pub fn is_bedrock(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && ["bedrock_server.exe", "bedrock_server", META].iter().any(|f| path.join(f).is_file())
}

fn meta(path: &Path) -> Value {
    read_text(&path.join(META)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null)
}

pub fn is_preview(path: &Path) -> bool {
    meta(path)["preview"].as_bool().unwrap_or(false)
}

pub fn installed_version(path: &Path) -> String {
    meta(path)["version"].as_str().unwrap_or_default().to_owned()
}

/// `worlds/` altındaki dünya klasörünün adı.
pub fn level_name(path: &Path) -> Result<String> {
    Properties::new(path).folder_setting("level-name", "Bedrock level")
}

/// En yeni sürüm. Mojang yalnızca sonuncuyu yayınlar; sürüm seçilemez.
pub fn latest(net: &Net, preview: bool) -> Result<Build> {
    static FILE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"/(bedrock-server-([\d.]+)\.zip)$").unwrap());
    let url = from_api(net, preview).or_else(|| from_page(net, preview));
    let found = url.as_deref().and_then(|u| FILE.captures(u));
    let c = found.ok_or_else(|| {
        Error::new("Bedrock sunucusunun indirme bağlantısı bulunamadı. İnternet bağlantını kontrol et.")
    })?;
    Ok(Build {
        kind: if preview { Kind::BedrockPreview } else { Kind::Bedrock },
        version: c[2].to_owned(),
        label: c[2].to_owned(),
        url: url.clone().unwrap_or_default(),
        file: c[1].to_owned(),
        check: Check::None,
        size: 0,
        beta: preview,
    })
}

fn from_api(net: &Net, preview: bool) -> Option<String> {
    let want = format!(
        "serverBedrock{}{}",
        if preview { "Preview" } else { "" },
        if cfg!(windows) { "Windows" } else { "Linux" }
    );
    let v = net.json(LINKS_API).ok()?;
    let link = v["result"]["links"].as_array()?.iter().find(|l| l["downloadType"] == want.as_str())?;
    link["downloadUrl"].as_str().filter(|u| u.starts_with("https://")).map(str::to_owned)
}

/// Yedek yol: indirme sayfasındaki bağlantı.
fn from_page(net: &Net, preview: bool) -> Option<String> {
    let dir = if cfg!(windows) { "bin-win" } else { "bin-linux" };
    let dir = if preview { format!("{dir}-preview") } else { dir.to_owned() };
    let html = net.text(DOWNLOAD_PAGE).ok()?;
    let r = Regex::new(&format!(r#"https://[^"'\s]+/{dir}/bedrock-server-[\d.]+\.zip"#)).unwrap();
    r.find(&html).map(|m| m.as_str().to_owned())
}

/// Zip'i indirip açar; dünyalar ve ayar dosyaları korunur. Başlatılacak dosyanın adını döndürür.
pub(crate) fn install(net: &Net, b: &Build, path: &Path, progress: &mut dyn FnMut(u64, u64) -> bool) -> Result<String> {
    let zip = path.join(&b.file);
    net.download(&b.url, &zip, &b.check, progress)?;
    let done = unpack(&zip, path);
    let _ = fs::remove_file(&zip);
    let meta = json!({"version": b.version, "preview": b.kind == Kind::BedrockPreview, "builtin": done?});
    write_atomic(&path.join(META), meta.to_string().as_bytes())
        .map_err(|e| Error::new("İndirme başarısız: {e}").with("e", e))?;
    Ok(exe_name().into())
}

/// Mojang'ın kendi paketlerinin adlarını döndürür ("behavior_packs/vanilla"); panel onları silinebilir göstermez.
fn unpack(zip: &Path, path: &Path) -> Result<BTreeSet<String>> {
    let broken = |_| Error::new("İndirilen Bedrock dosyası bozuk.");
    let io = |e: std::io::Error| Error::new("İndirme başarısız: {e}").with("e", e);
    let mut z = zip::ZipArchive::new(fs::File::open(zip).map_err(io)?).map_err(broken)?;
    let mut builtin = BTreeSet::new();
    for i in 0..z.len() {
        let mut f = z.by_index(i).map_err(broken)?;
        let Some(rel) = f.enclosed_name() else { continue }; // klasör dışına yazma girişimi
        let parts: Vec<String> = rel.iter().map(|p| p.to_string_lossy().into_owned()).collect();
        if parts.len() > 2 && ["behavior_packs", "resource_packs"].contains(&parts[0].as_str()) {
            builtin.insert(format!("{}/{}", parts[0], parts[1]));
        }
        let to = path.join(&rel);
        let keep = parts.len() == 1 && KEEP.contains(&parts[0].as_str()) && to.is_file();
        if keep || parts.first().is_none_or(|p| p == "worlds") {
            continue;
        }
        if f.is_dir() {
            fs::create_dir_all(&to).map_err(io)?;
            continue;
        }
        fs::create_dir_all(to.parent().unwrap_or(path)).map_err(io)?;
        std::io::copy(&mut f, &mut fs::File::create(&to).map_err(io)?).map_err(io)?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let exe = path.join(exe_name());
        if exe.is_file() {
            fs::set_permissions(&exe, fs::Permissions::from_mode(0o755)).map_err(io)?;
        }
    }
    Ok(builtin)
}
