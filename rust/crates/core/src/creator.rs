//! Sıfırdan sunucu oluşturma: klasör, sunucu yazılımı, server.properties ve (kullanıcı kabul ettiyse) eula.txt.
use crate::net::Net;
use crate::software::{self, Kind, Latest};
use crate::util::write_atomic;
use crate::{maps, velocity, Error, Result};
use chrono::Local;
use std::fs;
use std::path::Path;

pub const GAMEMODES: [&str; 3] = ["survival", "creative", "adventure"];
pub const DIFFICULTIES: [&str; 4] = ["peaceful", "easy", "normal", "hard"];
/// (server.properties değeri, görünen ad)
pub const LEVEL_TYPES: [(&str, &str); 4] = [
    ("minecraft:normal", "Normal"),
    ("minecraft:flat", "Düz"),
    ("minecraft:large_biomes", "Geniş biyomlar"),
    ("minecraft:amplified", "Büyütülmüş (Amplified)"),
];

#[derive(Debug, Clone)]
pub struct Options {
    pub kind: Kind,
    pub version: String,
    /// Kararlı Paper yoksa deneyseli kur; kullanıcı açıkça seçer.
    pub experimental: bool,
    pub motd: String,
    pub port: u16,
    pub max_players: u32,
    pub gamemode: String,
    pub difficulty: String,
    pub online_mode: bool,
    pub whitelist: bool,
    /// Kullanıcı Minecraft EULA'sını açıkça kabul etti mi? Edilmediyse eula.txt yazılmaz.
    pub eula: bool,
    pub seed: String,
    pub level_type: String,
    pub structures: bool,
    /// Boş dünya yerine kurulacak harita ve içindeki yazıların dili.
    pub map: Option<(maps::Source, String)>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Created {
    /// Başlatılacak dosya (`jar_name`).
    Start(String),
    /// Klasöre dokunulmadı: yalnızca deneysel sürüm var, `experimental` ile yeniden denenir.
    OnlyExperimental(Error),
}

fn is_empty(path: &Path) -> bool {
    fs::read_dir(path).is_ok_and(|mut d| d.next().is_none())
}

/// Değerdeki satır sonu dosyaya yeni bir ayar satırı sokamasın.
fn one_line(s: &str) -> String {
    s.replace(['\r', '\n'], " ").trim().to_owned()
}

fn check(o: &Options) -> Result<()> {
    let ok = GAMEMODES.contains(&o.gamemode.as_str())
        && DIFFICULTIES.contains(&o.difficulty.as_str())
        && LEVEL_TYPES.iter().any(|(k, _)| *k == o.level_type)
        && o.port >= 1024
        && (1..=1000).contains(&o.max_players);
    if !ok {
        return Err(Error::new("Geçersiz değer."));
    }
    if o.map.is_some() && (o.kind.is_bedrock() || o.kind == Kind::Velocity) {
        return Err(Error::new("Geçersiz değer."));
    }
    if o.seed.trim().contains(char::is_whitespace) {
        return Err(Error::new("Seed boşluk içeremez."));
    }
    Ok(())
}

fn properties(o: &Options) -> Vec<(&'static str, String)> {
    let seed = o.seed.trim().to_owned();
    let (port, players, online) = (o.port.to_string(), o.max_players.to_string(), o.online_mode.to_string());
    if o.kind.is_bedrock() {
        return vec![
            ("server-name", one_line(&o.motd)),
            ("server-port", port),
            ("server-portv6", o.port.saturating_add(1).to_string()),
            ("max-players", players),
            ("gamemode", o.gamemode.clone()),
            ("difficulty", o.difficulty.clone()),
            ("online-mode", online),
            ("allow-list", o.whitelist.to_string()),
            ("level-seed", seed),
        ];
    }
    let mut v = vec![
        ("motd", one_line(&o.motd)),
        ("server-port", port),
        ("max-players", players),
        ("gamemode", o.gamemode.clone()),
        ("difficulty", o.difficulty.clone()),
        ("online-mode", online),
        ("white-list", o.whitelist.to_string()),
        ("enforce-whitelist", o.whitelist.to_string()),
        ("view-distance", "10".into()),
        ("simulation-distance", "10".into()),
        ("spawn-protection", "16".into()),
    ];
    if o.map.is_some() {
        return v; // dünyayla ilgili ayarları harita belirler
    }
    v.push(("level-type", o.level_type.clone()));
    v.push(("generate-structures", o.structures.to_string()));
    if !seed.is_empty() {
        v.push(("level-seed", seed));
    }
    v
}

/// Sunucuyu boş (ya da olmayan) `path` klasörüne kurar. Yarıda kalırsa klasör yeniden boşaltılır ki aynı yere yeniden
/// denenebilsin. `java` yalnızca Forge/NeoForge kurulumunda kullanılır.
pub fn create(
    net: &Net,
    path: &Path,
    o: &Options,
    java: &str,
    progress: &mut dyn FnMut(u64, u64) -> bool,
    log: &mut dyn FnMut(&str),
) -> Result<Created> {
    check(o)?;
    if !path.is_absolute() {
        return Err(Error::new("Geçerli bir klasör seçin."));
    }
    let empty = || {
        let ok = !path.exists() || (path.is_dir() && is_empty(path));
        ok.then_some(()).ok_or_else(|| Error::new("Seçilen klasör boş değil: {path}").with("path", path.display()))
    };
    empty()?;
    let build = match software::latest(net, o.kind, &o.version, o.experimental)? {
        Latest::Build(b) => b,
        Latest::OnlyExperimental(e) => return Ok(Created::OnlyExperimental(e)),
    };
    empty()?; // sorgu sürerken içine bir şey konmuş olabilir
    let existed = path.exists();
    let mut go = || {
        let start = software::install(net, &build, path, "", java, progress, log)?;
        configure(path, o)?;
        if let Some((map, lang)) = &o.map {
            log(&map.name(lang));
            maps::install(net, map, path, false, lang, progress)?;
        }
        Ok(Created::Start(start))
    };
    let done = go();
    if done.is_err() {
        // klasör baştan boştu: içindeki her şeyi bu kurulum koydu
        let _ = fs::remove_dir_all(path);
        if existed {
            let _ = fs::create_dir(path);
        }
    }
    done
}

fn configure(path: &Path, o: &Options) -> Result<()> {
    let fail = |e: std::io::Error| Error::new("Kaydedilemedi: {e}").with("e", e);
    if o.kind == Kind::Velocity {
        return velocity::prepare(path, &one_line(&o.motd), o.port, o.online_mode);
    }
    let values = properties(o);
    let file = path.join("server.properties");
    if !file.exists() {
        let head = format!(
            "#Minecraft server properties\n#Spypaper ile oluşturuldu: {}\n",
            Local::now().format("%Y-%m-%d %H:%M")
        );
        write_atomic(&file, head.as_bytes()).map_err(fail)?;
    }
    let values: Vec<(&str, &str)> = values.iter().map(|(k, v)| (*k, v.as_str())).collect();
    crate::properties::Properties::new(path).save(&values)?;
    if o.eula && !o.kind.is_bedrock() {
        accept_eula(path)?;
    }
    Ok(())
}

pub fn eula_accepted(path: &Path) -> bool {
    let text = fs::read(path.join("eula.txt")).unwrap_or_default();
    let text = String::from_utf8_lossy(&text).to_lowercase().replace([' ', '\t'], "");
    text.lines().any(|l| l.trim() == "eula=true")
}

/// Yalnızca kullanıcı sözleşmeyi açıkça kabul edince çağrılır.
pub fn accept_eula(path: &Path) -> Result<()> {
    let text = format!(
        "#By changing the setting below to TRUE you are indicating your agreement to our EULA (https://aka.ms/MinecraftEULA).\n#{} (Spypaper)\neula=true\n",
        Local::now().format("%a %b %d %H:%M:%S %Y")
    );
    fs::write(path.join("eula.txt"), text).map_err(|e| Error::new("Kaydedilemedi: {e}").with("e", e))
}
