//! Sunucu klonlama (core/clone.py): klasör kopyalanır, portlar diğer sunucularla çakışmayacak biçimde değişir.
use crate::error::{Error, Result};
use crate::properties::Properties;
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

const SKIP: [&str; 5] = ["logs", "crash-reports", "backups", "session.lock", "cache"];
const PORTS: [&str; 3] = ["server-port", "query.port", "rcon.port"];
/// Kopyaya geçmeyen ayarlar: kimlik, PIN'ler ve yalnızca o sunucuya özel olanlar.
const OWN: [&str; 10] = [
    "id",
    "name",
    "server_path",
    "last_opened",
    "created",
    "pin_hash",
    "danger_pin_hash",
    "skin_overrides",
    "content_share",
    "tunnel_auto",
];

pub fn worlds(level: &str) -> [String; 3] {
    [level.to_owned(), format!("{level}_nether"), format!("{level}_the_end")]
}

fn files(src: &Path, skip: &[String]) -> Vec<(PathBuf, u64)> {
    let wanted = |e: &walkdir::DirEntry| {
        let n = e.file_name().to_string_lossy();
        n != "session.lock" && !(e.depth() == 1 && (SKIP.contains(&n.as_ref()) || skip.iter().any(|s| *s == n)))
    };
    let all = WalkDir::new(src).into_iter().filter_entry(wanted).flatten().filter(|e| e.file_type().is_file());
    all.map(|e| (e.path().to_owned(), e.metadata().map_or(0, |m| m.len()))).collect()
}

/// Dünya klasörlerinin boyutu.
pub fn world_size(server: &Path, level: &str) -> u64 {
    worlds(level).iter().flat_map(|w| files(&server.join(w), &[])).map(|f| f.1).sum()
}

fn ports_of(server: &Path) -> Vec<(&'static str, u16)> {
    let p = Properties::new(server);
    let port = |k: &'static str| p.get(k).and_then(|v| v.trim().parse().ok()).map(|v| (k, v));
    let mut all: Vec<_> = PORTS.iter().filter_map(|k| port(k)).collect();
    if p.exists() && !all.iter().any(|(k, _)| *k == "server-port") {
        all.push(("server-port", 25565));
    }
    all
}

/// `src`yi henüz olmayan `dest`e kopyalar. `others`: portları kullanılan sunucular.
pub fn clone(
    src: &Path,
    dest: &Path,
    level: &str,
    with_world: bool,
    others: &[PathBuf],
    progress: &mut dyn FnMut(u64, u64) -> bool,
) -> Result<()> {
    let fail = |e: &dyn std::fmt::Display| Error::new("İşlem başarısız: {e}").with("e", e);
    if !src.is_dir() {
        return Err(Error::new("Sunucu klasörü bulunamadı: {path}").with("path", src.display()));
    }
    if dest.exists() {
        return Err(Error::new("Hedef klasör zaten var: {path}").with("path", dest.display()));
    }
    let Some(parent) = dest.parent().filter(|p| p.is_dir()).and_then(|p| fs::canonicalize(p).ok()) else {
        return Err(Error::new("Klasör bulunamadı"));
    };
    if fs::canonicalize(src).is_ok_and(|s| parent.starts_with(s)) {
        return Err(Error::new("Kopya, sunucunun kendi klasörünün içine konamaz."));
    }
    let mut tmp = dest.as_os_str().to_owned();
    tmp.push(".part");
    let tmp = PathBuf::from(tmp);
    if tmp.exists() {
        return Err(Error::new("Hedef klasör zaten var: {path}").with("path", tmp.display()));
    }
    let skip = if with_world { Vec::new() } else { worlds(level).to_vec() };
    let all = files(src, &skip);
    let total = all.iter().map(|f| f.1).sum();
    let mut run = || -> Result<()> {
        fs::create_dir_all(&tmp).map_err(|e| fail(&e))?;
        let mut got = 0;
        for (f, size) in &all {
            let to = tmp.join(f.strip_prefix(src).unwrap_or(f));
            fs::create_dir_all(to.parent().unwrap_or(&tmp)).and_then(|()| fs::copy(f, &to)).map_err(|e| fail(&e))?;
            got += size;
            if !progress(got, total) {
                return Err(Error::new("İptal edildi."));
            }
        }
        fs::rename(&tmp, dest).map_err(|e| fail(&e))
    };
    if let Err(e) = run() {
        let _ = fs::remove_dir_all(&tmp);
        return Err(e);
    }
    let mut used: HashSet<u16> =
        others.iter().chain([&src.to_owned()]).flat_map(|p| ports_of(p)).map(|p| p.1).collect();
    let mut new = Vec::new();
    for (k, old) in ports_of(dest) {
        // Bedrock her portun bir üstünü de (IPv6) kullanır
        let free = (old.max(1024)..u16::MAX).skip(1).find(|p| !used.contains(p)).unwrap_or(old);
        used.insert(free);
        new.push((k, free.to_string()));
    }
    let new: Vec<(&str, &str)> = new.iter().map(|(k, v)| (*k, v.as_str())).collect();
    if !new.is_empty() {
        Properties::new(dest).save(&new)?;
    }
    Ok(())
}

/// Yeni sunucuya geçecek ayarlar.
pub fn settings(old: &Value) -> Map<String, Value> {
    let all = old.as_object().into_iter().flatten();
    all.filter(|(k, _)| !OWN.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_gets_its_own_ports() {
        let d = tempfile::tempdir().unwrap();
        let (a, b, c) = (d.path().join("a"), d.path().join("b"), d.path().join("c"));
        for (f, text) in [
            ("a/server.properties", "#x\nserver-port=25565\nrcon.port=25575\n"),
            ("a/world/level.dat", "x"),
            ("a/world/session.lock", "x"),
            ("a/world_nether/r", "x"),
            ("a/plugins/logs/x.txt", "x"),
            ("a/logs/latest.log", "x"),
            ("a/backups/w.zip", "x"),
            ("o/server.properties", "motd=x\nserver-port=25566"),
        ] {
            fs::create_dir_all(d.path().join(f).parent().unwrap()).unwrap();
            fs::write(d.path().join(f), text).unwrap();
        }
        clone(&a, &b, "world", false, &[d.path().join("o")], &mut |_, _| true).unwrap();
        let p = Properties::new(&b);
        assert_eq!((p.get("server-port").unwrap(), p.get("rcon.port").unwrap()), ("25567".into(), "25576".into()));
        assert!(
            b.join("plugins/logs/x.txt").is_file() && !b.join("world").exists() && !b.join("world_nether").exists()
        );
        assert!(!b.join("logs").exists() && !b.join("backups").exists());
        clone(&a, &c, "world", true, &[], &mut |_, _| true).unwrap();
        assert!(c.join("world/level.dat").is_file() && !c.join("world/session.lock").exists());
        assert!(clone(&a, &c, "world", true, &[], &mut |_, _| true).is_err());
        assert!(clone(&a, &a.join("plugins/x"), "world", true, &[], &mut |_, _| true).is_err());
        let e = d.path().join("e");
        assert!(clone(&a, &e, "world", true, &[], &mut |_, _| false).is_err());
        assert!(!e.exists() && !d.path().join("e.part").exists());
        let s = settings(&serde_json::json!({"id": "1", "pin_hash": "x", "ram_max": "4G"}));
        assert_eq!(Value::Object(s), serde_json::json!({"ram_max": "4G"}));
    }
}
