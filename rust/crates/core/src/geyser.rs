//! GeyserMC + Floodgate (core/geyser.py): Bedrock oyuncuları Java sunucusuna girebilsin. Dosyalar resmî siteden
//! (download.geysermc.org), Floodgate'in mod sürümleri Modrinth'ten indirilir; Spypaper'a gömülmez.
use crate::configs;
use crate::modrinth;
use crate::net::{Check, Net};
use crate::properties::Properties;
use crate::software::Kind;
use crate::{Error, Result};
use regex::Regex;
use serde::Serialize;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

pub const PORT: u16 = 19132;

pub struct Platform {
    /// Geyser'ın ve Floodgate'in indirme platformu; Floodgate Modrinth'tense `None`.
    geyser: &'static str,
    floodgate: Option<&'static str>,
    pub folder: &'static str,
    geyser_dir: &'static str,
    floodgate_dir: &'static str,
}

/// Yazılım desteklenmiyorsa `None`.
pub fn platform(kind: Kind) -> Option<Platform> {
    let p = |geyser, floodgate, folder, geyser_dir, floodgate_dir| {
        Some(Platform { geyser, floodgate, folder, geyser_dir, floodgate_dir })
    };
    match kind {
        Kind::Paper | Kind::Purpur | Kind::Folia => {
            p("spigot", Some("spigot"), "plugins", "plugins/Geyser-Spigot", "plugins/floodgate")
        }
        // klasörün adı Velocity'de küçük harfle "geyser"dir
        Kind::Velocity => p("velocity", Some("velocity"), "plugins", "plugins/geyser", "plugins/floodgate"),
        Kind::Fabric => p("fabric", None, "mods", "config/Geyser-Fabric", "config/floodgate"),
        Kind::NeoForge => p("neoforge", None, "mods", "config/Geyser-NeoForge", "config/floodgate"),
        _ => None,
    }
}

fn find(folder: &Path, prefix: &str) -> Option<String> {
    let mut all: Vec<String> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.to_lowercase().starts_with(prefix) && n.to_lowercase().ends_with(".jar"))
        .collect();
    all.sort();
    all.pop()
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Status {
    pub geyser: Option<String>,
    pub floodgate: Option<String>,
    /// Ayar dosyaları ilk açılıştan sonra oluşur.
    pub config: bool,
    pub floodgate_config: bool,
    pub port: u16,
    pub auth: String,
    pub motd1: String,
    pub motd2: String,
    pub prefix: String,
}

pub fn status(server: &Path, p: &Platform) -> Status {
    let folder = server.join(p.folder);
    let (g, f) = (config_text(server, p.geyser_dir), config_text(server, p.floodgate_dir));
    let get = |text: &Option<String>, keys: &[&str]| {
        let t = text.as_deref().unwrap_or("");
        keys.iter().find_map(|k| yaml_get(t, k)).unwrap_or_default()
    };
    Status {
        geyser: find(&folder, "geyser"),
        floodgate: find(&folder, "floodgate"),
        port: port_of(&get(&g, &["bedrock.port"])),
        auth: get(&g, AUTH),
        motd1: get(&g, MOTD1),
        motd2: get(&g, MOTD2),
        prefix: get(&f, &["username-prefix"]),
        config: g.is_some(),
        floodgate_config: f.is_some(),
    }
}

/// Ayar "clone-remote-port" gibi bir sözcükse ya da yoksa varsayılan.
fn port_of(text: &str) -> u16 {
    text.parse().unwrap_or(PORT)
}

const AUTH: &[&str] = &["java.auth-type", "remote.auth-type"];
const MOTD1: &[&str] = &["bedrock.motd1", "motd.primary-motd"];
const MOTD2: &[&str] = &["bedrock.motd2", "motd.secondary-motd"];

fn config_text(server: &Path, dir: &str) -> Option<String> {
    configs::read(server, &format!("{dir}/config.yml")).ok().map(|f| f.text)
}

// ------------------------------------------------------------------ kurulum
const API: &str = "https://download.geysermc.org/v2/projects";

/// Kurar ya da günceller; yeni dosyaların adları (boşsa zaten güncel).
pub fn install(
    net: &Net,
    server: &Path,
    kind: Kind,
    mc: &str,
    progress: &mut dyn FnMut(u64, u64) -> bool,
) -> Result<Vec<String>> {
    let p = platform(kind).ok_or_else(|| Error::new("Bu sunucu yazılımı Geyser'ı desteklemiyor."))?;
    let folder = server.join(p.folder);
    fs::create_dir_all(&folder).map_err(|e| Error::new("İndirme başarısız: {e}").with("e", e))?;
    let mut done = Vec::new();
    for (project, platform) in [("geyser", Some(p.geyser)), ("floodgate", p.floodgate)] {
        let old = find(&folder, project);
        let name = match platform {
            Some(platform) => {
                let info = net.json(&format!("{API}/{project}/versions/latest/builds/latest"))?;
                let d = &info["downloads"][platform];
                if !d.is_object() {
                    let e = Error::new("{project} için {platform} sürümü bulunamadı.");
                    return Err(e.with("project", project).with("platform", platform));
                }
                let version = info["version"].as_str().unwrap_or("").replace(['/', '\\'], "");
                let build = info["build"].as_u64().unwrap_or(0);
                let cap = |s: &str| s[..1].to_uppercase() + &s[1..];
                let name = format!("{}-{}-{version}-b{build}.jar", cap(project), cap(platform));
                if old.as_ref() == Some(&name) {
                    continue;
                }
                let url = format!("{API}/{project}/versions/{version}/builds/{build}/downloads/{platform}");
                net.download(&url, &folder.join(&name), &Check::sha256(text(&d["sha256"])), progress)?;
                name
            }
            None => {
                let loader = [kind.key().to_owned()];
                let mut all = modrinth::versions(net, project, &loader, mc)?;
                if all.is_empty() {
                    all = modrinth::versions(net, project, &loader, "")?;
                }
                let Some(v) = all.first() else {
                    return Err(Error::new("Modrinth'te bu sürüm için Floodgate bulunamadı."));
                };
                if old.as_ref() == Some(&v.file) {
                    continue;
                }
                modrinth::install(net, &folder, v, &loader, mc, progress)?;
                v.file.clone()
            }
        };
        if let Some(o) = old.filter(|o| *o != name) {
            let _ = fs::remove_file(folder.join(o)); // Modrinth kurulumu eskisini zaten kaldırmış olabilir
        }
        done.push(name);
    }
    Ok(done)
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

/// Jar'ları siler; ayar klasörleri kalır.
pub fn uninstall(server: &Path, p: &Platform) -> Result<()> {
    let folder = server.join(p.folder);
    for prefix in ["geyser", "floodgate"] {
        if let Some(f) = find(&folder, prefix) {
            fs::remove_file(folder.join(f)).map_err(|e| Error::new("Silinemedi: {error}").with("error", e))?;
        }
    }
    Ok(())
}

// ------------------------------------------------------------------ ayarlar
#[derive(Debug, Clone)]
pub struct Options {
    pub port: u16,
    pub auth: String,
    pub motd1: String,
    pub motd2: String,
    pub prefix: String,
    /// Geyser'ın konsol dili ("tr_tr"); "system" bilgisayarınkidir.
    pub locale: String,
}

/// Ayar dosyalarını değiştirir; eski hâlleri yedeklenir. Değişen bir şey yoksa `false`.
pub fn save(server: &Path, p: &Platform, o: &Options) -> Result<bool> {
    let port = o.port.to_string();
    let second = o.port.saturating_add(1).to_string();
    let geyser: [(&[&str], &str); 7] = [
        (&["bedrock.port"], &port),
        (AUTH, &o.auth),
        (MOTD1, &o.motd1),
        (MOTD2, &o.motd2),
        (&["default-locale"], &o.locale),
        // 2.12'nin varsayılanı yalnızca NetherNet; elle eklenen sunucular (IP + port) RakNet ister. İkisi birden açılır,
        // NetherNet bir üstteki portu kullanır
        (&["bedrock.transport"], "both"),
        (&["bedrock.webrtc-port"], &second),
    ];
    let floodgate: [(&[&str], &str); 2] = [(&["username-prefix"], &o.prefix), (&["default-locale"], &o.locale)];
    let mut changed = false;
    for (dir, values) in [(p.geyser_dir, &geyser[..]), (p.floodgate_dir, &floodgate[..])] {
        let Some(old) = config_text(server, dir) else { continue };
        let mut new = old.clone();
        for (keys, v) in values {
            if let Some(k) = keys.iter().find(|k| yaml_get(&new, k).is_some()) {
                new = yaml_set(&new, k, v);
            }
        }
        if new != old {
            configs::save(server, &format!("{dir}/config.yml"), &new, "")?;
            changed = true;
        }
    }
    Ok(changed)
}

/// Proxy'deki Floodgate anahtarını arka sunuculara kopyalar; yoksa Bedrock oyuncuları oralara giremez.
pub fn share_key(proxy: &Path, servers: &[PathBuf]) -> Result<()> {
    let key = proxy.join("plugins/floodgate/key.pem");
    if !key.is_file() {
        return Err(Error::new("Velocity'de Floodgate anahtarı henüz yok; proxy'yi bir kez başlat."));
    }
    for s in servers {
        let dir = s.join("plugins/floodgate");
        fs::create_dir_all(&dir)
            .and_then(|()| fs::copy(&key, dir.join("key.pem")))
            .map_err(|e| Error::new("Kaydedilemedi: {e}").with("e", e))?;
    }
    Ok(())
}

/// Oyuncuların bağlanacağı portlar (Java TCP, Bedrock UDP). Bedrock: BDS ya da Geyser kuruluysa.
pub fn ports(server: &Path, kind: Kind) -> (Option<u16>, Option<u16>) {
    let own = Properties::new(server).get("server-port").and_then(|p| p.trim().parse().ok());
    if kind.is_bedrock() {
        return (None, Some(own.unwrap_or(PORT)));
    }
    let bedrock = platform(kind).map(|p| status(server, &p)).filter(|s| s.geyser.is_some()).map(|s| s.port);
    let java = match kind {
        Kind::Velocity => {
            let bind = crate::velocity::load(server).map(|c| c.bind).unwrap_or_default();
            bind.rsplit(':').next().and_then(|p| p.parse().ok()).unwrap_or(25577)
        }
        _ => own.unwrap_or(25565),
    };
    (Some(java), bedrock)
}

// ------------------------------------------------------------------ YAML'da tek bir değer
static LINE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"^(\s*)([A-Za-z0-9_-]+)\s*:[ \t]*("(?:[^"\\]|\\.)*"|'(?:[^']|'')*'|.*?)(\s+#.*|\s*)$"#).unwrap()
});

/// "a.b.c" değerinin satırı ve değerin yeri. Yalnızca iç içe eşlemeler; listeler ve çok satırlı metinler aranmaz.
fn yaml_find(text: &str, path: &str) -> Option<std::ops::Range<usize>> {
    let want: Vec<&str> = path.split('.').collect();
    let (mut open, mut at): (Vec<usize>, usize) = (Vec::new(), 0);
    for line in text.split_inclusive('\n') {
        let start = at;
        at += line.len();
        let body = line.trim_end_matches(['\n', '\r']);
        if body.trim_start().starts_with('#') {
            continue;
        }
        let Some(c) = LINE.captures(body) else { continue };
        let indent = c[1].len();
        while open.last().is_some_and(|o| indent <= *o) {
            open.pop();
        }
        // üst bölümlerin hepsi bulunduysa ve satır onların doğrudan altındaysa
        if want.get(open.len()) == Some(&&c[2]) && (!open.is_empty() || indent == 0) {
            if open.len() == want.len() - 1 {
                let v = c.get(3).unwrap();
                return Some(start + v.start()..start + v.end());
            }
            open.push(indent);
        }
    }
    None
}

fn yaml_get(text: &str, path: &str) -> Option<String> {
    let v = &text[yaml_find(text, path)?];
    Some(if let Some(s) = v.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
        s.replace("''", "'")
    } else if v.len() > 1 && v.starts_with('"') {
        serde_json::from_str(v).unwrap_or_else(|_| v.trim_matches('"').to_owned())
    } else {
        v.to_owned()
    })
}

fn yaml_set(text: &str, path: &str, value: &str) -> String {
    static PLAIN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9_./-]*$").unwrap());
    if yaml_get(text, path).as_deref() == Some(value) {
        return text.to_owned();
    }
    let Some(at) = yaml_find(text, path) else { return text.to_owned() };
    let new = match text[at.clone()].chars().next() {
        Some('\'') => format!("'{}'", value.replace('\'', "''")),
        Some('"') => Value::from(value).to_string(),
        _ if PLAIN.is_match(value) => value.to_owned(),
        // "a: b", "#", boş… tırnaksız yazılamaz
        _ => Value::from(value).to_string(),
    };
    let gap = if text[..at.start].ends_with(':') { " " } else { "" };
    format!("{}{gap}{new}{}", &text[..at.start], &text[at.end..])
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONFIG: &str = "# port: 1\nbedrock:\n    # yorum\n    address: 0.0.0.0\n    port: 19132 # UDP\n    motd1: \"Geyser\"\n    motd2: 'It''s'\n    empty:\n    clone-remote-port: false\njava:\n    address: auto\n    port: 25565\n    auth-type: online\nport: 7\n";

    #[test]
    fn single_values_are_read_and_changed_in_place() {
        for (k, v) in [
            ("bedrock.port", Some("19132")),
            ("java.port", Some("25565")),
            ("port", Some("7")),
            ("bedrock.motd1", Some("Geyser")),
            ("bedrock.motd2", Some("It's")),
            ("bedrock.empty", Some("")),
            ("bedrock.auth-type", None),
            ("yok", None),
        ] {
            assert_eq!(yaml_get(CONFIG, k).as_deref(), v, "{k}");
        }
        let mut t = CONFIG.to_owned();
        let new = [
            ("java.port", "1"),
            ("bedrock.motd1", "A \"b\": #c"),
            ("bedrock.motd2", "d'e"),
            ("bedrock.empty", "a: b"),
            ("java.auth-type", "floodgate"),
            ("yok", "x"),
        ];
        for (k, v) in new {
            t = yaml_set(&t, k, v);
        }
        for (k, v) in &new[..5] {
            assert_eq!(yaml_get(&t, k).as_deref(), Some(*v), "{k}\n{t}");
        }
        assert!(configs::validate(configs::Kind::Yaml, &t).is_none(), "{t}");
        assert!(t.contains("port: 19132 # UDP\n") && t.contains("# yorum\n") && t.ends_with("port: 7\n"));
    }

    #[test]
    fn settings_and_ports_follow_the_files() {
        let d = tempfile::tempdir().unwrap();
        let p = platform(Kind::Paper).unwrap();
        assert!(platform(Kind::Vanilla).is_none());
        fs::create_dir_all(d.path().join("plugins/Geyser-Spigot")).unwrap();
        fs::write(d.path().join("server.properties"), "server-port=25570\n").unwrap();
        assert_eq!(ports(d.path(), Kind::Paper), (Some(25570), None));
        fs::write(d.path().join("plugins/Geyser-Spigot-2.9-b1.jar"), "").unwrap();
        fs::write(d.path().join("plugins/Geyser-Spigot/config.yml"), CONFIG).unwrap();
        let o = |port| Options {
            port,
            auth: "floodgate".into(),
            motd1: "Ağım".into(),
            motd2: String::new(),
            prefix: ".".into(),
            locale: "tr_tr".into(),
        };
        assert!(save(d.path(), &p, &o(19140)).unwrap() && !save(d.path(), &p, &o(19140)).unwrap());
        let s = status(d.path(), &p);
        assert_eq!((s.port, s.auth.as_str(), s.motd1.as_str(), s.motd2.as_str()), (19140, "floodgate", "Ağım", ""));
        assert!(s.config && !s.floodgate_config && s.floodgate.is_none());
        assert_eq!(ports(d.path(), Kind::Paper), (Some(25570), Some(19140)));
        uninstall(d.path(), &p).unwrap();
        assert!(status(d.path(), &p).geyser.is_none());
        assert!(share_key(d.path(), &[]).is_err());
    }
}
