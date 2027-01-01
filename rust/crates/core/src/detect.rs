//! Sunucu klasöründeki yazılım, sürüm ve başlatılabilir dosyalar (core/config.py: detect_*).
use crate::bedrock;
use regex::Regex;
use std::cmp::Reverse;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::sync::LazyLock;
use std::time::SystemTime;

/// Eklenti yerine mod kullanan yazılımlar.
pub const MODDED: [&str; 4] = ["Fabric", "Quilt", "Forge", "NeoForge"];
pub const ARGS_FILE: &str = if cfg!(windows) { "win_args.txt" } else { "unix_args.txt" };

fn rx(p: &str) -> Regex {
    Regex::new(p).unwrap()
}

static JARS: LazyLock<Vec<(&str, Regex)>> = LazyLock::new(|| {
    const MC: &str = r"\d+\.\d+(?:\.\d+)?(?:-(?:pre|rc|snapshot)-?\d+)?";
    [
        ("Paper", r"^paper-(MC)-\d+\.jar$"),
        ("Purpur", r"^purpur-(MC)-\d+\.jar$"),
        ("Folia", r"^folia-(MC)-\d+\.jar$"),
        ("Spigot", r"^spigot-(MC)\.jar$"),
        ("Vanilla", r"^minecraft_server\.(MC)\.jar$"),
        ("Fabric", r"^fabric-server-mc\.(MC)-loader\."),
        ("Forge", r"^forge-(MC)-"),
        ("Forge", r"^libraries/net/minecraftforge/forge/(MC)-"),
        ("NeoForge", r"^libraries/net/neoforged/neoforge/([^/]+)/"),
        ("Velocity", r"^velocity-([\w.\-]+?)-\d+\.jar$"),
    ]
    .into_iter()
    .map(|(s, p)| (s, rx(&format!("(?i){}", p.replace("MC", MC)))))
    .collect()
});
static KNOWN_JAR: LazyLock<Regex> =
    LazyLock::new(|| rx(r"^(paper|purpur|spigot|folia|pufferfish|fabric-server|minecraft_server|forge-)"));
static LOG_VERSION: LazyLock<Regex> = LazyLock::new(|| rx(r"Starting minecraft server version ([\w.\-]+)"));
static LOG_SOFT: LazyLock<Regex> = LazyLock::new(|| rx(r"This server is running (\w+) version"));
static LOG_NEOFORGE: LazyLock<Regex> =
    LazyLock::new(|| rx(r"(?i)launchTarget, neoforgeserver|NeoForge mod loading|neoforge-\d"));
static LOG_FORGE: LazyLock<Regex> =
    LazyLock::new(|| rx(r"launchTarget, forgeserver|MinecraftForge v\d|Forge mod loading"));

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Software {
    pub version: String,
    /// Paper, Purpur, Fabric, Forge, NeoForge, Velocity, Bedrock… Bilinmiyorsa boş.
    pub name: String,
}

fn names(path: &Path) -> Vec<String> {
    let Ok(dir) = fs::read_dir(path) else { return Vec::new() };
    let mut v: Vec<String> = dir.flatten().filter_map(|e| e.file_name().into_string().ok()).collect();
    v.sort();
    v
}

/// Sürüm parçaları: sayılar sayı olarak karşılaştırılır, metin parçaları sayılardan büyük sayılır.
fn version_key(v: &str) -> Vec<(u8, u64, String)> {
    v.split(['.', '-'])
        .map(|x| match x.parse::<u64>() {
            Ok(n) => (0, n, String::new()),
            Err(_) => (1, 0, x.to_owned()),
        })
        .collect()
}

/// Forge (1.17+) / NeoForge başlatma argüman dosyaları (göreli yol, `/` ile), yeniden eskiye.
pub fn args_files(path: &Path) -> Vec<String> {
    let mut out = Vec::new();
    for sub in ["libraries/net/neoforged/neoforge", "libraries/net/minecraftforge/forge"] {
        for ver in names(&path.join(sub)) {
            if path.join(sub).join(&ver).join(ARGS_FILE).is_file() {
                out.push((version_key(&ver), format!("{sub}/{ver}/{ARGS_FILE}")));
            }
        }
    }
    out.sort_by_key(|(k, _)| Reverse(k.clone()));
    out.into_iter().map(|(_, p)| p).collect()
}

/// Başlatılabilir sunucu dosyaları, en olası önce.
pub fn jars(path: &Path) -> Vec<String> {
    let mut list: Vec<(u8, String, String)> = names(path)
        .into_iter()
        .filter_map(|f| {
            let low = f.to_lowercase();
            if !low.ends_with(".jar") || low.contains("installer") {
                return None;
            }
            let score = match &low {
                l if l == "server.jar" => 0,
                l if KNOWN_JAR.is_match(l) => 1,
                l if l.contains("server") => 2,
                _ => 3,
            };
            Some((score, low, f))
        })
        .collect();
    list.sort();
    let mut out = args_files(path);
    out.extend(list.into_iter().map(|(_, _, f)| f));
    out
}

/// NeoForge sürümünden Minecraft sürümü: 21.1.77 -> 1.21.1, 26.1.0.5 -> 26.1, 26.1.2.3 -> 26.1.2
pub fn neoforge_mc(nv: &str) -> String {
    let parts: Vec<&str> = nv.split('-').next().unwrap_or("").split('.').collect();
    let num = |i: usize| parts.get(i).and_then(|p| p.parse::<u32>().ok());
    let (Some(a), Some(b)) = (num(0), num(1)) else { return String::new() };
    match (a < 26, b, parts.len() >= 4 && parts[2] != "0") {
        (true, 0, _) => format!("1.{a}"),
        (true, _, _) => format!("1.{a}.{b}"),
        (false, _, true) => format!("{a}.{b}.{}", parts[2]),
        (false, _, false) => format!("{a}.{b}"),
    }
}

fn mtime(p: &Path) -> Option<SystemTime> {
    fs::metadata(p).and_then(|m| m.modified()).ok()
}

/// Kurulu jar'ın adından; belirsizse None. Yazılım değiştirildikten sonra sunucu ilk kez başlayana dek latest.log
/// eski yazılımı gösterir, o yüzden logdan yeni olan (ya da klasördeki tek) sunucu jar'ı logdan önce gelir.
fn from_jar(path: &Path, log: &Path) -> Option<Software> {
    let (mut known, mut unknown) = (Vec::new(), false);
    for f in jars(path) {
        let hit = JARS.iter().find_map(|(soft, re)| re.captures(&f).map(|c| (*soft, c[1].to_owned())));
        match hit {
            Some((soft, ver)) => {
                let version = if soft == "NeoForge" { neoforge_mc(&ver) } else { ver };
                if let Some(t) = mtime(&path.join(&f)) {
                    known.push((t, version, soft.to_owned()));
                }
            }
            None => unknown = true,
        }
    }
    let newest = known.iter().max()?;
    let single = !unknown && known.iter().all(|k| (&k.1, &k.2) == (&newest.1, &newest.2));
    let fresh = single || mtime(log).is_none_or(|t| newest.0 > t);
    fresh.then(|| Software { version: newest.1.clone(), name: newest.2.clone() })
}

fn from_log(log: &Path) -> (String, String) {
    let (mut ver, mut soft) = (String::new(), String::new());
    let Ok(f) = fs::File::open(log) else { return (ver, soft) };
    let mut r = BufReader::new(f);
    let mut buf = Vec::new();
    for _ in 0..=600 {
        buf.clear();
        match r.read_until(b'\n', &mut buf) {
            Ok(n) if n > 0 => {}
            _ => break,
        }
        let line = String::from_utf8_lossy(&buf);
        if let Some(c) = LOG_VERSION.captures(&line) {
            ver = c[1].to_owned();
        }
        if soft.is_empty() {
            soft = if let Some(c) = LOG_SOFT.captures(&line) {
                c[1].to_owned()
            } else if line.contains("Booting up Velocity") {
                "Velocity".into()
            } else if LOG_NEOFORGE.is_match(&line) {
                "NeoForge".into()
            } else if LOG_FORGE.is_match(&line) {
                "Forge".into()
            } else if line.contains("with Quilt Loader") {
                "Quilt".into()
            } else if line.contains("with Fabric Loader") {
                "Fabric".into()
            } else {
                String::new()
            };
        }
        if !ver.is_empty() && !soft.is_empty() {
            break;
        }
    }
    (ver, soft)
}

pub fn software(path: &Path) -> Software {
    if bedrock::is_bedrock(path) {
        let name = if bedrock::is_preview(path) { "Bedrock Preview" } else { "Bedrock" };
        return Software { version: bedrock::installed_version(path), name: name.into() };
    }
    let log = path.join("logs").join("latest.log");
    if let Some(s) = from_jar(path, &log) {
        return s;
    }
    let (version, mut name) = from_log(&log);
    if name.is_empty() {
        let lib = path.join("libraries").join("net");
        if lib.join("neoforged").is_dir() {
            name = "NeoForge".into();
        } else if lib.join("minecraftforge").join("forge").is_dir() {
            name = "Forge".into();
        }
    }
    if name.is_empty() {
        const WORDS: [(&str, &str); 9] = [
            ("velocity", "Velocity"),
            ("paper", "Paper"),
            ("purpur", "Purpur"),
            ("spigot", "Spigot"),
            ("folia", "Folia"),
            ("fabric", "Fabric"),
            ("quilt", "Quilt"),
            ("neoforge", "NeoForge"),
            ("forge", "Forge"),
        ];
        name = jars(path)
            .iter()
            .find_map(|j| {
                let low = j.to_lowercase();
                WORDS.iter().find(|(w, _)| low.contains(w)).map(|(_, n)| (*n).to_owned())
            })
            .unwrap_or_default();
    }
    if name.is_empty() && !version.is_empty() {
        name = "Vanilla".into();
    }
    Software { version, name }
}

/// Velocity proxy klasörü mü? (dünya, server.properties, oyuncu verisi yok)
pub fn is_proxy(path: &Path) -> bool {
    path.join("velocity.toml").exists()
        || path.join(".spypaper-velocity.json").exists()
        || jars(path).iter().any(|j| j.to_lowercase().starts_with("velocity"))
        || software(path).name == "Velocity"
}

pub fn is_modded(path: &Path) -> bool {
    MODDED.contains(&software(path).name.as_str())
}
