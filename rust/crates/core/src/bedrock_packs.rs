//! Bedrock add-on'ları: davranış ve kaynak paketleri (core/bedrock_packs.py).
//! Açık paketler `worlds/<dünya>/world_behavior_packs.json` ve `world_resource_packs.json`da durur; üstteki önceliklidir.
use crate::bedrock::level_name;
use crate::error::{Error, Result};
use crate::util::{random_bytes, read_text, write_atomic};
use regex::Regex;
use serde::Serialize;
use serde_json::{json, Value};
use std::fs;
use std::io::{self, Read, Seek};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use walkdir::WalkDir;
use zip::ZipArchive;

/// (tür, klasör, dünyadaki liste)
const KINDS: [(&str, &str, &str); 2] = [
    ("behavior", "behavior_packs", "world_behavior_packs.json"),
    ("resource", "resource_packs", "world_resource_packs.json"),
];
/// Marketplace paketlerinin `contents.json` başlığı: hesaba bağlı olarak şifrelidir, sunucuda açılamaz.
const ENCRYPTED: [u8; 4] = [0xfc, 0xb9, 0xcf, 0x9b];
/// Zip bombasına karşı: bir paketin açılmış hâli.
const MAX_UNPACKED: u64 = 1024 * 1024 * 1024;

#[derive(Debug, Clone, Default, Serialize)]
pub struct Pack {
    /// Sunucu klasörüne göre yer: "behavior_packs/ad"
    pub id: String,
    pub kind: &'static str,
    pub name: String,
    pub uuid: String,
    pub version: [u64; 3],
    pub description: String,
    /// Gerekli paketler (uuid) arasında sunucuda olmayanlar.
    pub missing: Vec<String>,
    #[serde(skip)]
    needs: Vec<String>,
    pub encrypted: bool,
    pub broken: bool,
    /// development_* klasöründe
    pub dev: bool,
    pub beta: bool,
    pub builtin: bool,
    pub min_engine: String,
    /// Dünyada açıksa 1'den başlayan sırası.
    pub order: Option<usize>,
}

impl Pack {
    /// Spypaper'ın yazdığı paket.
    pub(crate) fn own(kind: &'static str, uuid: String, version: [u64; 3]) -> Self {
        Self { kind, uuid, version, ..Self::default() }
    }
}

fn fail(e: io::Error) -> Error {
    Error::new("İşlem başarısız: {e}").with("e", e)
}

/// `manifest.json`: yorumlar (`//`, `/* */`) ve sondaki virgüller hoş görülür.
fn lenient(text: &str) -> Option<Value> {
    let text = text.trim_start_matches('\u{feff}');
    if let Ok(v) = serde_json::from_str(text) {
        return Some(v);
    }
    let (mut out, mut rest) = (String::with_capacity(text.len()), text);
    while let Some(c) = rest.chars().next() {
        if c == '"' {
            let mut escaped = false;
            let end = rest[1..].find(|c| {
                let stop = c == '"' && !escaped;
                escaped = c == '\\' && !escaped;
                stop
            })?;
            out.push_str(&rest[..end + 2]);
            rest = &rest[end + 2..];
        } else if rest.starts_with("//") {
            rest = rest.find('\n').map_or("", |i| &rest[i..]);
        } else if rest.starts_with("/*") {
            rest = rest.find("*/").map_or("", |i| &rest[i + 2..]);
        } else {
            if "]}".contains(c) {
                let n = out.trim_end().len();
                if out[..n].ends_with(',') {
                    out.truncate(n - 1);
                }
            }
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    serde_json::from_str(&out).ok()
}

fn read_json(path: &Path) -> Option<Value> {
    lenient(&read_text(path).ok()?)
}

fn version(v: &Value) -> [u64; 3] {
    let parts: Vec<u64> = match v {
        Value::Array(a) => a.iter().map(|x| x.as_u64().unwrap_or(0)).collect(),
        Value::String(s) => s.split(|c: char| !c.is_ascii_digit()).filter_map(|x| x.parse().ok()).collect(),
        _ => Vec::new(),
    };
    std::array::from_fn(|i| parts.get(i).copied().unwrap_or(0))
}

fn encrypted(folder: &Path) -> bool {
    let mut head = [0; 4];
    fs::File::open(folder.join("contents.json")).is_ok_and(|mut f| f.read_exact(&mut head).is_ok()) && head == ENCRYPTED
}

/// "behavior" | "resource" | sunucuya kurulamayan başka bir tür
fn kind_of(manifest: &Value) -> &'static str {
    let modules = manifest["modules"].as_array().into_iter().flatten();
    let types: Vec<String> = modules.filter_map(|m| m["type"].as_str()).map(str::to_lowercase).collect();
    let has = |k: &str| types.iter().any(|t| t == k);
    match () {
        () if ["data", "script", "client_data", "javascript"].into_iter().any(has) => "behavior",
        () if has("resources") => "resource",
        () => "",
    }
}

fn info(server: &Path, folder: &Path, kind: &'static str, dev: bool) -> Pack {
    let dir = folder.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let rel = folder.strip_prefix(server).unwrap_or(folder);
    let id = rel.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>().join("/");
    let locked = encrypted(folder);
    let manifest = read_json(&folder.join("manifest.json")).filter(Value::is_object);
    let broken = manifest.is_none() && !locked;
    let m = manifest.unwrap_or_default();
    let (h, text) = (&m["header"], |v: &Value| v.as_str().unwrap_or("").to_owned());
    let deps = || m["dependencies"].as_array().into_iter().flatten();
    Pack {
        id,
        kind,
        name: Some(text(&h["name"])).filter(|n| !n.is_empty()).unwrap_or(dir),
        uuid: text(&h["uuid"]),
        version: version(&h["version"]),
        description: text(&h["description"]),
        missing: Vec::new(),
        needs: deps().filter_map(|d| d["uuid"].as_str()).map(str::to_owned).collect(),
        encrypted: locked,
        broken,
        dev,
        beta: deps().any(|d| !d["module_name"].is_null() && d["version"].as_str().is_some_and(|v| v.contains("beta"))),
        builtin: false,
        min_engine: match &h["min_engine_version"] {
            Value::Null => String::new(),
            v => version_text(&version(v)),
        },
        order: None,
    }
}

pub fn version_text(v: &[u64; 3]) -> String {
    format!("{}.{}.{}", v[0], v[1], v[2])
}

/// Bütün paketler: açık olanlar sırasıyla, sonra kapalılar ada göre.
pub fn list(server: &Path) -> Result<Vec<Pack>> {
    static BUILTIN: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)^(vanilla|chemistry|experimental|editor|server_|edu_|reflected)").unwrap());
    let meta = read_json(&server.join(".spypaper-bedrock.json")).unwrap_or_default();
    let listed = |id: &str| meta["builtin"].as_array().is_some_and(|a| a.iter().any(|x| x == id));
    let mut out = Vec::new();
    for (kind, base, _) in KINDS {
        let on = enabled(server, kind)?;
        let mut packs = Vec::new();
        for (base, dev) in [(base.to_owned(), false), (format!("development_{base}"), true)] {
            for e in fs::read_dir(server.join(&base)).into_iter().flatten().flatten() {
                let path = e.path();
                if !["manifest.json", "contents.json"].iter().any(|f| path.join(f).is_file()) {
                    continue;
                }
                let mut p = info(server, &path, kind, dev);
                p.builtin = !dev && (listed(&p.id) || BUILTIN.is_match(&e.file_name().to_string_lossy()));
                p.order = on.iter().position(|d| !p.uuid.is_empty() && d["pack_id"] == *p.uuid).map(|i| i + 1);
                packs.push(p);
            }
        }
        packs.sort_by_key(|p| (p.order.unwrap_or(usize::MAX), p.name.to_lowercase()));
        out.extend(packs);
    }
    let have: Vec<String> = out.iter().map(|p| p.uuid.clone()).collect();
    for p in &mut out {
        p.missing = std::mem::take(&mut p.needs).into_iter().filter(|u| !have.contains(u)).collect();
    }
    Ok(out)
}

pub fn find(server: &Path, id: &str) -> Result<Pack> {
    list(server)?.into_iter().find(|p| p.id == id).ok_or_else(|| Error::new("Paket bulunamadı."))
}

// ------------------------------------------------------------------ dünyada açık olanlar
fn world_file(server: &Path, kind: &str) -> Result<PathBuf> {
    let name = KINDS.iter().find(|k| k.0 == kind).map_or("", |k| k.2);
    Ok(server.join("worlds").join(level_name(server)?).join(name))
}

fn enabled(server: &Path, kind: &str) -> Result<Vec<Value>> {
    let all = read_json(&world_file(server, kind)?);
    Ok(all
        .as_ref()
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|d| d["pack_id"].is_string())
        .cloned()
        .collect())
}

fn write(server: &Path, kind: &str, items: &[Value]) -> Result<()> {
    let file = world_file(server, kind)?;
    fs::create_dir_all(file.parent().unwrap_or(server)).map_err(fail)?;
    write_atomic(&file, &serde_json::to_vec_pretty(items).unwrap_or_default()).map_err(fail)
}

/// Açar (listenin başına) ya da kapatır. Zaten açıksa yerinde kalır, sürümü güncellenir.
pub fn set_enabled(server: &Path, p: &Pack, on: bool) -> Result<()> {
    if on && (p.uuid.is_empty() || p.encrypted) {
        return Err(Error::new("Bu paket sunucuda açılamaz."));
    }
    let mut items = enabled(server, p.kind)?;
    let entry = json!({"pack_id": p.uuid, "version": p.version});
    match items.iter().position(|d| d["pack_id"] == *p.uuid) {
        Some(i) if on => items[i]["version"] = json!(p.version),
        Some(_) => items.retain(|d| d["pack_id"] != *p.uuid),
        None if on => items.insert(0, entry),
        None => return Ok(()),
    }
    write(server, p.kind, &items)
}

pub fn shift(server: &Path, p: &Pack, by: i64) -> Result<()> {
    let mut items = enabled(server, p.kind)?;
    if let Some(i) = items.iter().position(|d| d["pack_id"] == *p.uuid) {
        let to = (i as i64 + by).clamp(0, items.len() as i64 - 1) as usize;
        let x = items.remove(i);
        items.insert(to, x);
        write(server, p.kind, &items)?;
    }
    Ok(())
}

pub fn remove(server: &Path, p: &Pack) -> Result<()> {
    if p.builtin {
        return Err(Error::new("Bu paket oyunun kendi paketi; silinemez."));
    }
    set_enabled(server, p, false)?;
    fs::remove_dir_all(server.join(&p.id)).map_err(fail)
}

// ------------------------------------------------------------------ kurulum
struct Work(PathBuf);

impl Drop for Work {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn unpack(file: impl Read + Seek, to: &Path, left: &mut u64) -> Result<()> {
    let bad = |_| Error::new("Bu bir Bedrock paketi değil (.mcpack / .mcaddon olmalı).");
    let mut z = ZipArchive::new(file).map_err(bad)?;
    for i in 0..z.len() {
        let mut f = z.by_index(i).map_err(bad)?;
        // klasör dışına yazma girişimi atlanır
        let Some(path) = f.enclosed_name().map(|n| to.join(n)) else { continue };
        if f.is_dir() {
            fs::create_dir_all(path).map_err(fail)?;
            continue;
        }
        fs::create_dir_all(path.parent().unwrap_or(to)).map_err(fail)?;
        let mut out = fs::File::create(path).map_err(fail)?;
        let n = io::copy(&mut (&mut f).take(*left + 1), &mut out).map_err(fail)?;
        if n > *left {
            return Err(Error::new("Paket çok büyük (açılmış hali 1 GB'ı geçiyor)."));
        }
        *left -= n;
    }
    Ok(())
}

fn folder_name(name: &str, uuid: &str) -> String {
    static STYLE: LazyLock<Regex> = LazyLock::new(|| Regex::new("§.").unwrap());
    let name: String =
        STYLE.replace_all(name, "").chars().filter(|c| c.is_alphanumeric() || " _.-".contains(*c)).take(48).collect();
    let name = name.trim_matches([' ', '.']);
    let uuid: String = uuid.chars().filter(char::is_ascii_alphanumeric).take(8).collect();
    format!("{}_{uuid}", if name.is_empty() { "pack" } else { name })
}

/// `.mcpack` / `.mcaddon` / `.zip` kurar ve dünyada açar. Kurulanların adları.
pub fn install(server: &Path, file: &Path) -> Result<Vec<String>> {
    // aynı diskte açılır: paket klasörüne taşınması anlık olur
    let random: [u8; 4] = random_bytes();
    let work = Work(server.join(".spypaper").join(format!("pack-{:08x}", u32::from_le_bytes(random))));
    fs::create_dir_all(&work.0).map_err(fail)?;
    let mut left = MAX_UNPACKED;
    unpack(fs::File::open(file).map_err(fail)?, &work.0, &mut left)?;
    let files = |ext: &[&str]| -> Vec<PathBuf> {
        let all = WalkDir::new(&work.0).sort_by_file_name().into_iter().flatten().map(walkdir::DirEntry::into_path);
        all.filter(|p| p.extension().is_some_and(|e| ext.iter().any(|x| e.eq_ignore_ascii_case(x)))).collect()
    };
    // .mcaddon içinde .mcpack'ler olabilir
    for inner in files(&["mcpack", "mcaddon"]) {
        let to = inner.with_extension("x");
        fs::create_dir_all(&to).map_err(fail)?;
        unpack(fs::File::open(&inner).map_err(fail)?, &to, &mut left)?;
    }
    let mut dirs: Vec<PathBuf> = files(&["json"])
        .into_iter()
        .filter(|p| p.file_name().is_some_and(|n| n == "manifest.json"))
        .filter_map(|p| p.parent().map(Path::to_owned))
        .collect();
    dirs.sort_by_key(|d| d.components().count());
    let mut packs: Vec<PathBuf> = Vec::new();
    for d in dirs {
        // paketin içindeki paketler (alt klasörler) ayrı kurulmaz
        if !packs.iter().any(|p| d.starts_with(p)) {
            packs.push(d);
        }
    }
    if packs.is_empty() {
        return Err(Error::new("Paketin içinde manifest.json bulunamadı."));
    }
    // önce hepsi denetlenir; biri kurulamıyorsa hiçbiri kurulmaz
    let mut ready = Vec::new();
    for d in packs {
        if encrypted(&d) {
            return Err(Error::new(
                "Bu bir Marketplace paketi (şifreli). Bedrock sunucusu şifreli paketleri yükleyemez.",
            ));
        }
        let m = read_json(&d.join("manifest.json")).filter(Value::is_object);
        let m = m.ok_or_else(|| Error::new("manifest.json okunamadı."))?;
        if let Some(kind) = KINDS.iter().find(|k| k.0 == kind_of(&m)) {
            ready.push((d, m, kind));
        }
    }
    if ready.is_empty() {
        return Err(Error::new(
            "Pakette sunucuya kurulabilecek bir davranış ya da kaynak paketi yok (ör. yalnızca skin paketi).",
        ));
    }
    let mut names = Vec::new();
    for (from, m, (kind, base, _)) in ready {
        let text = |k: &str| m["header"][k].as_str().unwrap_or("").to_owned();
        let (to, manifest) =
            (server.join(base).join(folder_name(&text("name"), &text("uuid"))), from.join("manifest.json"));
        // sunucu yorumlu ya da sondaki virgüllü dosyayı okumaz: düz JSON'a çevrilir
        if read_text(&manifest).is_ok_and(|t| serde_json::from_str::<Value>(&t).is_err()) {
            write_atomic(&manifest, &serde_json::to_vec_pretty(&m).unwrap_or_default()).map_err(fail)?;
        }
        fs::create_dir_all(server.join(base)).map_err(fail)?;
        let old = work.0.join(format!("old-{}", names.len()));
        if to.exists() {
            fs::rename(&to, &old).map_err(fail)?; // aynı paketin eski sürümü
        }
        if let Err(e) = fs::rename(&from, &to) {
            let _ = fs::rename(&old, &to);
            return Err(fail(e));
        }
        let p = info(server, &to, kind, false);
        if !p.uuid.is_empty() {
            set_enabled(server, &p, true)?;
        }
        names.push(p.name);
    }
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};
    use zip::{write::SimpleFileOptions, ZipWriter};

    fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut z = ZipWriter::new(Cursor::new(Vec::new()));
        for (n, d) in files {
            z.start_file(*n, SimpleFileOptions::default()).unwrap();
            z.write_all(d).unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    fn manifest(name: &str, uuid: &str, kind: &str, v: &str) -> String {
        format!(
            r#"{{ // yorum
            "header": {{"name": "{name}", "uuid": "{uuid}", "version": {v}, "min_engine_version": [1, 21, 0], "url": "http://a/b"}},
            "modules": [{{"type": "{kind}"}},], /* son */
            "dependencies": [{{"uuid": "r"}}, {{"module_name": "@minecraft/server", "version": "2.0.0-beta"}}]
        }}"#
        )
    }

    #[test]
    fn addons_are_installed_ordered_and_removed() {
        let d = tempfile::tempdir().unwrap();
        let sp = d.path();
        fs::write(sp.join("server.properties"), "level-name=Dünya\n").unwrap();
        fs::create_dir_all(sp.join("behavior_packs/vanilla_1.21")).unwrap();
        fs::write(sp.join("behavior_packs/vanilla_1.21/manifest.json"), "{}").unwrap();
        let res =
            zip(&[("manifest.json", manifest("§aDoku", "r", "resources", "[1,2]").as_bytes()), ("a/x.png", b"1")]);
        let b = manifest("Davranış: 1", "b", "data", "\"1.4.2\"");
        let file = sp.join("x.mcaddon");
        let addon = zip(&[
            ("bp/manifest.json", b.as_bytes()),
            ("bp/sub/manifest.json", b"{}"),
            ("rp.mcpack", &res),
            ("../../k.txt", b"k"),
        ]);
        fs::write(&file, addon).unwrap();
        assert_eq!(install(sp, &file).unwrap(), ["Davranış: 1", "§aDoku"]);
        let all = list(sp).unwrap();
        let p = all.iter().find(|p| p.uuid == "b").unwrap();
        assert_eq!(
            (p.id.as_str(), p.version, p.beta, p.order),
            ("behavior_packs/Davranış 1_b", [1, 4, 2], true, Some(1))
        );
        assert!(p.missing.is_empty() && p.min_engine == "1.21.0");
        assert!(all.iter().any(|p| p.builtin && p.order.is_none()) && all.len() == 3);
        let plain = read_text(&sp.join(&p.id).join("manifest.json")).unwrap();
        assert!(serde_json::from_str::<Value>(&plain).is_ok() && plain.contains("http://a/b"));
        assert_eq!(fs::read_dir(sp.join(".spypaper")).unwrap().count(), 0);

        // yeni sürüm: yerinde kalır, eski dosyalar kalkar
        let second = manifest("İki", "c", "script", "[1,0,0]");
        fs::write(&file, zip(&[("manifest.json", second.as_bytes())])).unwrap();
        install(sp, &file).unwrap();
        fs::write(&file, zip(&[("manifest.json", b.replace("1.4.2", "1.5.0").as_bytes())])).unwrap();
        install(sp, &file).unwrap();
        let on = || -> Vec<String> {
            let v = list(sp).unwrap();
            v.iter().filter(|p| p.order.is_some() && p.kind == "behavior").map(|p| p.uuid.clone()).collect()
        };
        assert_eq!(on(), ["c", "b"]);
        let p = find(sp, "behavior_packs/Davranış 1_b").unwrap();
        assert!(p.version == [1, 5, 0] && !sp.join(&p.id).join("sub").exists());
        shift(sp, &p, -1).unwrap();
        assert_eq!(on(), ["b", "c"]);
        shift(sp, &p, 5).unwrap();
        set_enabled(sp, &p, false).unwrap();
        assert_eq!(on(), ["c"]);
        remove(sp, &p).unwrap();
        assert!(!sp.join(&p.id).exists() && find(sp, &p.id).is_err());
        assert!(remove(sp, &find(sp, "behavior_packs/vanilla_1.21").unwrap()).is_err());
    }

    #[test]
    fn unusable_packs_are_refused() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join("server.properties"), "level-name=w\n").unwrap();
        let file = d.path().join("x.mcpack");
        let skin = manifest("s", "s", "skin_pack", "[1,0,0]");
        for (data, text) in [
            (b"abc".to_vec(), "Bedrock paketi değil"),
            (zip(&[("a.txt", b"")]), "manifest.json bulunamadı"),
            (zip(&[("manifest.json", b"{")]), "manifest.json okunamadı"),
            (zip(&[("manifest.json", skin.as_bytes())]), "skin paketi"),
            (zip(&[("manifest.json", b"{}"), ("contents.json", &[0xfc, 0xb9, 0xcf, 0x9b, 1])]), "Marketplace"),
        ] {
            fs::write(&file, data).unwrap();
            assert!(install(d.path(), &file).unwrap_err().to_string().contains(text), "{text}");
        }
    }
}
