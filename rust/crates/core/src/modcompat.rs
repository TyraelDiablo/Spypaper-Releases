//! Mod uyumluluğu: desteklemediğini açıkça bildiren modlar sunucu başlamadan önce kapatılır (core/modcompat.py).
//!
//! Fabric yükleyicisi uyumsuz bir mod görünce sunucuyu hiç açmaz. Panelin kapattığı modlar mods/ içindeki
//! `.spypaper_autodisabled.json`a yazılır ve yeniden uyumlu olunca yalnızca onlar açılır; kullanıcının kapattığı modlara
//! dokunulmaz. Aralığı okunamayan mod olduğu gibi bırakılır.
use crate::util::{read_text, write_atomic};
use regex::Regex;
use serde_json::{json, Map, Value};
use std::cmp::Ordering;
use std::fs;
use std::io::Read;
use std::path::Path;
use std::sync::LazyLock;

const RECORD: &str = ".spypaper_autodisabled.json";
const OFF: &str = ".disabled";

// ------------------------------------------------------------------ sürüm karşılaştırma
#[derive(Debug, Clone, PartialEq, Eq)]
enum Part {
    Number(u64),
    Word(String),
}

impl Part {
    fn cmp(&self, o: &Part) -> Ordering {
        match (self, o) {
            (Part::Number(a), Part::Number(b)) => a.cmp(b),
            _ => self.text().cmp(&o.text()),
        }
    }

    fn text(&self) -> String {
        match self {
            Part::Number(n) => n.to_string(),
            Part::Word(w) => w.clone(),
        }
    }
}

/// "26.4-rc.2" -> ([26, 4, 0], [rc, 2]); kararlı sürümde ikinci kısım boştur.
fn parse(v: &str) -> ([u64; 3], Vec<Part>) {
    let v = v.trim().trim_start_matches('v');
    let (core, pre) = v.split_once('-').unwrap_or((v, ""));
    let digits = core.split(|c: char| !c.is_ascii_digit()).filter(|x| !x.is_empty());
    let mut nums = [0; 3];
    for (slot, x) in nums.iter_mut().zip(digits) {
        *slot = x.parse().unwrap_or(0);
    }
    let part = |p: &str| p.parse().map_or_else(|_| Part::Word(p.to_owned()), Part::Number);
    (nums, pre.split(['.', '-']).filter(|p| !p.is_empty()).map(part).collect())
}

fn compare(a: &str, b: &str) -> Ordering {
    let ((na, pa), (nb, pb)) = (parse(a), parse(b));
    let pre = match (pa.is_empty(), pb.is_empty()) {
        (true, true) => Ordering::Equal,
        (true, false) => Ordering::Greater, // kararlı sürüm aynı numaralı ön sürümden büyüktür
        (false, true) => Ordering::Less,
        _ => pa.iter().zip(&pb).map(|(x, y)| x.cmp(y)).find(|o| o.is_ne()).unwrap_or(pa.len().cmp(&pb.len())),
    };
    na.cmp(&nb).then(pre)
}

/// `mc`, `v`nin `i`. numarası bir artmış halinden (onun ön sürümleri dahil) küçük mü?
fn below_next(mc: &str, v: &str, i: usize) -> bool {
    let (now, mut next) = (parse(mc).0, parse(v).0);
    next[i] += 1;
    next[i + 1..].fill(0);
    now < next
}

// ------------------------------------------------------------------ Fabric / Quilt
/// Tek koşul (">=26.1", "~26.3", "1.21.x", "*"); anlaşılamazsa `None`.
fn fabric_condition(text: &str, mc: &str) -> Option<bool> {
    if matches!(text, "" | "*") {
        return Some(true);
    }
    let op = [">=", "<=", ">", "<", "=", "~", "^"].into_iter().find(|o| text.starts_with(o)).unwrap_or("");
    let ver = text[op.len()..].trim();
    if ver.contains(['$', '{']) {
        return None;
    }
    let joker = |p: &str| matches!(p, "x" | "X" | "*");
    if ver.split('.').any(joker) {
        let fixed = ver.split('-').next()?.split('.').filter(|p| !joker(p));
        let fixed: Vec<u64> = fixed.map(|p| p.parse().ok()).collect::<Option<_>>()?;
        return Some(parse(mc).0.get(..fixed.len())? == fixed);
    }
    if !ver.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let c = compare(mc, ver);
    Some(match op {
        ">=" => c.is_ge(),
        "<=" => c.is_le(),
        ">" => c.is_gt(),
        "<" => c.is_lt(),
        "~" => c.is_ge() && below_next(mc, ver, 1),
        "^" => c.is_ge() && below_next(mc, ver, 0),
        _ => c.is_eq(),
    })
}

/// Seçeneklerden biri yeter; bir seçenekteki (boşlukla ayrılmış) koşulların hepsi gerekir.
fn fabric_supports(options: &[String], mc: &str) -> Option<bool> {
    let mut unknown = false;
    for o in options {
        let all: Vec<Option<bool>> = o.split_whitespace().map(|c| fabric_condition(c, mc)).collect();
        if all.iter().all(|r| *r == Some(true)) {
            return Some(true);
        }
        unknown |= all.contains(&None) && !all.contains(&Some(false));
    }
    (!unknown).then_some(false)
}

// ------------------------------------------------------------------ Forge / NeoForge
/// Maven aralığı: "[26.3,26.4)", "[26.3]", "[1.20,1.21),[26.1,)". Parantezsiz sürüm Maven'da yalnızca öneridir.
fn maven_supports(range: &str, mc: &str) -> Option<bool> {
    static PART: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([\[(])([^\])]*)([\])])").unwrap());
    let range = range.trim();
    if !range.starts_with(['[', '(']) || range.contains(['$', '{']) || !PART.is_match(range) {
        return None;
    }
    Some(PART.captures_iter(range).any(|c| {
        let Some((lo, hi)) = c[2].split_once(',') else {
            return !c[2].trim().is_empty() && compare(mc, c[2].trim()).is_eq();
        };
        let (lo, hi) = (lo.trim(), hi.trim());
        let above = lo.is_empty() || compare(mc, lo).is_gt() || (&c[1] == "[" && compare(mc, lo).is_eq());
        above && (hi.is_empty() || compare(mc, hi).is_lt() || (&c[3] == "]" && compare(mc, hi).is_eq()))
    }))
}

// ------------------------------------------------------------------ jar okuma
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Requirement {
    Fabric(Vec<String>),
    Maven(String),
}

impl std::fmt::Display for Requirement {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Requirement::Fabric(v) => f.write_str(&v.join(" || ")),
            Requirement::Maven(r) => f.write_str(r),
        }
    }
}

impl Requirement {
    /// Bilinmiyorsa `None`.
    pub fn supports(&self, mc: &str) -> Option<bool> {
        match self {
            Requirement::Fabric(v) => fabric_supports(v, mc),
            Requirement::Maven(r) => maven_supports(r, mc),
        }
    }
}

fn fabric(v: &Value) -> Option<Requirement> {
    let list = match v {
        Value::String(s) => vec![s.clone()],
        Value::Array(a) => a.iter().map(|x| x.as_str().map(str::to_owned)).collect::<Option<_>>()?,
        _ => return None,
    };
    (!list.is_empty() && list != [""]).then_some(Requirement::Fabric(list))
}

fn maven(text: &str) -> Option<Requirement> {
    let t: toml::Table = text.parse().ok()?;
    let mut all = t.get("dependencies")?.as_table()?.values().filter_map(|v| v.as_array()).flatten();
    let needs = |d: &&toml::Value| {
        let s = |k: &str| d.get(k).and_then(|v| v.as_str()).map(str::to_lowercase);
        s("modId").as_deref() == Some("minecraft")
            && d.get("mandatory").and_then(|v| v.as_bool()) != Some(false)
            && s("type").is_none_or(|t| t == "required" || t.is_empty())
    };
    let range = all.find(needs)?.get("versionRange").and_then(|v| v.as_str()).unwrap_or("");
    Some(Requirement::Maven(range.to_owned()))
}

/// Modun bildirdiği Minecraft sürümü.
pub fn requirement(jar: &Path) -> Option<Requirement> {
    let mut z = zip::ZipArchive::new(fs::File::open(jar).ok()?).ok()?;
    let mut read = |name: &str| {
        let mut raw = Vec::new();
        z.by_name(name).ok()?.take(4 * 1024 * 1024).read_to_end(&mut raw).ok()?;
        Some(String::from_utf8_lossy(&raw).into_owned())
    };
    // bazı modlar metin içine kaçışsız satır sonu koyar
    let parse = |t: String| serde_json::from_str::<Value>(&t.replace(['\r', '\n', '\t'], " ")).ok();
    if let Some(t) = read("fabric.mod.json") {
        return fabric(&parse(t)?["depends"]["minecraft"]);
    }
    if let Some(v) = read("quilt.mod.json").and_then(parse) {
        let all = v["quilt_loader"]["depends"].as_array().cloned().unwrap_or_default();
        if let Some(d) = all.iter().find(|d| d["id"] == "minecraft") {
            return fabric(&d["versions"]);
        }
    }
    ["META-INF/neoforge.mods.toml", "META-INF/mods.toml"].into_iter().find_map(&mut read).and_then(|t| maven(&t))
}

// ------------------------------------------------------------------ klasör
/// Panelin kapattığı modlar: dosya adı (.jar) -> {"mc", "range"}.
pub fn auto_disabled(folder: &Path) -> Map<String, Value> {
    let text = read_text(&folder.join(RECORD)).unwrap_or_default();
    serde_json::from_str(&text).unwrap_or_default()
}

fn save(folder: &Path, rec: &Map<String, Value>) {
    let file = folder.join(RECORD);
    let done = match rec.is_empty() {
        true if !file.exists() => Ok(()),
        true => fs::remove_file(file),
        false => write_atomic(&file, json!(rec).to_string().as_bytes()),
    };
    if let Err(e) = done {
        eprintln!("[mod uyumu] {e}");
    }
}

/// (mod, bildirdiği aralık)
pub type Change = (String, String);

/// Uyumsuzları kapatır, panelin kapatıp yeniden uyumlu olanları açar; (kapatılanlar, açılanlar).
pub fn check(folder: &Path, mc: &str) -> (Vec<Change>, Vec<Change>) {
    let (mut off, mut on) = (Vec::new(), Vec::new());
    let Ok(dir) = fs::read_dir(folder) else { return (off, on) };
    if mc.is_empty() {
        return (off, on);
    }
    let mut rec = auto_disabled(folder);
    let mut names: Vec<String> = dir.flatten().filter_map(|e| e.file_name().into_string().ok()).collect();
    names.sort_by_key(|n| n.to_lowercase());
    for name in names {
        let low = name.to_lowercase();
        let path = folder.join(&name);
        if low.ends_with(".jar") {
            // panel kapatmış, kullanıcı geri açmış: o sürümde dokunulmaz, sürüm değişince yeniden bakılır
            if let Some(r) = rec.get_mut(&name).filter(|r| r["mc"] == mc) {
                r["kept"] = true.into();
                continue;
            }
            rec.remove(&name);
            let Some(r) = requirement(&path).filter(|r| r.supports(mc) == Some(false)) else { continue };
            if fs::rename(&path, folder.join(format!("{name}{OFF}"))).is_ok() {
                rec.insert(name.clone(), json!({"mc": mc, "range": r.to_string()}));
                off.push((name, r.to_string()));
            }
        } else if low.ends_with(".jar.disabled") {
            let jar = name[..name.len() - OFF.len()].to_owned();
            if !rec.contains_key(&jar) || folder.join(&jar).exists() {
                continue; // kullanıcı kendisi kapatmış
            }
            let Some(r) = requirement(&path).filter(|r| r.supports(mc) == Some(true)) else { continue };
            if fs::rename(&path, folder.join(&jar)).is_ok() {
                rec.remove(&jar);
                on.push((jar, r.to_string()));
            }
        }
    }
    // silinen modların kayıtları
    rec.retain(|name, _| folder.join(name).exists() || folder.join(format!("{name}{OFF}")).exists());
    save(folder, &rec);
    (off, on)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn jar(path: &Path, file: &str, text: &str) {
        let mut z = zip::ZipWriter::new(fs::File::create(path).unwrap());
        z.start_file(file, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(text.as_bytes()).unwrap();
        z.finish().unwrap();
    }

    #[test]
    fn only_the_panels_own_changes_are_undone() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path();
        let names = || {
            let mut v: Vec<String> =
                fs::read_dir(p).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
            v.retain(|n| n != RECORD);
            v.sort();
            v
        };
        jar(
            &p.join("eski.jar"),
            "fabric.mod.json",
            r#"{"depends": {"minecraft": "~1.21.4"}, "x": "a
b"}"#,
        );
        jar(&p.join("genel.jar"), "fabric.mod.json", r#"{"depends": {"minecraft": "*"}}"#);
        jar(
            &p.join("neo.jar"),
            "META-INF/neoforge.mods.toml",
            "[[dependencies.a]]\nmodId=\"minecraft\"\ntype=\"required\"\nversionRange=\"[1.21,1.22)\"\n",
        );
        jar(
            &p.join("istege.jar"),
            "META-INF/mods.toml",
            "[[dependencies.a]]\nmodId=\"minecraft\"\nmandatory=false\nversionRange=\"[1.12]\"\n",
        );
        jar(&p.join("elle.jar.disabled"), "fabric.mod.json", r#"{"depends": {"minecraft": ["1.21.4"]}}"#);
        fs::write(p.join("bozuk.jar"), "zip değil").unwrap();
        let (off, on) = check(p, "26.4");
        assert_eq!(off, [("eski.jar".into(), "~1.21.4".into()), ("neo.jar".into(), "[1.21,1.22)".into())]);
        assert!(on.is_empty());
        assert_eq!(auto_disabled(p)["eski.jar"], json!({"mc": "26.4", "range": "~1.21.4"}));
        // kullanıcı geri açarsa bu sürümde yeniden kapatılmaz
        fs::rename(p.join("eski.jar.disabled"), p.join("eski.jar")).unwrap();
        assert!(check(p, "26.4").0.is_empty() && p.join("eski.jar").exists());
        assert!(check(p, "26.4").0.is_empty());
        assert_eq!(check(p, "26.5").0.len(), 1); // yeni sürümde yeniden bakılır
        let (off, on) = check(p, "1.21.4");
        assert_eq!((off.len(), on.len()), (0, 2));
        assert_eq!(names(), ["bozuk.jar", "elle.jar.disabled", "eski.jar", "genel.jar", "istege.jar", "neo.jar"]);
        assert!(!p.join(RECORD).exists());
    }
}
