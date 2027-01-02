//! Sunucu yazılımları: sürüm listeleri, en yeni derleme ve kurulum (core/software.py, core/updater.py).
use crate::bedrock;
use crate::detect::{self, neoforge_mc, ARGS_FILE};
use crate::error::{Error, Result};
use crate::net::{Check, Net};
use chrono::Local;
use regex::Regex;
use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::LazyLock;

const PAPER_API: &str = "https://fill.papermc.io/v3/projects";
const PURPUR_API: &str = "https://api.purpurmc.org/v2/purpur";
pub(crate) const VANILLA: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
const FABRIC: &str = "https://meta.fabricmc.net/v2/versions";
const FORGE_PROMOS: &str = "https://files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json";
const FORGE_MAVEN: &str = "https://maven.minecraftforge.net/net/minecraftforge/forge";
const NEOFORGE_MAVEN: &str = "https://maven.neoforged.net/releases/net/neoforged/neoforge";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Paper,
    Purpur,
    Folia,
    Vanilla,
    Fabric,
    Forge,
    NeoForge,
    Bedrock,
    BedrockPreview,
    Velocity,
}

impl Kind {
    pub const ALL: [Kind; 10] = [
        Kind::Paper,
        Kind::Purpur,
        Kind::Folia,
        Kind::Vanilla,
        Kind::Fabric,
        Kind::Forge,
        Kind::NeoForge,
        Kind::Bedrock,
        Kind::BedrockPreview,
        Kind::Velocity,
    ];

    /// Ayarlarda ve komut satırında kullanılan ad.
    pub fn key(self) -> &'static str {
        match self {
            Kind::Paper => "paper",
            Kind::Purpur => "purpur",
            Kind::Folia => "folia",
            Kind::Vanilla => "vanilla",
            Kind::Fabric => "fabric",
            Kind::Forge => "forge",
            Kind::NeoForge => "neoforge",
            Kind::Bedrock => "bedrock",
            Kind::BedrockPreview => "bedrock_preview",
            Kind::Velocity => "velocity",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.key() == key)
    }

    pub fn name(self) -> &'static str {
        match self {
            Kind::Paper => "Paper",
            Kind::Purpur => "Purpur",
            Kind::Folia => "Folia",
            Kind::Vanilla => "Vanilla",
            Kind::Fabric => "Fabric",
            Kind::Forge => "Forge",
            Kind::NeoForge => "NeoForge",
            Kind::Bedrock => "Bedrock (vanilla)",
            Kind::BedrockPreview => "Bedrock Preview (beta)",
            Kind::Velocity => "Velocity (proxy)",
        }
    }

    pub fn is_modded(self) -> bool {
        matches!(self, Kind::Fabric | Kind::Forge | Kind::NeoForge)
    }

    pub fn is_bedrock(self) -> bool {
        matches!(self, Kind::Bedrock | Kind::BedrockPreview)
    }

    /// Jar yerine kurulum programı indirilir ve çalıştırılır.
    pub fn has_installer(self) -> bool {
        matches!(self, Kind::Forge | Kind::NeoForge)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Build {
    pub kind: Kind,
    /// Minecraft sürümü (Velocity'de proxy sürümü).
    pub version: String,
    /// Paper/Purpur derleme numarası, Forge/NeoForge sürümü, Fabric yükleyici sürümü…
    pub label: String,
    pub url: String,
    pub file: String,
    pub check: Check,
    pub size: u64,
    /// Kararlı değil (alfa/beta).
    pub beta: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Latest {
    Build(Build),
    /// Yalnızca deneysel Paper derlemesi var: kullanıcı onaylarsa `experimental` ile yeniden sorulur.
    OnlyExperimental(Error),
}

/// Sürümler sayı sayı karşılaştırılır; sayı olmayan parça sayıdan küçüktür (3.4.0-SNAPSHOT < 3.4.0-1).
pub(crate) fn version_key(v: &str) -> Vec<i64> {
    v.split(['.', '-']).map(|x| x.parse().unwrap_or(-1)).collect()
}

pub(crate) fn newer(a: &str, b: &str) -> bool {
    version_key(a) > version_key(b)
}

fn newest_first(list: impl IntoIterator<Item = String>) -> Vec<String> {
    let set: HashSet<String> = list.into_iter().collect();
    let mut v: Vec<String> = set.into_iter().collect();
    v.sort_by(|a, b| version_key(b).cmp(&version_key(a)).then_with(|| b.cmp(a)));
    v
}

/// "1.21" ya da "1.21.4" biçiminde mi (ön sürümler, anlık görüntüler değil)?
fn is_release(v: &str) -> bool {
    let p: Vec<&str> = v.split('.').collect();
    (2..=3).contains(&p.len()) && p.iter().all(|x| !x.is_empty() && x.bytes().all(|b| b.is_ascii_digit()))
}

/// Sunucudan gelen dosya adı klasör dışına çıkamasın.
fn safe_file(name: &str) -> Result<String> {
    let bad = name.is_empty() || name.starts_with('.') || name.contains(['/', '\\', ':']);
    if bad {
        Err(Error::new("Beklenmeyen yanıt: {e}").with("e", name))
    } else {
        Ok(name.to_owned())
    }
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

fn strings(v: &Value) -> impl Iterator<Item = String> + '_ {
    v.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_owned))
}

// ------------------------------------------------------------------ PaperMC
fn paper_project(k: Kind) -> &'static str {
    match k {
        Kind::Folia => "folia",
        Kind::Velocity => "velocity",
        _ => "paper",
    }
}

fn paper_json(net: &Net, url: &str) -> Result<Value> {
    let v = net.json(url)?;
    if v["ok"] == Value::Bool(false) {
        return Err(Error::new("PaperMC hatası: {e}").with("e", v["message"].as_str().unwrap_or("?")));
    }
    Ok(v)
}

fn paper_latest(net: &Net, kind: Kind, version: &str, experimental: bool) -> Result<Latest> {
    let project = paper_project(kind);
    let v = paper_json(net, &format!("{PAPER_API}/{project}/versions/{version}/builds"))?;
    let all = v.as_array().or_else(|| v["builds"].as_array()).map_or(&[][..], Vec::as_slice);
    let id = |b: &Value| b["id"].as_i64().unwrap_or(0);
    let is_stable = |b: &&Value| text(&b["channel"]).eq_ignore_ascii_case("STABLE");
    let stable = all.iter().filter(is_stable).max_by_key(|b| id(b));
    let none = || Error::new("{v} için kararlı (STABLE) Paper sürümü yok.").with("v", version);
    let b = match (stable, all.iter().max_by_key(|b| id(b))) {
        (Some(b), _) => b,
        // Folia ve Velocity çoğunlukla yalnızca deneysel derleme yayınlar
        (None, Some(b)) if experimental || kind != Kind::Paper => b,
        (None, Some(_)) => return Ok(Latest::OnlyExperimental(none())),
        (None, None) => return Err(none()),
    };
    let dl = &b["downloads"]["server:default"];
    if text(&dl["url"]).is_empty() {
        return Err(Error::new("İndirme adresi bulunamadı."));
    }
    let file = dl["name"].as_str().map_or_else(|| format!("{project}-{version}-{}.jar", id(b)), str::to_owned);
    Ok(Latest::Build(Build {
        kind,
        version: version.to_owned(),
        label: id(b).to_string(),
        url: text(&dl["url"]).to_owned(),
        file: safe_file(&file)?,
        check: Check::sha256(text(&dl["checksums"]["sha256"])),
        size: dl["size"].as_u64().unwrap_or(0),
        beta: stable.is_none(),
    }))
}

// ------------------------------------------------------------------ diğerleri
/// Maven depoları her dosyanın yanında .sha1 tutar; alınamazsa doğrulama atlanır.
fn maven_sha1(net: &Net, url: &str) -> Check {
    let t = net.text(&format!("{url}.sha1")).unwrap_or_default();
    let hex = t.split_whitespace().next().unwrap_or("");
    if hex.len() == 40 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        Check::sha1(hex)
    } else {
        Check::None
    }
}

/// (Minecraft sürümü, NeoForge sürümü)
fn neoforge_all(net: &Net) -> Result<Vec<(String, String)>> {
    static VERSION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<version>\s*([^<\s]+)\s*</version>").unwrap());
    let xml = net.text(&format!("{NEOFORGE_MAVEN}/maven-metadata.xml"))?;
    let all: Vec<_> = VERSION
        .captures_iter(&xml)
        .map(|c| (neoforge_mc(&c[1]), c[1].to_owned()))
        .filter(|(mc, _)| is_release(mc))
        .collect();
    if all.is_empty() {
        return Err(Error::new("Beklenmeyen yanıt: {e}").with("e", "maven-metadata.xml"));
    }
    Ok(all)
}

/// Kurulabilir sürümler, en yeni önce.
pub fn versions(net: &Net, kind: Kind) -> Result<Vec<String>> {
    Ok(match kind {
        Kind::Paper | Kind::Folia | Kind::Velocity => {
            let v = paper_json(net, &format!("{PAPER_API}/{}", paper_project(kind)))?;
            let all = v["versions"].as_object().into_iter().flatten().flat_map(|(_, g)| strings(g));
            newest_first(all.filter(|v| kind == Kind::Velocity || is_release(v)))
        }
        Kind::Purpur => newest_first(strings(&net.json(PURPUR_API)?["versions"]).filter(|v| is_release(v))),
        Kind::Vanilla => {
            let v = net.json(VANILLA)?;
            let all = v["versions"].as_array().into_iter().flatten();
            all.filter(|v| v["type"] == "release").map(|v| text(&v["id"]).to_owned()).collect()
        }
        Kind::Fabric => {
            let v = net.json(&format!("{FABRIC}/game"))?;
            let all = v.as_array().into_iter().flatten();
            all.filter(|v| v["stable"] == true).map(|v| text(&v["version"]).to_owned()).collect()
        }
        Kind::Forge => {
            let v = net.json(FORGE_PROMOS)?;
            let keys = v["promos"].as_object().into_iter().flat_map(|m| m.keys());
            newest_first(keys.filter_map(|k| Some(k.rsplit_once('-')?.0.to_owned())).filter(|v| is_release(v)))
        }
        Kind::NeoForge => newest_first(neoforge_all(net)?.into_iter().map(|(mc, _)| mc)),
        Kind::Bedrock | Kind::BedrockPreview => {
            vec![bedrock::latest(net, kind == Kind::BedrockPreview)?.version]
        }
    })
}

/// Sürümün en yeni derlemesi. `experimental`: kararlısı yoksa deneysel Paper derlemesi de kabul (kullanıcı açıkça seçer).
pub fn latest(net: &Net, kind: Kind, version: &str, experimental: bool) -> Result<Latest> {
    // sürüm adresin parçası olur
    if version.contains(['/', '?', '#', ' ', '%']) {
        return Err(Error::new("{v} sürümü bulunamadı.").with("v", version));
    }
    let build = |label: &str, url: String, file: String, check: Check| Build {
        kind,
        version: version.to_owned(),
        label: label.to_owned(),
        url,
        file,
        check,
        size: 0,
        beta: false,
    };
    let b = match kind {
        Kind::Paper | Kind::Folia | Kind::Velocity => return paper_latest(net, kind, version, experimental),
        Kind::Purpur => {
            let v = net.json(&format!("{PURPUR_API}/{version}"))?;
            let n = match &v["builds"]["latest"] {
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                _ => return Err(Error::new("{v} için Purpur sürümü bulunamadı.").with("v", version)),
            };
            let url = format!("{PURPUR_API}/{version}/{n}/download");
            build(&n, url, safe_file(&format!("purpur-{version}-{n}.jar"))?, Check::None)
        }
        Kind::Vanilla => {
            let all = net.json(VANILLA)?;
            let found = all["versions"].as_array().into_iter().flatten().find(|v| v["id"] == version);
            let found = found.ok_or_else(|| Error::new("{v} sürümü bulunamadı.").with("v", version))?;
            let meta = net.json(text(&found["url"]))?;
            let s = &meta["downloads"]["server"];
            if text(&s["url"]).is_empty() {
                return Err(Error::new("{v} için resmi sunucu dosyası yok.").with("v", version));
            }
            let file = format!("minecraft_server.{version}.jar");
            let b = build(version, text(&s["url"]).to_owned(), file, Check::sha1(text(&s["sha1"])));
            Build { size: s["size"].as_u64().unwrap_or(0), ..b }
        }
        Kind::Fabric => {
            let pick = |what: &str| -> Result<String> {
                let v = net.json(&format!("{FABRIC}/{what}"))?;
                let all = v.as_array().map_or(&[][..], Vec::as_slice);
                let x = all.iter().find(|x| x["stable"] == true).or(all.first()).map_or("", |x| text(&x["version"]));
                safe_file(x)
            };
            let (loader, installer) = (pick("loader")?, pick("installer")?);
            let url = format!("{FABRIC}/loader/{version}/{loader}/{installer}/server/jar");
            let file = format!("fabric-server-mc.{version}-loader.{loader}-launcher.{installer}.jar");
            build(&loader, url, file, Check::None)
        }
        Kind::Forge => {
            let v = net.json(FORGE_PROMOS)?;
            let of = |c: &str| v["promos"][format!("{version}-{c}")].as_str();
            let fv = of("recommended").or_else(|| of("latest"));
            let fv = fv.ok_or_else(|| Error::new("{v} için Forge sürümü bulunamadı.").with("v", version))?;
            let full = format!("{version}-{fv}");
            let file = safe_file(&format!("forge-{full}-installer.jar"))?;
            let url = format!("{FORGE_MAVEN}/{full}/{file}");
            let check = maven_sha1(net, &url);
            build(fv, url, file, check)
        }
        Kind::NeoForge => {
            let all = neoforge_all(net)?;
            let of = |beta: bool| {
                let list = all.iter().filter(|(mc, v)| mc == version && v.contains('-') == beta);
                list.map(|(_, v)| v).max_by_key(|v| version_key(v))
            };
            let (stable, beta) = (of(false), of(true));
            let pick = stable.or(beta);
            let pick = pick.ok_or_else(|| Error::new("{v} için NeoForge sürümü bulunamadı.").with("v", version))?;
            let file = safe_file(&format!("neoforge-{pick}-installer.jar"))?;
            let url = format!("{NEOFORGE_MAVEN}/{pick}/{file}");
            let check = maven_sha1(net, &url);
            Build { beta: stable.is_none(), ..build(pick, url, file, check) }
        }
        Kind::Bedrock | Kind::BedrockPreview => bedrock::latest(net, kind == Kind::BedrockPreview)?,
    };
    Ok(Latest::Build(b))
}

// ------------------------------------------------------------------ kurulu sürüm
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    pub kind: Kind,
    pub version: String,
    /// Derleme no / yükleyici sürümü; bilinmiyorsa boş.
    pub label: String,
}

/// Klasörde kurulu yazılım: önce başlatılan dosyanın adından, olmazsa log'dan.
pub fn installed(path: &Path, jar: &str) -> Installed {
    let got = |kind, version: &str, label: &str| Installed { kind, version: version.into(), label: label.into() };
    if bedrock::is_bedrock(path) {
        let v = bedrock::installed_version(path);
        return got(if bedrock::is_preview(path) { Kind::BedrockPreview } else { Kind::Bedrock }, &v, &v);
    }
    const MC: &str = r"(\d+\.\d+(?:\.\d+)?)";
    static FILES: LazyLock<Vec<(Kind, Regex)>> = LazyLock::new(|| {
        let r = |k, p: &str| (k, Regex::new(&format!("(?i){}", p.replace("MC", MC))).unwrap());
        vec![
            r(Kind::Velocity, r"^velocity-([\w.\-]+?)-(\d+)\.jar$"),
            r(Kind::Paper, r"^paper-MC-(\d+)\.jar$"),
            r(Kind::Purpur, r"^purpur-MC-(\d+)\.jar$"),
            r(Kind::Folia, r"^folia-MC-(\d+)\.jar$"),
            r(Kind::Vanilla, r"^minecraft_server\.MC()\.jar$"),
            r(Kind::Fabric, r"^fabric-server-mc\.MC-loader\.([\w.+\-]+?)-launcher"),
            r(Kind::NeoForge, r"libraries/net/neoforged/neoforge/()([^/]+)/"),
            r(Kind::Forge, r"libraries/net/minecraftforge/forge/MC-([^/]+)/"),
            r(Kind::Forge, r"^forge-MC-([\w.\-]+?)(?:-universal|-server)?\.jar$"),
        ]
    });
    let jar = jar.replace('\\', "/");
    let base = jar.rsplit('/').next().unwrap_or("");
    for (kind, r) in FILES.iter() {
        let hay = if r.as_str().contains("libraries") { jar.as_str() } else { base };
        if let Some(c) = r.captures(hay) {
            return match kind {
                Kind::NeoForge => got(*kind, &neoforge_mc(&c[2]), &c[2]),
                Kind::Vanilla => got(*kind, &c[1], &c[1]),
                _ => got(*kind, &c[1], &c[2]),
            };
        }
    }
    let sw = detect::software(path);
    let kind = Kind::from_key(&sw.name.to_lowercase().replace(' ', "_")).unwrap_or(Kind::Paper);
    if kind == Kind::Paper {
        if let Some((v, b)) = paper_from_log(&path.join("logs").join("latest.log")) {
            return got(kind, &v, &b);
        }
    }
    got(kind, &sw.version, "")
}

fn paper_from_log(log: &Path) -> Option<(String, String)> {
    static RUNNING: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"running Paper version (\d+\.\d+(?:\.\d+)?)-(\d+)").unwrap());
    let lines = BufReader::new(fs::File::open(log).ok()?).split(b'\n').take(400).map_while(std::io::Result::ok);
    lines.into_iter().find_map(|l| {
        let l = String::from_utf8_lossy(&l).into_owned();
        RUNNING.captures(&l).map(|c| (c[1].to_owned(), c[2].to_owned()))
    })
}

// ------------------------------------------------------------------ kurulum
/// Derlemeyi kurar ve başlatılacak dosyanın sunucu klasörüne göre adını döndürür (`jar_name`).
/// `old_jar` değişiyorsa backups/jars/ içine taşınır. `java` yalnızca Forge/NeoForge kurulumunda gerekir, `log` onun
/// çıktısını alır. Sunucu kapalıyken çağrılır.
pub fn install(
    net: &Net,
    b: &Build,
    path: &Path,
    old_jar: &str,
    java: &str,
    progress: &mut dyn FnMut(u64, u64) -> bool,
    log: &mut dyn FnMut(&str),
) -> Result<String> {
    fs::create_dir_all(path).map_err(|e| Error::new("İndirme başarısız: {e}").with("e", e))?;
    if b.kind.is_bedrock() {
        return bedrock::install(net, b, path, progress);
    }
    let dest = path.join(safe_file(&b.file)?);
    net.download(&b.url, &dest, &b.check, progress)?;
    let start = if b.kind.has_installer() {
        let done = run_installer(b, path, java, log);
        let _ = fs::remove_file(&dest);
        let _ = fs::remove_file(path.join(format!("{}.log", b.file)));
        done?
    } else {
        b.file.clone()
    };
    if start != old_jar {
        keep_old(path, old_jar);
    }
    Ok(start)
}

/// Eski jar yedeğe alınır; taşınamazsa yerinde kalır, kurulumu bozmaz. Forge'un `libraries/` altındaki dosyalarına dokunulmaz.
fn keep_old(path: &Path, old: &str) {
    let file = path.join(old);
    if old.is_empty() || old.contains(['/', '\\']) || !old.to_lowercase().ends_with(".jar") || !file.is_file() {
        return;
    }
    let dir = path.join("backups").join("jars");
    let to = dir.join(format!("{}_{old}", Local::now().format("%Y%m%d_%H%M%S")));
    if let Err(e) = fs::create_dir_all(&dir).and_then(|()| fs::rename(&file, to)) {
        eprintln!("[yazılım] eski {old} yedeğe taşınamadı: {e}");
    }
}

fn jar_files(path: &Path) -> HashSet<String> {
    let all = fs::read_dir(path).into_iter().flatten().flatten().filter_map(|e| e.file_name().into_string().ok());
    all.filter(|f| f.to_lowercase().ends_with(".jar") && !f.to_lowercase().contains("installer")).collect()
}

/// Forge / NeoForge: `java -jar kurulum.jar --installServer`.
fn run_installer(b: &Build, path: &Path, java: &str, log: &mut dyn FnMut(&str)) -> Result<String> {
    let fail = |e: std::io::Error| Error::new("Kurulum programı çalıştırılamadı: {e}").with("e", e);
    let before = jar_files(path);
    let (read, write) = std::io::pipe().map_err(fail)?;
    let mut cmd = Command::new(if java.is_empty() { "java" } else { java });
    cmd.args(["-jar", &b.file, "--installServer"]).current_dir(path).stdin(Stdio::null());
    cmd.stdout(write.try_clone().map_err(fail)?).stderr(write);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000); // CREATE_NO_WINDOW
    let mut child = cmd.spawn().map_err(fail)?;
    drop(cmd); // borunun yazma ucu kapansın, yoksa okuma bitmez
    let mut tail = Vec::new();
    for raw in BufReader::new(read).split(b'\n').map_while(std::io::Result::ok) {
        let line = String::from_utf8_lossy(&raw).trim_end().to_owned();
        log(&line);
        tail.push(line);
        if tail.len() > 6 {
            tail.remove(0);
        }
    }
    let status = child.wait().map_err(fail)?;
    if !status.success() {
        return Err(Error::new("Kurulum başarısız oldu (çıkış kodu {c}):\n{tail}")
            .with("c", status.code().unwrap_or(-1))
            .with("tail", tail.join("\n")));
    }
    let args = match b.kind {
        Kind::NeoForge => format!("libraries/net/neoforged/neoforge/{}/{ARGS_FILE}", b.label),
        _ => format!("libraries/net/minecraftforge/forge/{}-{}/{ARGS_FILE}", b.version, b.label),
    };
    if path.join(&args).is_file() {
        return Ok(args);
    }
    // eski Forge (1.16 ve öncesi): klasörde çalıştırılabilir forge-*.jar oluşur
    let now = jar_files(path);
    let own = format!("forge-{}-{}", b.version, b.label);
    let mut made: Vec<&String> = now.iter().filter(|f| !before.contains(*f) || f.starts_with(&own)).collect();
    made.sort_by_key(|f| (!f.starts_with(&own), f.len(), f.to_string()));
    made.first().map(|f| f.to_string()).ok_or_else(|| Error::new("Kurulum tamamlandı ama başlatma dosyası bulunamadı."))
}
