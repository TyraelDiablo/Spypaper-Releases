//! Hazır harita taslakları (Skyblock, PvP arenaları…) ve kendi haritanı içe/dışa aktarma (core/maps.py).
//!
//! Haritalar programda değil, Spypaper-Releases deposunun "haritalar" dalında durur: `maps.json` listesi, `<id>.zip`
//! dünya klasörü ve kart görselleri. Yeni harita için Spypaper'ı güncellemek gerekmez.
use crate::content::fail;
use crate::error::{Error, Result};
use crate::net::{Check, Net};
use crate::properties::Properties;
use crate::{maptext, nbt};
use chrono::Local;
use regex::Regex;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{self, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

const BASE: &str = "https://raw.githubusercontent.com/TyraelDiablo/Spypaper-Releases/haritalar/";
/// Taslağın değiştirebileceği server.properties ayarları.
const ALLOWED: [&str; 11] = [
    "gamemode",
    "force-gamemode",
    "difficulty",
    "pvp",
    "spawn-protection",
    "allow-nether",
    "generate-structures",
    "spawn-monsters",
    "allow-flight",
    "level-type",
    "max-players",
];
/// İnternetten gelen haritanın zip'i ve açılmış hâli için sınır.
const MAX: u64 = 300 * 1024 * 1024;
/// Kullanıcının kendi haritası için sınır (bozuk ya da kötü niyetli zip diski doldurmasın).
const MAX_OWN: u64 = 64 << 30;
/// Dışa aktarılan zip'e girmeyenler: oyuncu verisi, istatistik, ilerleme.
const PRIVATE: [&str; 6] = ["session.lock", "players", "playerdata", "stats", "advancements", "level.dat_old"];
const NO_WORLD: &str = "Zip içinde dünya bulunamadı (level.dat yok).";

fn url(name: &str) -> Option<String> {
    if name.starts_with("https://") {
        return Some(name.to_owned());
    }
    let ok = |c: char| c.is_ascii_alphanumeric() || "-_./".contains(c);
    (!name.is_empty() && name.chars().all(ok) && !name.starts_with('/') && !name.contains(".."))
        .then(|| format!("{BASE}{name}"))
}

fn valid(m: &Value) -> bool {
    static ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-z0-9_\-]{1,40}$").unwrap());
    let text = |k: &str| m[k].as_str().unwrap_or("");
    let hash = text("sha256");
    ID.is_match(text("id"))
        && url(text("zip")).is_some()
        && hash.len() == 64
        && hash.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Harita listesi; geçersiz kayıtlar atlanır.
pub fn list(net: &Net) -> Result<Vec<Value>> {
    let v = net.json(&format!("{BASE}maps.json"))?;
    Ok(v["maps"].as_array().into_iter().flatten().filter(|m| valid(m)).cloned().collect())
}

/// Kart görseli (tür, içerik); bir kez indirilir, `cache` klasöründe saklanır.
pub fn image(net: &Net, cache: &Path, m: &Value) -> Option<(&'static str, Vec<u8>)> {
    let name = m["image"].as_str()?;
    let kind = match name.rsplit('.').next()?.to_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        _ => return None,
    };
    let tag: String = Sha256::digest(name).iter().take(4).map(|b| format!("{b:02x}")).collect();
    let file = cache.join(format!("{}-{tag}", m["id"].as_str()?));
    if let Ok(d) = fs::read(&file) {
        return Some((kind, d));
    }
    let d = net.bytes(&url(name)?, Duration::from_secs(30)).ok().filter(|d| d.len() <= 8 << 20)?;
    fs::create_dir_all(cache).and_then(|()| crate::util::write_atomic(&file, &d)).ok();
    Some((kind, d))
}

/// `{"tr": …, "en": …}` -> panel dilindeki metin; yoksa İngilizce, o da yoksa Türkçe.
pub fn text<'a>(field: &'a Value, lang: &str) -> &'a str {
    let lang = lang.to_lowercase();
    let keys = [lang.as_str(), lang.split('_').next().unwrap_or(""), "en", "tr"];
    field.as_str().or_else(|| keys.iter().find_map(|k| field[*k].as_str().filter(|s| !s.is_empty()))).unwrap_or("")
}

/// Harita bu sürümde açılır mı? Eski dünya yeni sürümde açılır, tersi olmaz.
pub fn compatible(map_mc: &str, server_mc: &str) -> bool {
    let key = |v: &str| -> Vec<u32> {
        let mut n: Vec<u32> = v.split(|c: char| !c.is_ascii_digit()).filter_map(|x| x.parse().ok()).take(3).collect();
        n.resize(3, 0);
        n
    };
    map_mc.is_empty() || server_mc.is_empty() || key(server_mc) >= key(map_mc)
}

/// Kurulacak harita.
#[derive(Debug, Clone)]
pub enum Source {
    /// Listedeki bir kayıt.
    Online(Value),
    /// Kullanıcının kendi zip'i ya da dünya klasörü.
    Own(PathBuf),
}

impl Source {
    pub fn name(&self, lang: &str) -> String {
        match self {
            Self::Online(m) => text(&m["name"], lang).to_owned(),
            Self::Own(p) => p.file_name().unwrap_or_default().to_string_lossy().into_owned(),
        }
    }
}

/// Kullanıcının seçtiği zip ya da klasör: `{"name", "mc"}`
pub fn about(path: &Path) -> Result<Value> {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    if path.is_dir() {
        let world = find_world(path).ok_or_else(|| Error::new("Klasörde dünya bulunamadı (level.dat yok)."))?;
        let fallback = world.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let (name, mc) = level_info(&fs::read(world.join("level.dat")).unwrap_or_default(), &fallback);
        return Ok(json!({"name": name, "mc": mc}));
    }
    let wrong = || Error::new("Zip dosyası ya da dünya klasörü seç.");
    let mut z = ZipArchive::new(fs::File::open(path).map_err(|_| wrong())?).map_err(|_| wrong())?;
    let root = root(&z).ok_or_else(|| Error::new(NO_WORLD))?;
    let mut data = Vec::new();
    let level = z.by_name(&format!("{root}level.dat")).map_err(fail)?;
    level.take(32 << 20).read_to_end(&mut data).map_err(fail)?;
    let (name, mc) = level_info(&data, &stem);
    Ok(json!({"name": name, "mc": mc}))
}

fn level_info(data: &[u8], fallback: &str) -> (String, String) {
    let t = nbt::read(data).ok();
    let d = t.as_ref().and_then(|t| t.get("Data"));
    let name = d.and_then(|d| d.get("LevelName")?.text()).filter(|n| !n.is_empty()).unwrap_or(fallback);
    (name.to_owned(), d.and_then(|d| d.get("Version")?.get("Name")?.text()).unwrap_or("").to_owned())
}

fn find_world(folder: &Path) -> Option<PathBuf> {
    let all = WalkDir::new(folder).max_depth(4).sort_by_file_name().into_iter().flatten();
    let mut found: Vec<PathBuf> = all
        .filter(|e| e.file_name() == "level.dat" && e.file_type().is_file())
        .filter_map(|e| Some(e.path().parent()?.to_owned()))
        .collect();
    found.sort_by_key(|p| p.components().count());
    found.into_iter().next()
}

/// Zip'te dünyanın bulunduğu klasör ("" ya da "x/").
fn root(z: &ZipArchive<fs::File>) -> Option<String> {
    let all = z.file_names().filter(|n| *n == "level.dat" || n.ends_with("/level.dat"));
    all.map(|n| n[..n.len() - "level.dat".len()].to_owned()).min_by_key(String::len)
}

fn unzip(zip: &Path, to: &Path, limit: u64) -> Result<()> {
    let mut z = ZipArchive::new(fs::File::open(zip).map_err(fail)?).map_err(fail)?;
    let root = root(&z).ok_or_else(|| Error::new(NO_WORLD))?;
    let big = || Error::new("Harita dosyası çok büyük.");
    let mut left = limit;
    for i in 0..z.len() {
        let mut f = z.by_index(i).map_err(fail)?;
        let Some(rel) = f.name().strip_prefix(&root).map(|r| r.replace('\\', "/")) else { continue };
        if rel.is_empty()
            || rel.ends_with('/')
            || rel == "session.lock"
            || rel.starts_with("players/")
            || rel.starts_with("playerdata/")
        {
            continue;
        }
        if rel.contains(':') || rel.split('/').any(|p| p.is_empty() || p == "." || p == "..") {
            return Err(Error::new("Zip dosyası geçersiz yol içeriyor."));
        }
        let out = to.join(rel);
        fs::create_dir_all(out.parent().unwrap_or(to)).map_err(fail)?;
        let n = io::copy(&mut (&mut f).take(left + 1), &mut fs::File::create(out).map_err(fail)?).map_err(fail)?;
        left = left.checked_sub(n).ok_or_else(big)?;
    }
    Ok(())
}

fn copy_world(from: &Path, to: &Path) -> Result<()> {
    let keep = |e: &walkdir::DirEntry| !(e.depth() == 1 && PRIVATE.iter().any(|p| e.file_name() == *p));
    for e in WalkDir::new(from).into_iter().filter_entry(keep) {
        let e = e.map_err(fail)?;
        let out = to.join(e.path().strip_prefix(from).unwrap_or(e.path()));
        if e.file_type().is_dir() {
            fs::create_dir_all(out).map_err(fail)?;
        } else if e.file_type().is_file() && e.file_name() != "session.lock" {
            fs::copy(e.path(), out).map_err(fail)?;
        }
    }
    Ok(())
}

/// 26.x'in dünya ayar dosyaları Vanilla ve mod sunucularında `data/minecraft`ta, Paper'da
/// `dimensions/minecraft/overworld/data/minecraft`ta aranır. Yalnızca birinde varsa ötekine de kopyalanır; yoksa
/// sunucu rastgele seed'li varsayılan ayarlara geçer ve boş haritada normal arazi üretir.
pub fn mirror_settings(world: &Path) {
    if !world.join("dimensions").is_dir() {
        return;
    }
    let data = |p: PathBuf| p.join("data").join("minecraft");
    let (a, b) = (data(world.to_owned()), data(world.join("dimensions").join("minecraft").join("overworld")));
    for name in ["world_gen_settings.dat", "game_rules.dat"] {
        for (from, to) in [(&a, &b), (&b, &a)] {
            if from.join(name).is_file() && !to.join(name).exists() {
                let _ = fs::create_dir_all(to).and_then(|()| fs::copy(from.join(name), to.join(name)));
            }
        }
    }
}

#[derive(Debug, Default, Clone)]
pub struct Installed {
    /// Kenara konan eski dünya klasörleri.
    pub moved: Vec<String>,
    /// Haritanın değiştirdiği server.properties ayarları.
    pub settings: Vec<(String, String)>,
}

/// Haritayı sunucunun dünyası olarak kurar. Dünya varsa (`replace`) `-yedek-<tarih>` ekiyle kenara konur; harita hazır
/// olmadan ona dokunulmaz. `lang`: tabela ve mesajların dili.
pub fn install(
    net: &Net,
    source: &Source,
    server: &Path,
    replace: bool,
    lang: &str,
    progress: &mut dyn FnMut(u64, u64) -> bool,
) -> Result<Installed> {
    let props = Properties::new(server);
    let level = props.level_name()?;
    let (dest, part) = (server.join(&level), server.join(".spypaper-map.part"));
    if dest.exists() && !replace {
        return Err(Error::new("Hedef klasör zaten var: {path}").with("path", dest.display()));
    }
    let clean = || {
        let _ = fs::remove_dir_all(&part);
        let _ = fs::remove_file(part.with_extension("zip"));
    };
    clean();
    let mut go = || -> Result<Vec<String>> {
        fs::create_dir_all(&part).map_err(fail)?;
        match source {
            Source::Online(m) => {
                let zip = part.with_extension("zip");
                let text = |k: &str| m[k].as_str().unwrap_or("");
                let size = m["size"].as_u64().unwrap_or(0);
                let mut step =
                    |got: u64, total: u64| got <= MAX && progress(got, if total == 0 { size } else { total });
                let from = url(text("zip")).ok_or_else(|| Error::new(NO_WORLD))?;
                net.download(&from, &zip, &Check::sha256(text("sha256")), &mut step)?;
                unzip(&zip, &part, MAX)?;
                maptext::apply(&part, lang);
            }
            Source::Own(p) if p.is_dir() => {
                let world = find_world(p).ok_or_else(|| Error::new("Klasörde dünya bulunamadı (level.dat yok)."))?;
                copy_world(&world, &part)?;
            }
            Source::Own(p) => unzip(p, &part, MAX_OWN)?,
        }
        mirror_settings(&part);
        let first = format!("-yedek-{}", Local::now().format("%Y%m%d-%H%M%S"));
        let names = (1..).map(|n| if n == 1 { first.clone() } else { format!("{first}-{n}") });
        let stamp = names.into_iter().find(|s| !server.join(format!("{level}{s}")).exists()).unwrap_or_default();
        let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
        let swap = (|| {
            for end in ["", "_nether", "_the_end"] {
                let old = server.join(format!("{level}{end}"));
                if old.exists() {
                    let new = server.join(format!("{level}{end}{stamp}"));
                    fs::rename(&old, &new)?;
                    moved.push((old, new));
                }
            }
            fs::create_dir_all(dest.parent().unwrap_or(server))?;
            fs::rename(&part, &dest)
        })();
        if let Err(e) = swap {
            for (old, new) in moved.iter().rev() {
                let _ = fs::rename(new, old);
            }
            return Err(fail(e));
        }
        Ok(moved.iter().map(|(_, n)| n.strip_prefix(server).unwrap_or(n).to_string_lossy().into_owned()).collect())
    };
    let done = go();
    clean();
    let mut r = Installed { moved: done?, settings: Vec::new() };
    if let Source::Online(m) = source {
        let text = |v: &Value| v.as_str().map_or_else(|| v.to_string(), str::to_owned);
        let all = m["properties"].as_object().into_iter().flatten().filter(|(k, _)| ALLOWED.contains(&k.as_str()));
        let all: Vec<(&str, String)> = all.map(|(k, v)| (k.as_str(), text(v))).collect();
        if !all.is_empty() {
            if !props.exists() {
                fs::write(server.join("server.properties"), "").map_err(fail)?;
            }
            props.save(&all.iter().map(|(k, v)| (*k, v.as_str())).collect::<Vec<_>>())?;
            r.settings = all.into_iter().map(|(k, v)| (k.to_owned(), v)).collect();
        }
    }
    Ok(r)
}

/// Sunucunun dünyasını paylaşılabilir zip'e çevirir; oyuncu verileri çıkarılır, Bukkit'in ayrı Nether ve End klasörleri
/// tek dünyada birleşir. `maps.json` kaydı: `{"zip", "sha256", "size", "mc", "name"}`
pub fn export(server: &Path, zip: &Path, progress: &mut dyn FnMut(u64, u64) -> bool) -> Result<Value> {
    let level = Properties::new(server).level_name()?;
    let world = server.join(&level);
    let data = fs::read(world.join("level.dat"))
        .map_err(|_| Error::new("Dünya bulunamadı: {path}").with("path", world.display()))?;
    let mut files: Vec<(PathBuf, String, u64)> = Vec::new();
    for (end, dim) in [("", ""), ("_nether", "DIM-1"), ("_the_end", "DIM1")] {
        let base = if dim.is_empty() { world.clone() } else { server.join(format!("{level}{end}")).join(dim) };
        if !base.is_dir() || (!dim.is_empty() && world.join(dim).is_dir()) {
            continue;
        }
        let keep =
            |e: &walkdir::DirEntry| !(dim.is_empty() && e.depth() == 1 && PRIVATE.iter().any(|p| e.file_name() == *p));
        for e in WalkDir::new(&base).sort_by_file_name().into_iter().filter_entry(keep) {
            let e = e.map_err(fail)?;
            if !e.file_type().is_file() || e.file_name() == "session.lock" {
                continue;
            }
            let rel = e.path().strip_prefix(&base).unwrap_or(e.path());
            let rel: Vec<_> = rel.iter().map(|p| p.to_string_lossy()).collect();
            let name = if dim.is_empty() { rel.join("/") } else { format!("{dim}/{}", rel.join("/")) };
            files.push((e.path().to_owned(), name, e.metadata().map_or(0, |m| m.len())));
        }
    }
    let total = files.iter().map(|f| f.2).sum::<u64>().max(1);
    let safe = |c: char| if c.is_ascii_alphanumeric() || " _-".contains(c) { c } else { '_' };
    let top: String = level.rsplit('/').next().unwrap_or("world").chars().map(safe).collect();
    let part = zip.with_extension("zip.part");
    let write = || -> Result<()> {
        let mut z = ZipWriter::new(BufWriter::new(fs::File::create(&part).map_err(fail)?));
        let mut done = 0;
        for (p, name, size) in &files {
            z.start_file(format!("{top}/{name}"), SimpleFileOptions::default().large_file(*size > 3 << 30))
                .map_err(fail)?;
            io::copy(&mut fs::File::open(p).map_err(fail)?, &mut z).map_err(fail)?;
            done += size;
            if !progress(done, total) {
                return Err(Error::new("İndirme iptal edildi."));
            }
        }
        z.finish().map_err(fail)?.into_inner().map_err(|e| fail(e.error()))?.sync_all().map_err(fail)?;
        fs::rename(&part, zip).map_err(fail)
    };
    let mut write = write;
    if let Err(e) = write() {
        let _ = fs::remove_file(&part);
        return Err(e);
    }
    let (mut hash, mut f, mut buf, mut size) = (Sha256::new(), fs::File::open(zip).map_err(fail)?, vec![0; 1 << 20], 0);
    loop {
        let n = f.read(&mut buf).map_err(fail)?;
        if n == 0 {
            break;
        }
        hash.write_all(&buf[..n]).map_err(fail)?;
        size += n as u64;
    }
    let hash: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    let (name, mc) = level_info(&data, top.as_str());
    Ok(
        json!({"zip": zip.file_name().unwrap_or_default().to_string_lossy(), "sha256": hash, "size": size, "mc": mc, "name": name}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world(d: &Path) {
        for (p, t) in [
            ("level.dat", "x"),
            ("session.lock", ""),
            ("region/r.0.0.mca", "r"),
            ("playerdata/a.dat", "gizli"),
            ("players/a.dat", "gizli"),
            ("stats/a.json", "{}"),
            ("data/minecraft/game_rules.dat", "g"),
            ("dimensions/minecraft/overworld/region/r.0.0.mca", "y"),
        ] {
            let p = d.join(p);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, t).unwrap();
        }
    }

    #[test]
    fn a_map_travels_between_servers_without_player_data() {
        let d = tempfile::tempdir().unwrap();
        let (a, b) = (d.path().join("a"), d.path().join("b"));
        world(&a.join("world"));
        fs::create_dir_all(a.join("world_nether/DIM-1/region")).unwrap();
        fs::write(a.join("world_nether/DIM-1/region/r.0.0.mca"), "n").unwrap();
        fs::write(a.join("server.properties"), "level-name=world\n").unwrap();
        let zip = d.path().join("h.zip");
        let r = export(&a, &zip, &mut |_, _| true).unwrap();
        assert_eq!((&r["name"], r["size"].as_u64()), (&json!("world"), Some(fs::metadata(&zip).unwrap().len())));
        assert_eq!(about(&zip).unwrap(), json!({"name": "h", "mc": ""}));

        world(&b.join("dunya"));
        fs::write(b.join("server.properties"), "level-name=dunya\npvp=true\n").unwrap();
        fs::write(b.join("dunya/eski.txt"), "").unwrap();
        let (net, own) = (Net::new(""), Source::Own(zip.clone()));
        assert!(install(&net, &own, &b, false, "tr", &mut |_, _| true).is_err());
        let moved = install(&net, &own, &b, true, "tr", &mut |_, _| true).unwrap().moved;
        assert!(
            moved.len() == 1 && moved[0].starts_with("dunya-yedek-") && b.join(&moved[0]).join("eski.txt").is_file()
        );
        for (p, there) in [
            ("region/r.0.0.mca", true),
            ("DIM-1/region/r.0.0.mca", true),
            ("dimensions/minecraft/overworld/data/minecraft/game_rules.dat", true),
            ("playerdata", false),
            ("players", false),
            ("stats", false),
            ("session.lock", false),
            ("eski.txt", false),
        ] {
            assert_eq!(b.join("dunya").join(p).exists(), there, "{p}");
        }
        assert!(!b.join(".spypaper-map.part").exists());

        // klasörden; bozuk haritada eski dünya yerinde kalır
        install(&net, &Source::Own(a.clone()), &b, true, "tr", &mut |_, _| true).unwrap();
        assert!(b.join("dunya/region/r.0.0.mca").is_file() && !b.join("dunya/playerdata").exists());
        let mut z = ZipWriter::new(fs::File::create(&zip).unwrap());
        for n in ["w/level.dat", "w/../../../disari.txt"] {
            z.start_file(n, SimpleFileOptions::default()).unwrap();
        }
        z.finish().unwrap();
        let e = install(&net, &Source::Own(zip), &b, true, "tr", &mut |_, _| true).unwrap_err();
        assert_eq!(e.template, "Zip dosyası geçersiz yol içeriyor.");
        assert!(b.join("dunya/region/r.0.0.mca").is_file() && !d.path().join("disari.txt").exists());
    }

    #[test]
    fn versions_and_names() {
        assert!(
            compatible("26.3", "26.4.1")
                && compatible("", "1.20")
                && compatible("1.21.4", "26.1")
                && !compatible("26.3", "1.21.11")
        );
        let n = json!({"tr": "Lobi", "en": "Lobby", "pt": "Salão"});
        assert_eq!((text(&n, "tr"), text(&n, "de"), text(&n, "pt_BR")), ("Lobi", "Lobby", "Salão"));
        assert!(
            url("a.zip").is_some() && url("../a.zip").is_none() && url("http://x/a.zip").is_none() && url("").is_none()
        );
    }
}
