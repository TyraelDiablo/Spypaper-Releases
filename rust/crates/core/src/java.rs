//! Java: kurulu olanları bulma, sunucuya uygun olanı seçme, Eclipse Temurin indirme (core/javamgr.py).
//! İndirilen Java `<Spypaper>/java/` altına açılır; sisteme hiçbir şey kurulmaz, PATH değişmez.
use crate::error::{Error, Result};
use crate::net::{Check, Net};
use crate::{bedrock, detect, software, ServerProfile};
use flate2::read::GzDecoder;
use regex::Regex;
use serde_json::Value;
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime};

const LTS: [u32; 5] = [8, 11, 17, 21, 25];
pub const EXE: &str = if cfg!(windows) { "java.exe" } else { "java" };

// ------------------------------------------------------------------ gereken sürüm
/// Minecraft sürümünün istediği en düşük Java; sürüm tanınmıyorsa `None`.
pub fn required(mc: &str) -> Option<u32> {
    let mut n = mc.split(|c: char| !c.is_ascii_digit()).filter_map(|x| x.parse::<u32>().ok());
    let (major, minor, patch) = (n.next()?, n.next()?, n.next().unwrap_or(0));
    if !mc.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    Some(match (major, minor, patch) {
        (26.., ..) => 25,
        (1, 21.., _) | (1, 20, 5..) => 21,
        (1, 18.., _) => 17,
        (1, 17, _) => 16,
        _ => 8,
    })
}

/// İndirilecek sürüm: gerekenden küçük olmayan en eski uzun süreli destekli Java.
pub fn recommended(required: Option<u32>) -> u32 {
    let want = required.unwrap_or(21);
    LTS.into_iter().find(|v| *v >= want).unwrap_or(25)
}

/// Sunucunun Minecraft sürümü: log'dan, jar adından, son olarak jar'ın içindeki version.json'dan.
pub fn mc_version(path: &Path, jar: &str) -> String {
    static NAME: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?:^|[-_]|mc\.)(1\.\d{1,2}(?:\.\d{1,2})?|2\d\.\d{1,2}(?:\.\d{1,2})?)(?:[-_.]|$)").unwrap()
    });
    let v = detect::software(path).version;
    if !v.is_empty() {
        return v;
    }
    if jar.replace('\\', "/").starts_with("libraries/") {
        return software::installed(path, jar).version; // Forge / NeoForge başlatma dosyası
    }
    let base = jar.rsplit(['/', '\\']).next().unwrap_or("");
    if let Some(c) = NAME.captures(base.strip_suffix(".jar").unwrap_or(base)) {
        return c[1].to_owned();
    }
    let read = || {
        let mut z = zip::ZipArchive::new(fs::File::open(path.join(jar)).ok()?).ok()?;
        let mut text = String::new();
        z.by_name("version.json").ok()?.take(1 << 20).read_to_string(&mut text).ok()?;
        serde_json::from_str::<Value>(&text).ok()?["id"].as_str().map(str::to_owned)
    };
    if jar.ends_with(".jar") {
        read().unwrap_or_default()
    } else {
        String::new()
    }
}

// ------------------------------------------------------------------ kurulu Java'lar
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    /// Spypaper'ın indirdiği.
    Spypaper,
    System,
    JavaHome,
    Path,
    /// Minecraft Launcher'ın kendi Java'sı; oyun güncellenince silinebilir.
    Minecraft,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Java {
    pub path: PathBuf,
    pub major: u32,
    pub version: String,
    pub vendor: String,
    pub source: Source,
}

/// "1.8.0_402" -> 8, "21.0.5+11" -> 21
fn major_of(v: &str) -> Option<u32> {
    let mut n = v.split(|c: char| !c.is_ascii_digit()).filter(|x| !x.is_empty()).map(|x| x.parse().ok());
    match n.next()?? {
        1 => n.next().flatten(),
        a => Some(a),
    }
}

/// Komut adı, `JAVA_HOME` klasörü ya da tam yol -> java'nın tam yolu.
pub fn resolve(java: &str) -> Option<PathBuf> {
    let java = java.trim().trim_matches('"');
    if java.is_empty() {
        return None;
    }
    let p = Path::new(java);
    if p.is_file() {
        return std::path::absolute(p).ok();
    }
    if p.is_dir() {
        return [p.join("bin").join(EXE), p.join(EXE)].into_iter().find(|c| c.is_file());
    }
    in_path(java)
}

fn in_path(name: &str) -> Option<PathBuf> {
    if name.contains(['/', '\\']) {
        return None;
    }
    let file =
        if cfg!(windows) && !name.to_lowercase().ends_with(".exe") { format!("{name}.exe") } else { name.into() };
    env::split_paths(&env::var_os("PATH")?).map(|d| d.join(&file)).find(|f| f.is_file())
}

type Info = Option<(u32, String, String)>;

/// (ana sürüm, tam sürüm, üretici). Önce kurulumun `release` dosyası okunur; yoksa `java -version` çalıştırılır.
pub fn info(exe: &Path) -> Info {
    static CACHE: LazyLock<Mutex<HashMap<(PathBuf, SystemTime), Info>>> = LazyLock::new(Mutex::default);
    let key = (exe.to_owned(), fs::metadata(exe).and_then(|m| m.modified()).ok()?);
    if let Some(hit) = CACHE.lock().unwrap().get(&key) {
        return hit.clone();
    }
    // bağlantı (/usr/bin/java) ise asıl kurulumun klasörüne bakılır
    let real = fs::canonicalize(exe).unwrap_or_else(|_| exe.to_owned());
    let got = real.ancestors().nth(2).and_then(from_release).or_else(|| from_program(exe));
    CACHE.lock().unwrap().insert(key, got.clone());
    got
}

fn from_release(home: &Path) -> Info {
    let text = String::from_utf8_lossy(&fs::read(home.join("release")).ok()?).into_owned();
    let get = |k: &str| {
        let v = text.lines().find_map(|l| l.split_once('=').filter(|(a, _)| a.trim() == k))?.1;
        Some(v.trim().trim_matches('"').to_owned()).filter(|v| !v.is_empty())
    };
    let java = get("JAVA_VERSION");
    let full = get("JAVA_RUNTIME_VERSION").or_else(|| java.clone())?;
    Some((major_of(java.as_deref().unwrap_or(&full))?, full, get("IMPLEMENTOR").unwrap_or_default()))
}

fn from_program(exe: &Path) -> Info {
    const VENDORS: [&str; 9] =
        ["Temurin", "Zulu", "Corretto", "Microsoft", "GraalVM", "Liberica", "Semeru", "Oracle", "OpenJDK"];
    static VERSION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"version "([^"]+)""#).unwrap());
    let mut cmd = Command::new(exe);
    cmd.arg("-version").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000); // CREATE_NO_WINDOW
    let mut child = cmd.spawn().ok()?;
    let end = Instant::now() + Duration::from_secs(8);
    while child.try_wait().ok()?.is_none() {
        if Instant::now() > end {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let mut text = String::new();
    child.stderr.take()?.take(1 << 16).read_to_string(&mut text).ok()?;
    let full = VERSION.captures(&text)?[1].to_owned();
    let vendor = VENDORS.iter().find(|v| text.contains(**v)).map_or("", |v| v);
    Some((major_of(&full)?, full, vendor.to_owned()))
}

/// Klasörün alt klasörleri; `depth` kat aşağıdakiler.
fn below(dir: &Path, depth: usize) -> Vec<PathBuf> {
    let mut at = vec![dir.to_owned()];
    for _ in 0..depth {
        at = at.iter().flat_map(|d| fs::read_dir(d).into_iter().flatten().flatten()).map(|e| e.path()).collect();
    }
    at
}

/// Kurulum klasöründeki java (macOS'ta Contents/Home altındadır).
fn exe_in(home: &Path) -> Option<PathBuf> {
    [home.join("bin"), home.join("Contents").join("Home").join("bin")].iter().map(|b| b.join(EXE)).find(|p| p.is_file())
}

fn candidates(managed: &Path) -> Vec<(PathBuf, Source)> {
    let var = |k: &str| env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let mut homes: Vec<(PathBuf, Source)> = Vec::new();
    let mut add = |dir: PathBuf, depth: usize, s: Source| homes.extend(below(&dir, depth).into_iter().map(|h| (h, s)));
    add(managed.to_owned(), 1, Source::Spypaper);
    if let Some(h) = var("JAVA_HOME") {
        add(h, 0, Source::JavaHome);
    }
    if cfg!(windows) {
        const VENDORS: [&str; 12] = [
            "Eclipse Adoptium",
            "Eclipse Foundation",
            "AdoptOpenJDK",
            "Java",
            "Microsoft",
            "Zulu",
            "BellSoft",
            "Amazon Corretto",
            "Semeru",
            "IBM",
            "OpenJDK",
            "GraalVM",
        ];
        for root in ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"].into_iter().filter_map(var) {
            VENDORS.iter().for_each(|v| add(root.join(v), 1, Source::System));
        }
        if let Some(d) = var("APPDATA") {
            add(d.join(".minecraft").join("runtime"), 3, Source::Minecraft);
        }
        if let Some(d) = var("ProgramFiles(x86)") {
            add(d.join("Minecraft Launcher").join("runtime"), 3, Source::Minecraft);
        }
        for p in var("LOCALAPPDATA").iter().flat_map(|d| below(&d.join("Packages"), 1)) {
            if p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("Microsoft.4297127D64EC6_")) {
                add(p.join("LocalCache").join("Local").join("runtime"), 3, Source::Minecraft);
            }
        }
    } else {
        for d in ["/usr/lib/jvm", "/usr/local/lib/jvm", "/opt", "/Library/Java/JavaVirtualMachines"] {
            add(d.into(), 1, Source::System);
        }
        for d in ["/opt/homebrew/opt", "/usr/local/opt"] {
            let brew = below(Path::new(d), 1);
            let jdk = |p: &&PathBuf| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("openjdk"));
            brew.iter().filter(jdk).for_each(|p| add(p.join("libexec").join("openjdk.jdk"), 0, Source::System));
        }
        if let Some(p) = var("PREFIX") {
            add(p.join("lib").join("jvm"), 1, Source::System); // Termux
        }
    }
    if let Some(h) = env::home_dir() {
        add(h.join(".jdks"), 1, Source::System);
        add(h.join(".sdkman").join("candidates").join("java"), 1, Source::System);
        add(h.join(".minecraft").join("runtime"), 3, Source::Minecraft);
        add(h.join("Library").join("Application Support").join("minecraft").join("runtime"), 3, Source::Minecraft);
    }
    let mut out: Vec<(PathBuf, Source)> = homes.into_iter().filter_map(|(h, s)| Some((exe_in(&h)?, s))).collect();
    out.extend(in_path("java").map(|p| (p, Source::Path)));
    out
}

/// Spypaper'ın indirdiği Java'lar ve sistemdekiler. `base`: Spypaper'ın klasörü.
pub struct JavaManager {
    dir: PathBuf,
}

impl JavaManager {
    pub fn new(base: &Path) -> Self {
        Self { dir: base.join("java") }
    }

    /// Yeniden eskiye; aynı kurulum bir kez.
    pub fn find(&self) -> Vec<Java> {
        let mut seen = HashSet::new();
        let mut out: Vec<Java> = candidates(&self.dir)
            .into_iter()
            .filter(|(p, _)| seen.insert(fs::canonicalize(p).unwrap_or_else(|_| p.clone())))
            .filter_map(|(path, source)| {
                let (major, version, vendor) = info(&path)?;
                Some(Java { path, major, version, vendor, source })
            })
            .collect();
        out.sort_by_key(|j| (Reverse(j.major), j.source));
        out
    }

    /// Gereksinimi karşılayan en uygun Java.
    pub fn best(&self, required: Option<u32>) -> Option<Java> {
        pick(self.find(), required)
    }

    /// Temurin'i indirir ve açar; java'nın yolunu döndürür.
    pub fn download(&self, net: &Net, major: u32, progress: &mut dyn FnMut(u64, u64) -> bool) -> Result<PathBuf> {
        let pkg = package(net, major)?;
        let io = |e: std::io::Error| Error::new("İndirme başarısız: {e}").with("e", e);
        fs::create_dir_all(&self.dir).map_err(io)?;
        let file = self.dir.join(&pkg.name);
        net.download(&pkg.url, &file, &pkg.check, progress)?;
        let done = self.unpack(&file);
        let _ = fs::remove_file(&file);
        done
    }

    fn unpack(&self, archive: &Path) -> Result<PathBuf> {
        let stage = tempdir_in(&self.dir).map_err(|e| Error::new("İndirme başarısız: {e}").with("e", e))?;
        let out = self.place(archive, &stage);
        let _ = fs::remove_dir_all(&stage);
        out
    }

    fn place(&self, archive: &Path, stage: &Path) -> Result<PathBuf> {
        let invalid = || Error::new("Arşiv geçersiz.");
        let file = fs::File::open(archive).map_err(|_| invalid())?;
        // iki kütüphane de klasör dışına yazmaya çalışan girdileri reddeder
        if archive.extension().is_some_and(|e| e == "zip") {
            zip::ZipArchive::new(file).and_then(|mut z| z.extract(stage)).map_err(|_| invalid())?;
        } else {
            tar::Archive::new(GzDecoder::new(file)).unpack(stage).map_err(|_| invalid())?;
        }
        let tops: Vec<PathBuf> = below(stage, 1).into_iter().filter(|p| p.is_dir()).collect();
        let [top] = tops.as_slice() else { return Err(invalid()) };
        exe_in(top).ok_or_else(invalid)?;
        let target = self.dir.join(top.file_name().ok_or_else(invalid)?);
        // aynı sürüm zaten varsa kenara alınır; alınamıyorsa kullanımdadır, yani çalışıyordur
        let old = stage.join("eski");
        if target.exists() && fs::rename(&target, &old).is_err() {
            return exe_in(&target).ok_or_else(invalid);
        }
        fs::rename(top, &target).map_err(|e| Error::new("İndirme başarısız: {e}").with("e", e))?;
        exe_in(&target).ok_or_else(invalid)
    }
}

fn tempdir_in(dir: &Path) -> std::io::Result<PathBuf> {
    let p = dir.join(format!(".extract-{}", crate::util::short_id()));
    fs::create_dir_all(&p)?;
    Ok(p)
}

/// Bağımsız kurulumlar Minecraft Launcher'ınkinden önce gelir; sonra gereken sürüme en yakın olan.
fn pick(all: Vec<Java>, required: Option<u32>) -> Option<Java> {
    let need = required.unwrap_or(0);
    all.into_iter().filter(|j| j.major >= need).min_by_key(|j| (j.source == Source::Minecraft, j.major - need))
}

/// Sunucu başlamadan önce bakılan: gereken sürüm ve seçili Java. Bedrock Java kullanmaz (`None`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Need {
    pub required: Option<u32>,
    pub selected: Option<(PathBuf, u32)>,
}

impl Need {
    /// Seçili Java var ve yeterli mi? Gereken sürüm bilinmiyorsa herhangi bir Java yeterlidir.
    pub fn is_met(&self) -> bool {
        self.selected.as_ref().is_some_and(|(_, v)| self.required.is_none_or(|r| *v >= r))
    }
}

pub fn check(p: &ServerProfile) -> Option<Need> {
    let (path, jar) = (p.path(), p.text("jar_name"));
    if bedrock::is_bedrock(&path) {
        return None;
    }
    let required = if detect::is_proxy(&path) || jar.to_lowercase().contains("velocity") {
        Some(21) // Velocity 3.4+
    } else {
        required(&mc_version(&path, &jar))
    };
    let selected = resolve(&p.text("java_path")).and_then(|e| info(&e).map(|(v, _, _)| (e, v)));
    Some(Need { required, selected })
}

// ------------------------------------------------------------------ Temurin
struct Package {
    name: String,
    url: String,
    check: Check,
}

fn package(net: &Net, major: u32) -> Result<Package> {
    let missing = || Error::new("Bu bilgisayar için Java {major} bulunamadı.").with("major", major);
    let arch = match env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "aarch64",
        _ => return Err(missing()),
    };
    let os = match env::consts::OS {
        "windows" => "windows",
        "macos" => "mac",
        "linux" if Path::new("/etc/alpine-release").exists() => "alpine-linux",
        "linux" => "linux",
        _ => return Err(missing()), // Android'de Temurin çalışmaz: Termux'ta "pkg install openjdk-21"
    };
    for kind in ["jre", "jdk"] {
        let url = format!(
            "https://api.adoptium.net/v3/assets/latest/{major}/hotspot?architecture={arch}&image_type={kind}&os={os}&vendor=eclipse"
        );
        let v = net.json(&url).map_err(|e| Error::new("Java sürüm listesi alınamadı: {error}").with("error", e))?;
        for p in v.as_array().into_iter().flatten().map(|i| &i["binary"]["package"]) {
            let t = |k: &str| p[k].as_str().unwrap_or("");
            let (name, url, sum) = (t("name"), t("link"), t("checksum"));
            let known = name.ends_with(".zip") || name.ends_with(".tar.gz");
            if known && !name.contains(['/', '\\']) && !url.is_empty() && !sum.is_empty() {
                return Ok(Package { name: name.into(), url: url.into(), check: Check::sha256(sum) });
            }
        }
    }
    Err(missing())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_closest_and_avoids_launcher() {
        let j = |major: u32, source| Java {
            path: major.to_string().into(),
            major,
            version: String::new(),
            vendor: String::new(),
            source,
        };
        let all = vec![j(25, Source::System), j(21, Source::Minecraft), j(21, Source::Path), j(17, Source::System)];
        let got = |r| pick(all.clone(), r).map(|j| (j.major, j.source));
        assert_eq!(got(Some(21)), Some((21, Source::Path)));
        assert_eq!(got(Some(16)), Some((17, Source::System)));
        assert_eq!(got(Some(26)), None);
        assert_eq!(got(None), Some((17, Source::System)));
    }

    #[test]
    fn versions() {
        for (v, m) in [("1.8.0_402", Some(8)), ("21.0.5+11-LTS", Some(21)), ("25", Some(25)), ("x", None), ("", None)] {
            assert_eq!(major_of(v), m, "{v}");
        }
    }
}
