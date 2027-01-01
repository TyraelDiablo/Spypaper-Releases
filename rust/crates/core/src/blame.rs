//! Çökmede suçlu eklenti ya da mod tahmini (core/blame.py). Java yığın izindeki paketler plugins/ ve mods/ içindeki
//! jar'ların paketleriyle eşleştirilir; ad veren hata satırları da okunur. Sonuç bir tahmindir.
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

/// Minecraft'ın, sunucu yazılımının ve ortak kütüphanelerin paketleri sayılmaz.
const IGNORE: [&str; 42] = [
    "java.",
    "javax.",
    "jdk.",
    "sun.",
    "com.sun.",
    "net.minecraft.",
    "com.mojang.",
    "org.bukkit.",
    "org.spigotmc.",
    "io.papermc.",
    "ca.spottedleaf.",
    "net.neoforged.",
    "net.minecraftforge.",
    "net.fabricmc.",
    "cpw.mods.",
    "org.spongepowered.",
    "com.google.",
    "org.apache.",
    "io.netty.",
    "it.unimi.",
    "org.slf4j.",
    "org.joml.",
    "net.kyori.",
    "org.objectweb.",
    "kotlin.",
    "kotlinx.",
    "com.fasterxml.",
    "org.yaml.",
    "org.jline.",
    "net.md_5.",
    "com.destroystokyo.",
    "co.aikar.",
    "org.purpurmc.",
    "dev.folia.",
    "org.eclipse.",
    "oshi.",
    "com.zaxxer.",
    "org.checkerframework.",
    "org.lwjgl.",
    "com.llamalad7.",
    "org.openjdk.",
    "org.jetbrains.",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suspect {
    pub file: String,
    pub score: u32,
    /// Hata satırında adı geçiyor (yığın izinden değil).
    pub named: bool,
}

fn ignored(name: &str) -> bool {
    IGNORE.iter().any(|p| name.starts_with(p))
}

fn jars(server: &Path) -> Vec<PathBuf> {
    let dirs = ["plugins", "mods"].map(|d| server.join(d));
    let all = dirs.iter().flat_map(|d| fs::read_dir(d).into_iter().flatten().flatten()).map(|e| e.path());
    let mut all: Vec<PathBuf> = all.filter(|p| p.extension().is_some_and(|e| e == "jar")).collect();
    all.sort();
    all
}

/// Jar'daki sınıfların en çok üç parçalı paket önekleri.
fn packages(jar: &Path) -> HashSet<String> {
    let names = || {
        Some(zip::ZipArchive::new(fs::File::open(jar).ok()?).ok()?.file_names().map(str::to_owned).collect::<Vec<_>>())
    };
    let of = |n: &String| {
        let mut p: Vec<&str> = n.strip_suffix(".class").filter(|n| !n.starts_with("META-INF/"))?.split('/').collect();
        p.pop();
        (p.len() >= 2).then(|| p[..p.len().min(3)].join("."))
    };
    names().unwrap_or_default().iter().filter_map(of).filter(|p| !ignored(&format!("{p}."))).collect()
}

/// En olası üç suçlu.
pub fn suspects(text: &str, server: &Path) -> Vec<Suspect> {
    static CLASSES: LazyLock<[Regex; 2]> = LazyLock::new(|| {
        [
            r"\bat (?:[\w.$/@-]+//)?([a-zA-Z_][\w$]*(?:\.[a-zA-Z_][\w$]*){2,})\.[\w$<>]+\(",
            r"(?:Caused by|Exception in [^:\n]*): ([a-zA-Z_][\w$]*(?:\.[a-zA-Z_][\w$]*){2,})",
        ]
        .map(|r| Regex::new(r).unwrap())
    });
    static NAMED: LazyLock<[Regex; 8]> = LazyLock::new(|| {
        [
            r"Error occurred while enabling (\S+)",
            r"Could not load '(?:plugins|mods)[/\\]([^']+)'",
            r"Mod '[^']*' \(([\w-]+)\)[^\n]* (?:requires|is incompatible)",
            r"Mixin apply for mod ([\w-]+) failed",
            r"mixins? config ([\w.-]+?)\.mixins\.json",
            r"Plugin (\S+) generated an exception",
            r"Error analyzing \[[^\]]*?([^/\\\]]+\.jar)\]",
            r"Could not pass event \S+ to (\S+)",
        ]
        .map(|r| Regex::new(r).unwrap())
    });
    if text.is_empty() {
        return Vec::new();
    }
    let jars = jars(server);
    let name = |p: &PathBuf| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let (mut owner, mut named): (HashMap<String, String>, Vec<(String, String)>) = Default::default();
    for j in &jars {
        for p in packages(j) {
            owner.entry(p).or_insert_with(|| name(j));
        }
        // "essentialsx-2.20.1" -> "essentialsx"
        let full = name(j).trim_end_matches(".jar").to_lowercase();
        let cut = full.match_indices(['-', '_', '+', ' ']).map(|(i, _)| i).find(|i| {
            let rest = full[i + 1..].strip_prefix('v').unwrap_or(&full[i + 1..]);
            rest.starts_with(|c: char| c.is_ascii_digit())
        });
        named.push((full[..cut.unwrap_or(full.len())].to_owned(), name(j)));
        named.push((full, name(j)));
    }
    let mut out: Vec<Suspect> = Vec::new();
    let mut hit = |file: &str, score: u32, by_name: bool| match out.iter_mut().find(|s| s.file == file) {
        Some(s) => {
            s.score += score;
            s.named |= by_name;
        }
        None => out.push(Suspect { file: file.to_owned(), score, named: by_name }),
    };
    for c in CLASSES.iter().flat_map(|r| r.captures_iter(text)) {
        if ignored(&c[1]) {
            continue;
        }
        let parts: Vec<&str> = c[1].split('.').collect();
        if let Some(f) = [3, 2].iter().find_map(|n| owner.get(&parts[..*n].join("."))) {
            hit(f, 1, false);
        }
    }
    for c in NAMED.iter().flat_map(|r| r.captures_iter(text)) {
        let raw = c[1].trim_matches(['\'', '"', '[', ']', ':', ',']).to_lowercase();
        let raw = raw.trim_end_matches(".jar");
        let plain = raw.replace('-', "");
        let same = |k: &str| k == raw || k.replace('-', "") == plain;
        if let Some((_, f)) = named.iter().find(|(k, _)| k == raw).or_else(|| named.iter().find(|(k, _)| same(k))) {
            hit(f, 5, true);
        }
    }
    out.sort_by_key(|s| std::cmp::Reverse(s.score));
    out.truncate(3);
    out
}

/// Konsolun sonu ve (yeniyse) son çökme raporu.
pub fn crash_text(server: &Path, console: &[String]) -> String {
    let mut text = console[console.len().saturating_sub(400)..].join("\n");
    let newest = fs::read_dir(server.join("crash-reports")).into_iter().flatten().flatten().filter_map(|e| {
        let t = e.metadata().ok()?.modified().ok()?;
        (e.path().extension()? == "txt").then(|| (t, e.path()))
    });
    if let Some((t, p)) = newest.max() {
        if t.elapsed().is_ok_and(|e| e < Duration::from_secs(600)) {
            let raw = fs::read(p).unwrap_or_default();
            text.push('\n');
            text.push_str(&String::from_utf8_lossy(&raw[..raw.len().min(200_000)]));
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn jar(path: &Path, classes: &[&str]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut z = zip::ZipWriter::new(fs::File::create(path).unwrap());
        for c in classes {
            z.start_file(*c, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(b"x").unwrap();
        }
        z.finish().unwrap();
    }

    #[test]
    fn stack_and_names_point_to_jars() {
        let d = tempfile::tempdir().unwrap();
        jar(
            &d.path().join("plugins/Shop-2.1.jar"),
            &["com/acme/shop/Main.class", "com/acme/shop/a/B.class", "com/google/common/X.class"],
        );
        jar(&d.path().join("plugins/World-Edit_v7.jar"), &["com/sk89q/worldedit/A.class"]);
        let text = "java.lang.NullPointerException\n\tat com.acme.shop.a.B.run(B.java:3)\n\tat com.acme.shop.Main.x(Main.java:1)\n\tat com.google.common.X.y(X.java)\n\tat net.minecraft.server.Main.main(Main.java)\nError occurred while enabling WorldEdit v7 (Is it up to date?)";
        let s = suspects(text, d.path());
        let row = |s: &Suspect| (s.file.clone(), s.score, s.named);
        assert_eq!(
            s.iter().map(row).collect::<Vec<_>>(),
            [("World-Edit_v7.jar".into(), 5, true), ("Shop-2.1.jar".into(), 2, false)]
        );
        assert!(suspects("her şey yolunda", d.path()).is_empty());
        fs::create_dir_all(d.path().join("crash-reports")).unwrap();
        fs::write(d.path().join("crash-reports/c.txt"), "at com.acme.shop.Main.x(a)").unwrap();
        assert!(crash_text(d.path(), &["son satır".into()]).contains("son satır\nat com.acme"));
    }
}
