//! Modrinth: mod ve eklenti arama, kurma, güncelleme (api.modrinth.com/v2; giriş gerekmez). Dosyalar yalnızca
//! cdn.modrinth.com'dan iner ve SHA-512 ile doğrulanır.
use crate::modcompat::auto_disabled;
use crate::net::{Check, Net};
use crate::{Error, Result};
use serde_json::{json, Value};
use sha1::{Digest, Sha1};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

const API: &str = "https://api.modrinth.com/v2";
const CDN: &str = "https://cdn.modrinth.com/";
pub const PLUGIN_LOADERS: [&str; 6] = ["paper", "purpur", "spigot", "bukkit", "folia", "velocity"];
pub const MOD_LOADERS: [&str; 4] = ["fabric", "quilt", "forge", "neoforge"];
/// (Modrinth'teki ad, görünen ad)
pub const SORTS: [(&str, &str); 5] = [
    ("relevance", "En uygun"),
    ("downloads", "En çok indirilen"),
    ("follows", "En çok takip edilen"),
    ("updated", "Son güncellenen"),
    ("newest", "En yeni"),
];

type Progress<'a> = &'a mut dyn FnMut(u64, u64) -> bool;

fn fail(e: String) -> Error {
    if e.starts_with("HTTP 404") {
        Error::new("Modrinth'te bulunamadı.")
    } else if e.starts_with("HTTP 429") {
        Error::new("Modrinth çok fazla istek aldı; biraz bekleyip tekrar dene.")
    } else {
        Error::new("Modrinth'e ulaşılamadı: {e}").with("e", e)
    }
}

fn parse(raw: std::result::Result<Vec<u8>, String>) -> Result<Value> {
    raw.and_then(|b| serde_json::from_slice(&b).map_err(|e| e.to_string())).map_err(fail)
}

fn encode(s: &str) -> String {
    let keep = |b: u8| b.is_ascii_alphanumeric() || b"-_.~".contains(&b);
    s.bytes().map(|b| if keep(b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}

fn get(net: &Net, path: &str, query: &[(&str, String)]) -> Result<Value> {
    let q: Vec<String> = query.iter().map(|(k, v)| format!("{k}={}", encode(v))).collect();
    let url = if q.is_empty() { format!("{API}{path}") } else { format!("{API}{path}?{}", q.join("&")) };
    parse(net.bytes(&url, Duration::from_secs(15)))
}

fn post(net: &Net, path: &str, body: &Value) -> Result<Value> {
    parse(net.post(&format!("{API}{path}"), body))
}

/// Sunucuya göre arama: (proje türü, yükleyiciler).
pub fn context(software: &str, modded: bool) -> (&'static str, Vec<&'static str>) {
    let s = software.to_lowercase();
    if let Some(l) = MOD_LOADERS.into_iter().find(|l| *l == s) {
        return ("mod", vec![l]);
    }
    match s.as_str() {
        _ if modded => ("mod", vec!["fabric"]),
        "velocity" => ("plugin", vec!["velocity"]),
        "folia" => ("plugin", vec!["folia"]),
        "paper" | "purpur" => ("plugin", vec!["paper", "purpur", "spigot", "bukkit"]),
        "spigot" | "bukkit" => ("plugin", vec!["spigot", "bukkit"]),
        _ => ("plugin", vec!["paper", "spigot", "bukkit"]),
    }
}

#[derive(Debug, Clone, Default)]
pub struct Query {
    pub text: String,
    pub kind: String,
    /// Boşsa bütün Minecraft sürümleri.
    pub version: String,
    pub loaders: Vec<String>,
    pub sort: String,
    pub offset: u64,
}

/// (sonuçlar, toplam)
pub fn search(net: &Net, q: &Query) -> Result<(Vec<Value>, u64)> {
    let mut facets = vec![vec![format!("project_type:{}", q.kind)]];
    if !q.version.is_empty() {
        facets.push(vec![format!("versions:{}", q.version)]);
    }
    if !q.loaders.is_empty() {
        facets.push(q.loaders.iter().map(|l| format!("categories:{l}")).collect());
    }
    if q.kind == "mod" {
        facets.push(vec!["server_side!=unsupported".into()]); // yalnızca istemci modları sunucuya kurulmasın
    }
    let sort = if SORTS.iter().any(|(k, _)| *k == q.sort) { q.sort.as_str() } else { "relevance" };
    let v = get(
        net,
        "/search",
        &[
            ("query", q.text.trim().chars().take(100).collect()),
            ("facets", json!(facets).to_string()),
            ("index", sort.into()),
            ("offset", q.offset.to_string()),
            ("limit", "20".into()),
        ],
    )?;
    let s = |h: &Value, k: &str| h[k].as_str().unwrap_or("").to_owned();
    let hit = |h: &Value| {
        let icon = s(h, "icon_url");
        json!({
            "id": s(h, "project_id"), "slug": s(h, "slug"), "title": s(h, "title"), "description": s(h, "description"),
            "author": s(h, "author"), "downloads": h["downloads"].as_u64().unwrap_or(0),
            "icon": if icon.starts_with(CDN) { icon } else { String::new() },
            "server_side": s(h, "server_side"), "client_side": s(h, "client_side"), "license": s(h, "license"),
            "type": s(h, "project_type"),
        })
    };
    let hits = v["hits"].as_array().into_iter().flatten().map(hit).collect();
    Ok((hits, v["total_hits"].as_u64().unwrap_or(0)))
}

#[derive(Debug, Clone)]
pub struct Version {
    pub id: String,
    pub project: String,
    pub number: String,
    /// release | beta | alpha
    pub kind: String,
    pub game_versions: Vec<String>,
    pub date: String,
    pub file: String,
    pub size: u64,
    url: String,
    check: Check,
    /// Gerekli bağımlılıkların projeleri.
    pub deps: Vec<String>,
}

fn is_id(s: &str) -> bool {
    (1..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// Modrinth'ten gelse de dosya adı temizlenir: klasör dışını gösteremez, yalnızca .jar olur.
fn safe_file(name: &str) -> Option<String> {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("");
    let ok = |c: char| c.is_ascii_alphanumeric() || "._+-() []".contains(c);
    let clean: String = base.chars().map(|c| if ok(c) { c } else { '_' }).collect();
    let clean = clean.trim_matches([' ', '.']).to_owned();
    (clean.len() <= 150 && clean.to_lowercase().ends_with(".jar")).then_some(clean)
}

fn version(v: &Value) -> Option<Version> {
    let s = |v: &Value, k: &str| v[k].as_str().unwrap_or("").to_owned();
    let files = v["files"].as_array()?;
    let f = files.iter().find(|f| f["primary"] == true).or(files.first())?;
    let (sha512, sha1) = (s(&f["hashes"], "sha512"), s(&f["hashes"], "sha1"));
    let deps = v["dependencies"].as_array().into_iter().flatten();
    Some(Version {
        id: s(v, "id"),
        project: s(v, "project_id"),
        number: s(v, "version_number"),
        kind: s(v, "version_type"),
        game_versions: v["game_versions"].as_array()?.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect(),
        date: s(v, "date_published").chars().take(10).collect(),
        file: safe_file(&s(f, "filename"))?,
        size: f["size"].as_u64().unwrap_or(0),
        url: Some(s(f, "url")).filter(|u| u.starts_with(CDN))?,
        check: if sha512.is_empty() { Check::sha1(&sha1) } else { Check::sha512(&sha512) },
        deps: deps
            .filter(|d| d["dependency_type"] == "required")
            .map(|d| s(d, "project_id"))
            .filter(|d| is_id(d))
            .collect(),
    })
}

/// Kaynak paketinin sürümleri; sunucuya adresi ve SHA-1 özeti yazılır.
pub fn resource_packs(net: &Net, project: &str, mc: &str) -> Result<Vec<Value>> {
    if !is_id(project) {
        return Err(Error::new("Modrinth'te bulunamadı."));
    }
    let q = [("game_versions", json!([mc]).to_string())];
    let v = get(net, &format!("/project/{project}/version"), if mc.is_empty() { &[] } else { &q })?;
    let one = |v: &Value| {
        let files = v["files"].as_array()?;
        let f = files.iter().find(|f| f["primary"] == true).or(files.first())?;
        f["url"].as_str().filter(|u| u.starts_with(CDN))?;
        let date: String = v["date_published"].as_str().unwrap_or("").chars().take(10).collect();
        Some(
            json!({"id": v["id"], "number": v["version_number"], "kind": v["version_type"], "mc": v["game_versions"], "date": date,
            "file": f["filename"], "size": f["size"], "url": f["url"], "sha1": f["hashes"]["sha1"]}),
        )
    };
    Ok(v.as_array().into_iter().flatten().filter_map(one).take(200).collect())
}

/// Projenin sürümleri, en yeni önce.
pub fn versions(net: &Net, project: &str, loaders: &[String], mc: &str) -> Result<Vec<Version>> {
    if !is_id(project) {
        return Err(Error::new("Modrinth'te bulunamadı."));
    }
    let mut q = Vec::new();
    if !loaders.is_empty() {
        q.push(("loaders", json!(loaders).to_string()));
    }
    if !mc.is_empty() {
        q.push(("game_versions", json!([mc]).to_string()));
    }
    let v = get(net, &format!("/project/{project}/version"), &q)?;
    Ok(v.as_array().into_iter().flatten().filter_map(version).collect())
}

fn sha1_of(path: &Path) -> Option<String> {
    let (mut f, mut h, mut buf) = (fs::File::open(path).ok()?, Sha1::new(), vec![0; 256 * 1024]);
    loop {
        match f.read(&mut buf).ok()? {
            0 => break,
            n => h.update(&buf[..n]),
        }
    }
    Some(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Klasördeki dosyalar: SHA-1 -> yol. Yalnızca özetler gönderilir; kullanıcının kapattığı modlar alınmaz.
fn hashes(folder: &Path) -> HashMap<String, PathBuf> {
    let auto = auto_disabled(folder);
    let wanted = |n: &str| {
        let low = n.to_lowercase();
        low.ends_with(".jar") || low.strip_suffix(".disabled").is_some_and(|_| auto.contains_key(&n[..n.len() - 9]))
    };
    let all = fs::read_dir(folder).into_iter().flatten().flatten();
    let all = all.filter(|e| e.file_name().to_str().is_some_and(wanted));
    all.filter_map(|e| Some((sha1_of(&e.path())?, e.path()))).collect()
}

fn known(net: &Net, files: &HashMap<String, PathBuf>) -> Result<Value> {
    if files.is_empty() {
        return Ok(json!({}));
    }
    post(net, "/version_files", &json!({"hashes": files.keys().collect::<Vec<_>>(), "algorithm": "sha1"}))
}

/// Klasördeki dosyalardan Modrinth'te bulunanlar: ad -> (proje, sürüm).
pub fn identify(net: &Net, folder: &Path) -> Result<HashMap<String, (String, String)>> {
    let files = hashes(folder);
    let all = known(net, &files)?;
    let row = |(h, p): (&String, &PathBuf)| {
        let id = |k: &str| all[h][k].as_str().map(str::to_owned);
        Some((p.file_name()?.to_str()?.to_owned(), (id("project_id")?, id("id")?)))
    };
    Ok(files.iter().filter_map(row).collect())
}

/// Kimliği bilinen tek sürümü (bağımlılıkları olmadan) indirir; dosyanın adı.
pub fn install_exact(net: &Net, folder: &Path, id: &str) -> Result<String> {
    let missing = || Error::new("Modrinth'te bulunamadı.");
    if !is_id(id) {
        return Err(missing());
    }
    let v = version(&get(net, &format!("/version/{id}"), &[])?).ok_or_else(missing)?;
    net.download(&v.url, &folder.join(&v.file), &v.check, &mut |_, _| true)?;
    Ok(v.file)
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Installed {
    pub files: Vec<String>,
    /// Uygun sürümü bulunamayan bağımlılıklar.
    pub missing: Vec<String>,
}

/// Sürümü ve gerekli bağımlılıklarını (onların da bağımlılıklarını) kurar. Aynı projenin eski dosyasının yerine geçer;
/// kurulu bağımlılıklara dokunulmaz.
pub fn install(
    net: &Net,
    folder: &Path,
    v: &Version,
    loaders: &[String],
    mc: &str,
    progress: Progress,
) -> Result<Installed> {
    fs::create_dir_all(folder).map_err(|e| Error::new("İndirme başarısız: {e}").with("e", e))?;
    let files = hashes(folder);
    let here = known(net, &files)?;
    let owner = |h: &String| here[h]["project_id"].as_str().map(str::to_owned);
    let mut old: HashMap<String, PathBuf> = files.iter().filter_map(|(h, p)| Some((owner(h)?, p.clone()))).collect();
    let mut seen: HashSet<String> = old.keys().cloned().collect();
    seen.insert(v.project.clone());
    let mut out = Installed::default();
    let mut queue = VecDeque::from([v.clone()]);
    while let Some(v) = queue.pop_front() {
        let dest = folder.join(&v.file);
        net.download(&v.url, &dest, &v.check, progress)?;
        if let Some(p) = old.remove(&v.project).filter(|p| *p != dest) {
            fs::remove_file(p).map_err(|e| Error::new("İşlem başarısız: {e}").with("e", e))?;
        }
        out.files.push(v.file.clone());
        for d in v.deps {
            if !seen.insert(d.clone()) {
                continue;
            }
            match versions(net, &d, loaders, mc)?.into_iter().next() {
                Some(next) => queue.push_back(next),
                None => {
                    let p = get(net, &format!("/project/{d}"), &[]).unwrap_or_default();
                    out.missing.push(p["title"].as_str().unwrap_or(&d).to_owned());
                }
            }
        }
    }
    Ok(out)
}

#[derive(Debug, Clone)]
pub struct Update {
    path: PathBuf,
    /// Yüklü dosyanın adı.
    pub name: String,
    pub current: String,
    new: Version,
}

impl Update {
    pub fn latest(&self) -> &str {
        &self.new.number
    }
}

/// Yüklü dosyalardan uyumlu daha yeni sürümü olanlar. Modrinth'te olmayan dosyalar atlanır.
pub fn updates(net: &Net, folder: &Path, loaders: &[String], mc: &str) -> Result<Vec<Update>> {
    let files = hashes(folder);
    if files.is_empty() {
        return Ok(Vec::new());
    }
    let now = known(net, &files)?;
    let mut body = json!({"hashes": files.keys().collect::<Vec<_>>(), "algorithm": "sha1", "loaders": loaders});
    if !mc.is_empty() {
        body["game_versions"] = json!([mc]);
    }
    let latest = post(net, "/version_files/update", &body)?;
    let mut out: Vec<Update> = files
        .into_iter()
        .filter_map(|(h, path)| {
            let (cur, new) = (now.get(&h)?, latest.get(&h)?);
            // "update" bazen eski bir sürüm önerir (ör. yüklü olan başka bir sürüm için yayınlanmışsa)
            let newer = new["date_published"].as_str()? > cur["date_published"].as_str().unwrap_or("");
            let wrong = !cur["game_versions"].as_array().is_some_and(|v| mc.is_empty() || v.iter().any(|x| x == mc));
            if new["id"] == cur["id"] || !(newer || wrong) {
                return None;
            }
            let name = path.file_name()?.to_str()?.to_owned();
            Some(Update { path, name, current: cur["version_number"].as_str()?.to_owned(), new: version(new)? })
        })
        .collect();
    out.sort_by_key(|u| u.name.to_lowercase());
    Ok(out)
}

/// Yeni sürümü indirir; doğrulanınca eskisi silinir.
pub fn update(net: &Net, folder: &Path, u: &Update, progress: Progress) -> Result<()> {
    let dest = folder.join(&u.new.file);
    net.download(&u.new.url, &dest, &u.new.check, progress)?;
    if dest != u.path {
        fs::remove_file(&u.path).map_err(|e| Error::new("İşlem başarısız: {e}").with("e", e))?;
    }
    Ok(())
}
