//! Sunucu yazılımı değişirken (ör. Paper → Fabric) klasörü hazırlar (core/switch.py): uyumsuz eklenti ve modlar
//! silinmez, `backups/switch-…` içine taşınır; Bukkit'in ayrı Nether ve End klasörleri ana dünyanın içine alınır.
use crate::error::{Error, Result, Text};
use crate::software::Kind;
use chrono::Local;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub fn is_bukkit(k: Kind) -> bool {
    matches!(k, Kind::Paper | Kind::Purpur | Kind::Folia)
}

/// Eklenti ve modları birbirinin yerine geçebilen yazılımlar.
fn same_family(a: Kind, b: Kind) -> bool {
    a == b || (is_bukkit(a) && is_bukkit(b)) || (a.is_bedrock() && b.is_bedrock())
}

fn filled(dir: &Path) -> bool {
    fs::read_dir(dir).into_iter().flatten().flatten().any(|e| !e.file_name().to_string_lossy().starts_with('.'))
}

/// Ayrı boyut klasörlerinden ana dünyaya taşınacaklar: (kaynak, hedef).
fn dimensions(server: &Path, level: &str) -> Vec<(PathBuf, PathBuf)> {
    let parts = [
        ("_nether", ["DIM-1", "dimensions/minecraft/the_nether"]),
        ("_the_end", ["DIM1", "dimensions/minecraft/the_end"]),
    ];
    let pair = |suffix: &str, d: &str| (server.join(format!("{level}{suffix}")).join(d), server.join(level).join(d));
    parts.iter().flat_map(|(s, ds)| ds.iter().map(move |d| pair(s, d))).filter(|(from, _)| filled(from)).collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Moves {
    plugins: bool,
    mods: bool,
    dimensions: bool,
}

fn moves(server: &Path, level: &str, old: Kind, new: Kind) -> Moves {
    if same_family(old, new) {
        return Moves::default();
    }
    Moves {
        plugins: !is_bukkit(new) && filled(&server.join("plugins")),
        mods: (!new.is_modded() || old.is_modded()) && filled(&server.join("mods")),
        dimensions: is_bukkit(old) && !is_bukkit(new) && !dimensions(server, level).is_empty(),
    }
}

/// Yapılacaklar, kullanıcıya gösterilecek hâliyle. Hiçbir şeyi değiştirmez.
pub fn plan(server: &Path, level: &str, old: Kind, new: Kind) -> Result<Vec<Text>> {
    if (old == Kind::Velocity) != (new == Kind::Velocity) || old.is_bedrock() != new.is_bedrock() {
        return Err(Error::new("Velocity bir proxy'dir; Minecraft sunucusuyla birbirine dönüştürülemez. Proxy için ayrı bir sunucu oluştur."));
    }
    if same_family(old, new) {
        return Ok(Vec::new());
    }
    let count = |dir: &str| {
        let all = fs::read_dir(server.join(dir)).into_iter().flatten().flatten();
        all.filter(|e| e.file_name().to_string_lossy().to_lowercase().ends_with(".jar")).count()
    };
    let (m, mut out) = (moves(server, level, old, new), Vec::new());
    if m.plugins {
        let t = Text::new("{n} eklenti (plugins klasörü) yedeğe taşınacak; {new} eklenti çalıştırmaz.");
        out.push(t.with("n", count("plugins")).with("new", new.name()));
    }
    if m.mods {
        let t = Text::new("{n} mod (mods klasörü) yedeğe taşınacak; {old} modları {new} ile çalışmaz.");
        out.push(t.with("n", count("mods")).with("old", old.name()).with("new", new.name()));
    }
    if m.dimensions {
        let t =
            Text::new("Nether ve End, {level}_nether / {level}_the_end klasörlerinden ana dünyanın içine taşınacak.");
        out.push(t.with("level", level));
    }
    if old.is_modded() && !new.is_modded() {
        out.push(Text::new("Dünyadaki mod blokları, eşyaları ve yaratıkları yeni yazılımda kaybolur."));
    }
    out.push(Text::new("Dünya, oyuncu verileri (envanter, konum, ilerlemeler), whitelist, banlar ve OP'ler korunur."));
    Ok(out)
}

/// Taşımaları yapar; biri başarısız olursa yapılanlar geri alınır. Yedek klasörü (taşınan bir şey yoksa `None`).
pub fn apply(server: &Path, level: &str, old: Kind, new: Kind) -> Result<Option<PathBuf>> {
    let m = moves(server, level, old, new);
    if m == Moves::default() {
        return Ok(None);
    }
    let stamp = Local::now().format("%Y%m%d-%H%M%S");
    let dest = server.join("backups").join(format!("switch-{}-to-{}-{stamp}", old.key(), new.key()));
    let mut done: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut go = |from: PathBuf, to: PathBuf| -> io::Result<()> {
        fs::create_dir_all(to.parent().unwrap_or(&dest))?;
        fs::rename(&from, &to)?;
        done.push((from, to));
        Ok(())
    };
    let mut run = || -> io::Result<()> {
        for (dir, _) in [("plugins", m.plugins), ("mods", m.mods)].iter().filter(|(_, on)| *on) {
            go(server.join(dir), dest.join(dir))?;
        }
        if m.dimensions {
            for (from, to) in dimensions(server, level) {
                if to.exists() {
                    // ana dünyada eski bir kopya varsa yedeğe alınır; Paper'ınki günceldir
                    let name = to.strip_prefix(server).unwrap_or(&to).to_string_lossy().replace(['/', '\\'], "_");
                    go(to.clone(), dest.join(format!("old-{name}")))?;
                }
                go(from, to)?;
            }
            for side in ["_nether", "_the_end"].map(|s| format!("{level}{s}")) {
                if server.join(&side).is_dir() {
                    go(server.join(&side), dest.join(&side))?; // kalan level.dat, uid.dat
                }
            }
        }
        Ok(())
    };
    if let Err(e) = run() {
        for (from, to) in done.iter().rev() {
            let _ = fs::rename(to, from);
        }
        return Err(Error::new("İşlem başarısız: {e}").with("e", e));
    }
    Ok(Some(dest))
}

/// 26.x'in dünya ayarlarını Paper ile diğerleri farklı klasörde arar; bulamazsa rastgele seed'li varsayılanlara döner.
/// Eksik olan diğerinden kopyalanır, var olanın üzerine yazılmaz.
pub fn mirror_settings(world: &Path) {
    if !world.join("dimensions").is_dir() {
        return;
    }
    let a = world.join("data").join("minecraft");
    let b = world.join("dimensions").join("minecraft").join("overworld").join("data").join("minecraft");
    for name in ["world_gen_settings.dat", "game_rules.dat"] {
        for (from, to) in [(a.join(name), b.join(name)), (b.join(name), a.join(name))] {
            if from.is_file() && !to.exists() {
                let _ = to.parent().map(fs::create_dir_all);
                let _ = fs::copy(&from, &to);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(root: &Path, files: &[&str]) {
        for f in files {
            let p = root.join(f);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, *f).unwrap();
        }
    }

    #[test]
    fn plugins_and_dimensions_move_when_leaving_paper() {
        let d = tempfile::tempdir().unwrap();
        let sp = d.path();
        put(
            sp,
            &[
                "plugins/a.jar",
                "plugins/A/config.yml",
                "w/level.dat",
                "w/DIM-1/region/eski",
                "w_nether/DIM-1/region/r.0.0.mca",
                "w_nether/level.dat",
                "w_the_end/DIM1/region/r.0.0.mca",
            ],
        );
        assert_eq!(plan(sp, "w", Kind::Paper, Kind::Purpur).unwrap(), []);
        assert!(apply(sp, "w", Kind::Paper, Kind::Purpur).unwrap().is_none());
        let steps = plan(sp, "w", Kind::Paper, Kind::Fabric).unwrap();
        assert_eq!(
            (steps.len(), steps[0].to_string()),
            (3, "1 eklenti (plugins klasörü) yedeğe taşınacak; Fabric eklenti çalıştırmaz.".into())
        );
        let to = apply(sp, "w", Kind::Paper, Kind::Fabric).unwrap().unwrap();
        assert!(to.join("plugins/A/config.yml").is_file() && !sp.join("plugins").exists());
        assert!(sp.join("w/DIM-1/region/r.0.0.mca").is_file() && to.join("old-w_DIM-1/region/eski").is_file());
        assert!(sp.join("w/DIM1/region/r.0.0.mca").is_file() && to.join("w_nether/level.dat").is_file());
        assert!(!sp.join("w_nether").exists() && !sp.join("w_the_end").exists());

        put(sp, &["mods/x.jar"]);
        assert_eq!(plan(sp, "w", Kind::Fabric, Kind::Vanilla).unwrap().len(), 3);
        assert!(apply(sp, "w", Kind::Fabric, Kind::NeoForge).unwrap().unwrap().join("mods/x.jar").is_file());
        for (a, b) in [(Kind::Paper, Kind::Velocity), (Kind::Paper, Kind::Bedrock)] {
            assert!(plan(sp, "w", a, b).is_err());
        }
    }

    #[test]
    fn world_settings_are_found_by_both_families() {
        let d = tempfile::tempdir().unwrap();
        put(
            d.path(),
            &["data/minecraft/world_gen_settings.dat", "dimensions/minecraft/overworld/data/minecraft/game_rules.dat"],
        );
        mirror_settings(d.path());
        for f in
            ["dimensions/minecraft/overworld/data/minecraft/world_gen_settings.dat", "data/minecraft/game_rules.dat"]
        {
            assert!(d.path().join(f).is_file());
        }
    }
}
