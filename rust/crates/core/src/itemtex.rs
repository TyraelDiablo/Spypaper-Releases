//! Oyundan Al (core/itemtex.py): eşya dokuları kullanıcının kendi Minecraft Java kurulumundan, o anda okunur. Spypaper
//! oyunun dosyalarını içermez.
use crate::content::fail;
use crate::error::Result;
use regex::Regex;
use std::cmp::Reverse;
use std::collections::HashSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use zip::ZipArchive;

const ITEMS: &str = "assets/minecraft/textures/item/";

fn first(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "disc" => r"^music_disc_",
        "tool" => {
            r"(_sword|_pickaxe|_axe|_shovel|_hoe|^bow|^crossbow|^trident|^mace|^stick|^blaze_rod|^shears|^fishing_rod)"
        }
        "food" => {
            r"(apple|bread|beef|porkchop|chicken|mutton|rabbit|cod|salmon|cookie|melon_slice|carrot|potato|beetroot|pie|stew|soup|berries|honey_bottle|cake|kelp|chorus_fruit)"
        }
        _ => return None,
    })
}

fn children(dir: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path())
}

fn has_textures(jar: &Path) -> bool {
    let z = fs::File::open(jar).ok().and_then(|f| ZipArchive::new(f).ok());
    z.is_some_and(|z| z.file_names().any(|n| n.starts_with(ITEMS)))
}

/// Bulunan istemciler: (sürüm, jar), en yeni önce. Resmî başlatıcı ile Prism ve MultiMC'ye bakılır.
pub fn clients() -> Vec<(String, PathBuf)> {
    let home = std::env::home_dir().unwrap_or_default();
    let data = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| home.join(".local").join("share"));
    clients_in(&home, &data)
}

fn clients_in(home: &Path, data: &Path) -> Vec<(String, PathBuf)> {
    let support = home.join("Library").join("Application Support");
    let mut all: Vec<(String, PathBuf)> = Vec::new();
    for root in [data.join(".minecraft"), home.join(".minecraft"), support.join("minecraft")] {
        for dir in children(&root.join("versions")) {
            let name = dir.file_name().unwrap_or_default().to_string_lossy().into_owned();
            all.push((name.clone(), dir.join(format!("{name}.jar"))));
        }
    }
    for root in [data, &support, &home.join(".local").join("share")] {
        for launcher in ["PrismLauncher", "MultiMC"] {
            let libs = root.join(launcher).join("libraries").join("com").join("mojang").join("minecraft");
            for dir in children(&libs) {
                let name = dir.file_name().unwrap_or_default().to_string_lossy().into_owned();
                let jar = dir.join(format!("minecraft-{name}-client.jar"));
                all.push((name, jar));
            }
        }
    }
    let key = |v: &str| {
        let parts: Vec<u32> = v.split(['.', '-']).map_while(|x| x.parse().ok()).collect();
        (parts, v.bytes().all(|b| b.is_ascii_digit() || b == b'.'))
    };
    all.sort_by_key(|(v, _)| Reverse(key(v)));
    let mut seen = HashSet::new();
    all.retain(|(_, p)| p.is_file() && seen.insert(p.clone()) && has_textures(p));
    all
}

/// (ad, PNG); türe uyanlar önce.
pub fn textures(jar: &Path, kind: &str) -> Result<Vec<(String, Vec<u8>)>> {
    let mut z = ZipArchive::new(fs::File::open(jar).map_err(fail)?).map_err(fail)?;
    let name = |n: &str| n.strip_prefix(ITEMS)?.strip_suffix(".png").filter(|n| !n.contains('/')).map(str::to_owned);
    let mut all: Vec<String> = z.file_names().filter_map(name).collect();
    let wanted = first(kind).and_then(|r| Regex::new(r).ok());
    all.sort_by_key(|n| (!wanted.as_ref().is_some_and(|r| r.is_match(n)), n.clone()));
    let mut out = Vec::new();
    for n in all {
        let mut data = Vec::new();
        z.by_name(&format!("{ITEMS}{n}.png")).map_err(fail)?.take(1 << 20).read_to_end(&mut data).map_err(fail)?;
        out.push((n, data));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn the_newest_client_is_first() {
        let d = tempfile::tempdir().unwrap();
        let jar = |p: &str, files: &[&str]| {
            let p = d.path().join(p);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            let mut z = zip::ZipWriter::new(fs::File::create(p).unwrap());
            for f in files {
                z.start_file(*f, zip::write::SimpleFileOptions::default()).unwrap();
                z.write_all(b"png").unwrap();
            }
            z.finish().unwrap();
        };
        let item = [
            "assets/minecraft/textures/item/apple.png",
            "assets/minecraft/textures/item/stone_axe.png",
            "assets/minecraft/textures/item/a/b.png",
        ];
        jar(".minecraft/versions/1.21.4/1.21.4.jar", &item);
        jar(".minecraft/versions/26.4/26.4.jar", &item);
        jar(".minecraft/versions/26.4-rc1/26.4-rc1.jar", &item);
        jar(".minecraft/versions/fabric-loader/fabric-loader.jar", &["x"]);
        jar("data/PrismLauncher/libraries/com/mojang/minecraft/26.5/minecraft-26.5-client.jar", &item);
        let all = clients_in(d.path(), &d.path().join("data"));
        assert_eq!(all.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(), ["26.5", "26.4", "26.4-rc1", "1.21.4"]);
        let names = |k| textures(&all[0].1, k).unwrap().into_iter().map(|t| t.0).collect::<Vec<_>>();
        assert_eq!(
            (names("tool"), names("")),
            (vec!["stone_axe".into(), "apple".into()], vec!["apple".to_owned(), "stone_axe".into()])
        );
    }
}
