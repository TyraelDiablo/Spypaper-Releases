//! Spypaper'ı kaldırma, yalnızca Windows (core/uninstall.py). Yalnızca Spypaper'ın kendi oluşturduğu, adı bilinen
//! dosyalar silinir: exe Masaüstü'nde olabilir, klasörün tamamı hiç silinmez. Çalışan exe kendini silemediği için silme
//! işini Spypaper kapandıktan sonra bir .cmd betiği yapar.
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use walkdir::WalkDir;

/// Yeniden oluşturulabilenler.
const ALWAYS: [&str; 3] = ["cache", "Translation", "Icons"];
/// Kullanıcının verisi: "Ayarlarımı sakla" seçiliyse kalır.
const OWN: [&str; 7] = [
    "config.json",
    "config.json.bak",
    "config-3.1-dev.json",
    "config-3.1-dev.json.bak",
    "gdrive_token.json",
    "esplora_chats",
    "Languages",
];

/// Klasörde aynı adlı başka bir şey olabilir (ör. Masaüstü'nde "Icons"); içeriği Spypaper'ınkine benzemiyorsa dokunulmaz.
fn is_ours(p: &Path) -> bool {
    let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
    if fs::symlink_metadata(p).is_ok_and(|m| m.is_symlink()) {
        return false;
    }
    if name.starts_with("config") {
        let v: Value = fs::read(p).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default();
        return v.get("servers").is_some() || v.get("server_path").is_some();
    }
    if !p.is_dir() {
        return true;
    }
    if name == "cache" {
        let known = ["modrinth", "skins", "maps", "uploads"];
        let mut all = fs::read_dir(p).into_iter().flatten().flatten();
        return all.all(|e| known.contains(&&*e.file_name().to_string_lossy()));
    }
    let types: &[&str] = match &*name {
        "Translation" | "Languages" => &["json"],
        "Icons" => &["png"],
        "esplora_chats" => &["json", "tmp"],
        _ => return false,
    };
    let mut files = WalkDir::new(p).into_iter().flatten().filter(|e| !e.file_type().is_dir());
    files.all(|e| e.path().extension().is_some_and(|x| types.iter().any(|t| x.eq_ignore_ascii_case(t))))
}

/// Silinecekler; hepsi `base`in doğrudan içindedir.
pub fn targets(base: &Path, exe: &Path, keep: bool) -> Vec<PathBuf> {
    let name = exe.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let exes = [format!("{name}.old"), format!("{name}.new"), name];
    let own = OWN.iter().filter(|_| !keep).map(|n| (*n).to_owned());
    let all = ALWAYS.iter().map(|n| (*n).to_owned()).chain(own).chain(exes.into_iter().filter(|n| !n.is_empty()));
    all.map(|n| base.join(n)).filter(|p| fs::symlink_metadata(p).is_ok() && is_ours(p)).collect()
}

fn quoted(p: &Path) -> String {
    format!("\"{}\"", p.to_string_lossy().replace('%', "%%"))
}

/// Spypaper'ın kapanmasını bekler, siler, sonra kendini siler. Gizli ayar dosyaları kalıyorsa görünür yapılır.
pub fn script(pid: u32, base: &Path, exe: &Path, paths: &[PathBuf]) -> String {
    let log = r#">>"%TEMP%\spypaper_uninstall.log""#;
    let mut out = vec![
        "@echo off".to_owned(),
        "chcp 65001 >nul".into(),
        "setlocal".into(),
        "set /a n=0".into(),
        ":wait".into(),
        format!("tasklist /FI \"PID eq {pid}\" /NH 2>nul | find \" {pid} \" >nul || goto closed"),
        "set /a n+=1".into(),
        "if %n% geq 120 goto closed".into(),
        "ping -n 2 127.0.0.1 >nul".into(),
        "goto wait".into(),
        ":closed".into(),
    ];
    for n in &OWN[..5] {
        let p = base.join(n);
        if p.is_file() && !paths.contains(&p) {
            out.push(format!("attrib -s -h {} >nul 2>&1", quoted(&p)));
        }
    }
    for p in paths.iter().filter(|p| *p != exe) {
        let q = quoted(p);
        out.push(format!("if exist {q}\\ (rmdir /s /q {q} >nul 2>&1) else (del /f /q /a {q} >nul 2>&1)"));
        out.push(format!("if exist {q} echo silinemedi: {q} {log}"));
    }
    let q = quoted(exe);
    out.extend([
        "set /a n=0".into(),
        ":exe".into(),
        format!("del /f /q {q} >nul 2>&1"),
        format!("if not exist {q} goto done"),
        "set /a n+=1".into(),
        "if %n% geq 60 goto done".into(),
        "ping -n 2 127.0.0.1 >nul".into(),
        "goto exe".into(),
        ":done".into(),
    ]);
    if base.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().starts_with("spypaper")) {
        out.push(format!("rmdir {} >nul 2>&1", quoted(base))); // yalnızca boşsa silinir
    }
    out.push("(goto) 2>nul & del /f /q \"%~f0\"".into());
    out.join("\r\n") + "\r\n"
}

/// Betiği başlatır; çağıran ardından Spypaper'ı kapatmalı.
pub fn launch(base: &Path, exe: &Path, keep: bool) -> std::io::Result<()> {
    let bat = std::env::temp_dir().join(format!("spypaper_uninstall_{}.cmd", std::process::id()));
    fs::write(&bat, script(std::process::id(), base, exe, &targets(base, exe, keep)))?;
    let mut c = Command::new("cmd.exe");
    c.args(["/d", "/c"]).arg(bat).current_dir(std::env::temp_dir());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000 | 0x0000_0200); // penceresiz, yeni grup
    c.spawn().map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_files_of_ours_are_listed() {
        let d = tempfile::tempdir().unwrap();
        let b = d.path();
        for (f, t) in [
            ("Spypaper.exe", "MZ"),
            ("config.json", r#"{"servers": []}"#),
            ("config.json.bak", r#"{"baska": 1}"#),
            ("cache/skins/a.png", ""),
            ("Icons/tatil.jpg", ""),
            ("Languages/fi.json", "{}"),
            ("java/25/bin/java", ""),
            ("sunucu/server.jar", ""),
            ("Belgem.txt", ""),
        ] {
            fs::create_dir_all(b.join(f).parent().unwrap()).unwrap();
            fs::write(b.join(f), t).unwrap();
        }
        let exe = b.join("Spypaper.exe");
        let names = |keep| {
            let all = targets(b, &exe, keep);
            all.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect::<Vec<_>>()
        };
        assert_eq!(names(true), ["cache", "Spypaper.exe"]);
        assert_eq!(names(false), ["cache", "config.json", "Languages", "Spypaper.exe"]);
        let s = script(42, b, &exe, &targets(b, &exe, true));
        assert!(
            s.contains("PID eq 42") && s.contains("attrib -s -h") && !s.contains("Belgem") && !s.contains("sunucu")
        );
    }
}
