//! Yapı yüksekliği (core/height.py): Overworld'ün alt ve üst sınırını dünyaya eklenen bir veri paketiyle değiştirir.
//! Oyunun kendi boyut tanımı sunucunun jar'larından okunur; yalnızca yükseklik alanları değişir.
use crate::error::{Error, Result};
use crate::util::{read_text, write_atomic};
use serde_json::{json, Value};
use std::fs;
use std::io::{Cursor, Read, Seek};
use std::path::{Path, PathBuf};
use walkdir::WalkDir;
use zip::ZipArchive;

const PACK: &str = "spypaper_height";
const DIMENSION: &str = "data/minecraft/dimension_type/overworld.json";
const NOISE: &str = "data/minecraft/worldgen/noise_settings/overworld.json";
/// (en alt Y, en üst Y): üst sınır dahil değildir, blok konabilen son Y 319'dur.
pub const DEFAULT: (i64, i64) = (-64, 320);
pub const LIMIT: i64 = 2032;

/// Derin mağara lavını kaldıran eklenti ve mod (kaynakları: `plugins/`, `tools/nodeeplava_mod`): lav oyunun kodunda
/// olduğu için veri paketiyle kaldırılamaz.
static LAVA_PLUGIN: &[u8] = include_bytes!("../../../../src/ui/assets/plugins/SpypaperNoDeepLava.jar");
static LAVA_MOD: &[u8] = include_bytes!("../../../../src/ui/assets/plugins/SpypaperNoDeepLava-mod.jar");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lava {
    Plugin,
    Mod,
}

impl Lava {
    /// Mod, karıştırılmamış Mojang adlarıyla derlendiği için 26.x'te çalışır.
    pub fn of(software: &str, mc: &str) -> Option<Self> {
        match software {
            "Paper" | "Purpur" | "Folia" => Some(Lava::Plugin),
            "Fabric" | "NeoForge" | "Forge" if mc.split('.').next()?.parse::<u32>().ok()? >= 26 => Some(Lava::Mod),
            _ => None,
        }
    }

    fn file(self, server: &Path) -> (PathBuf, &'static [u8]) {
        match self {
            Lava::Plugin => (server.join("plugins").join("SpypaperNoDeepLava.jar"), LAVA_PLUGIN),
            Lava::Mod => (server.join("mods").join("SpypaperNoDeepLava-mod.jar"), LAVA_MOD),
        }
    }

    pub fn installed(self, server: &Path) -> bool {
        self.file(server).0.is_file()
    }

    pub fn set(self, server: &Path, on: bool) -> std::io::Result<()> {
        let (file, data) = self.file(server);
        if on {
            fs::create_dir_all(file.parent().unwrap_or(server))?;
            write_atomic(&file, data)
        } else if file.exists() {
            fs::remove_file(file)
        } else {
            Ok(())
        }
    }
}

/// Kuruluysa bu sürümdeki hâline getirir. Sunucu başlamadan önce çağrılır.
pub(crate) fn refresh_lava(server: &Path) {
    for l in [Lava::Plugin, Lava::Mod] {
        let (file, data) = l.file(server);
        if fs::read(&file).is_ok_and(|old| old != data) {
            let _ = write_atomic(&file, data);
        }
    }
}

/// Önerilen en az RAM (GB): varsayılan yükseklikte 4. Boş gökyüzü ucuz olduğu için doğrusal artmaz.
pub fn recommended_ram(lo: i64, hi: i64) -> u32 {
    let h = (hi - lo).max(16) as f64;
    (4.0 * (h / 384.0).powf(0.6)).ceil().max(4.0) as u32
}

pub fn validate(lo: i64, hi: i64) -> Result<()> {
    if lo % 16 != 0 || hi % 16 != 0 {
        return Err(Error::new("En alt ve en üst Y 16'nın katı olmalı."));
    }
    if lo < -LIMIT || hi > LIMIT {
        return Err(Error::new("Yükseklik {lo} ile {hi} arasında olmalı.").with("lo", -LIMIT).with("hi", LIMIT));
    }
    if hi - lo < 16 {
        return Err(Error::new("En üst Y, en alt Y'den en az 16 fazla olmalı."));
    }
    Ok(())
}

fn pack(server: &Path, level: &str) -> PathBuf {
    server.join(level).join("datapacks").join(PACK)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Current {
    pub lo: i64,
    pub hi: i64,
    /// Arazi üretimi de değiştirilmiş mi?
    pub deep: bool,
    pub changed: bool,
}

pub fn current(server: &Path, level: &str) -> Current {
    let dir = pack(server, level);
    let v: Value = read_text(&dir.join(DIMENSION)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    match (v["min_y"].as_i64(), v["height"].as_i64()) {
        (Some(lo), Some(h)) => Current { lo, hi: lo + h, deep: dir.join(NOISE).is_file(), changed: true },
        _ => Current { lo: DEFAULT.0, hi: DEFAULT.1, deep: false, changed: false },
    }
}

fn in_zip(file: impl Read + Seek, entry: &str, depth: u32) -> Option<Value> {
    let mut z = ZipArchive::new(file).ok()?;
    if let Ok(mut f) = z.by_name(entry) {
        let mut s = String::new();
        f.read_to_string(&mut s).ok()?;
        return serde_json::from_str(&s).ok();
    }
    if depth > 0 {
        return None;
    }
    // Vanilla ve Paper paketleyicisi: META-INF/versions/<v>/server-<v>.jar
    let inner: Vec<String> = z
        .file_names()
        .filter(|n| n.ends_with(".jar") && (n.contains("versions/") || n.to_lowercase().contains("server")))
        .map(str::to_owned)
        .collect();
    inner.iter().find_map(|n| {
        let mut data = Vec::new();
        z.by_name(n).ok()?.read_to_end(&mut data).ok()?;
        in_zip(Cursor::new(data), entry, 1)
    })
}

/// Oyunun kendi tanımı, sunucu klasöründeki jar'lardan; önce asıl oyun jar'ları denenir.
fn vanilla(server: &Path, entry: &str) -> Result<Value> {
    let mut jars: Vec<PathBuf> = Vec::new();
    let roots = [("cache", 6), ("versions", 6), ("libraries/net/minecraft", 6), (".fabric", 6), ("", 1)];
    for (sub, depth) in roots {
        let all =
            WalkDir::new(server.join(sub)).max_depth(depth).into_iter().flatten().map(walkdir::DirEntry::into_path);
        jars.extend(all.filter(|p| p.extension().is_some_and(|e| e == "jar")));
    }
    jars.sort_by_key(|p| {
        let name = p.to_string_lossy();
        let own = name.contains("mojang") || p.file_name().is_some_and(|n| n.to_string_lossy().contains("server-"));
        (!own, std::cmp::Reverse(fs::metadata(p).map_or(0, |m| m.len())))
    });
    jars.iter().find_map(|p| in_zip(fs::File::open(p).ok()?, entry, 0)).ok_or_else(|| {
        Error::new(
            "Oyunun boyut tanımı sunucu dosyalarında bulunamadı. Sunucuyu bir kez başlatıp durdur, sonra tekrar dene.",
        )
    })
}

/// Paketi yazar; varsayılana dönülürse siler. `deep`: alt sınır -64'ün altındaysa arazi üretimi de o derinliğe iner
/// (yalnızca yeni chunk'larda). Sunucu kapalıyken çağrılır, açılınca geçerli olur.
pub fn apply(server: &Path, level: &str, mc: &str, lo: i64, hi: i64, deep: bool) -> Result<()> {
    validate(lo, hi)?;
    let fail = |e: std::io::Error| Error::new("İşlem başarısız: {e}").with("e", e);
    let dir = pack(server, level);
    if (lo, hi) == DEFAULT {
        return if dir.is_dir() { fs::remove_dir_all(dir).map_err(fail) } else { Ok(()) };
    }
    let mut dim = vanilla(server, DIMENSION)?;
    (dim["min_y"], dim["height"], dim["logical_height"]) = (lo.into(), (hi - lo).into(), (hi - lo).into());
    let noise = if deep && lo < DEFAULT.0 {
        let mut n = vanilla(server, NOISE)?;
        (n["noise"]["min_y"], n["noise"]["height"]) = (lo.into(), (hi.min(DEFAULT.1) - lo).into());
        Some(n)
    } else {
        None
    };
    let put = |rel: &str, v: &Value| {
        let to = dir.join(rel);
        fs::create_dir_all(to.parent().unwrap_or(&dir)).map_err(fail)?;
        write_atomic(&to, &serde_json::to_vec_pretty(v).unwrap_or_default()).map_err(fail)
    };
    put(DIMENSION, &dim)?;
    match noise {
        Some(n) => put(NOISE, &n)?,
        None if dir.join(NOISE).is_file() => fs::remove_file(dir.join(NOISE)).map_err(fail)?,
        None => {}
    }
    let format = data_format(mc);
    let text = format!("Spypaper: build height {lo}..{}", hi - 1);
    put(
        "pack.mcmeta",
        &json!({"pack": {"description": text, "pack_format": format, "supported_formats": [format, 1000],
        "min_format": format, "max_format": 1000}}),
    )
}

/// Minecraft sürümüne göre veri paketi biçimi; paketler geniş aralık bildirir.
pub(crate) fn data_format(mc: &str) -> u32 {
    let mut p = mc.split('.').map(|x| x.parse::<u32>().unwrap_or(0));
    match (p.next().unwrap_or(0), p.next().unwrap_or(0), p.next().unwrap_or(0)) {
        v if v >= (1, 21, 5) => 71,
        v if v >= (1, 21, 4) => 61,
        v if v >= (1, 21, 2) => 57,
        _ => 48,
    }
}

/// Var olan dünyada riskli değişiklikler.
pub fn risks(old: (i64, i64), new: (i64, i64)) -> Vec<&'static str> {
    let mut out = Vec::new();
    if new.0 != old.0 {
        out.push("En alt Y'yi değiştirmek var olan dünyada eski bölgelerin altını boş ya da bozuk bırakabilir.");
    }
    if new.1 < old.1 {
        out.push("Üst sınırı düşürmek, sınırın üstündeki yapıları siler.");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::{write::SimpleFileOptions, ZipWriter};

    fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut z = ZipWriter::new(Cursor::new(Vec::new()));
        for (n, d) in files {
            z.start_file(*n, SimpleFileOptions::default()).unwrap();
            z.write_all(d).unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    #[test]
    fn the_pack_keeps_everything_but_the_height() {
        let d = tempfile::tempdir().unwrap();
        let game = zip(&[
            (DIMENSION, br#"{"ultrawarm": false, "min_y": -64, "height": 384, "logical_height": 384}"#),
            (NOISE, br#"{"sea_level": 63, "noise": {"min_y": -64, "height": 384, "size": 1}}"#),
        ]);
        assert!(apply(d.path(), "w", "26.4", -128, 640, true).is_err(), "oyun dosyası yok");
        fs::write(d.path().join("server.jar"), zip(&[("META-INF/versions/26.4/server-26.4.jar", &game)])).unwrap();
        apply(d.path(), "w", "26.4", -128, 640, true).unwrap();
        assert_eq!(current(d.path(), "w"), Current { lo: -128, hi: 640, deep: true, changed: true });
        let read =
            |f: &str| -> Value { serde_json::from_str(&read_text(&pack(d.path(), "w").join(f)).unwrap()).unwrap() };
        assert_eq!(read(DIMENSION), json!({"ultrawarm": false, "min_y": -128, "height": 768, "logical_height": 768}));
        assert_eq!(read(NOISE)["noise"], json!({"min_y": -128, "height": 448, "size": 1}));
        assert_eq!(read("pack.mcmeta")["pack"]["pack_format"], 71);
        apply(d.path(), "w", "26.4", -64, 640, true).unwrap();
        assert!(!current(d.path(), "w").deep);
        apply(d.path(), "w", "26.4", -64, 320, true).unwrap();
        assert!(!current(d.path(), "w").changed && !pack(d.path(), "w").exists());
        for bad in [(-60, 320), (-2048, 320), (0, 0)] {
            assert!(validate(bad.0, bad.1).is_err());
        }
        assert_eq!([recommended_ram(-64, 320), recommended_ram(-64, 640), recommended_ram(-2032, 2032)], [4, 6, 17]);
    }

    #[test]
    fn the_lava_helper_matches_the_server() {
        assert_eq!(Lava::of("Paper", "1.21.4"), Some(Lava::Plugin));
        assert_eq!(
            (Lava::of("Fabric", "26.3"), Lava::of("Fabric", "1.21.4"), Lava::of("Vanilla", "26.3")),
            (Some(Lava::Mod), None, None)
        );
        let d = tempfile::tempdir().unwrap();
        Lava::Mod.set(d.path(), true).unwrap();
        fs::write(d.path().join("mods/SpypaperNoDeepLava-mod.jar"), "eski").unwrap();
        refresh_lava(d.path());
        assert_eq!(fs::read(d.path().join("mods/SpypaperNoDeepLava-mod.jar")).unwrap(), LAVA_MOD);
        Lava::Mod.set(d.path(), false).unwrap();
        assert!(!Lava::Mod.installed(d.path()));
    }
}
