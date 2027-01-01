//! Bilgisayar açılınca Spypaper'ı başlatma: Windows'ta kayıt defteri (HKCU\…\Run), Linux'ta ~/.config/autostart,
//! macOS'ta ~/Library/LaunchAgents.
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

const KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

fn reg(args: &[&str]) -> io::Result<std::process::Output> {
    let mut c = Command::new("reg");
    c.args(args);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000); // CREATE_NO_WINDOW
    c.output()
}

fn file(home: &Path) -> PathBuf {
    if cfg!(target_os = "macos") {
        return home.join("Library").join("LaunchAgents").join("io.github.tyraeldiablo.spypaper.plist");
    }
    home.join(".config").join("autostart").join("spypaper.desktop")
}

fn entry(exe: &str) -> String {
    if cfg!(target_os = "macos") {
        let exe = exe.replace('&', "&amp;").replace('<', "&lt;");
        return format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict>\n<key>Label</key>\
             <string>io.github.tyraeldiablo.spypaper</string>\n<key>ProgramArguments</key><array><string>{exe}</string>\
             </array>\n<key>RunAtLoad</key><true/>\n</dict></plist>\n"
        );
    }
    let exe = exe.replace('\\', "\\\\").replace('"', "\\\"").replace('$', "\\$").replace('`', "\\`").replace('%', "%%");
    format!("[Desktop Entry]\nType=Application\nName=Spypaper\nExec=\"{exe}\"\n")
}

pub fn enabled(exe: &Path) -> bool {
    if cfg!(windows) {
        let out = reg(&["query", KEY, "/v", "Spypaper"]).map(|o| String::from_utf8_lossy(&o.stdout).to_lowercase());
        return out.is_ok_and(|o| o.contains(&*exe.to_string_lossy().to_lowercase()));
    }
    std::env::home_dir().is_some_and(|h| file(&h).is_file())
}

pub fn set(exe: &Path, on: bool) -> io::Result<()> {
    let exe = exe.to_string_lossy();
    if cfg!(windows) {
        let value = format!("\"{exe}\"");
        let out = if on {
            reg(&["add", KEY, "/v", "Spypaper", "/t", "REG_SZ", "/d", &value, "/f"])?
        } else {
            reg(&["delete", KEY, "/v", "Spypaper", "/f"])?
        };
        let text = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        return if out.status.success() || !on { Ok(()) } else { Err(io::Error::other(text)) };
    }
    let home = std::env::home_dir().ok_or(io::ErrorKind::NotFound)?;
    write(&home, &exe, on)
}

fn write(home: &Path, exe: &str, on: bool) -> io::Result<()> {
    let p = file(home);
    if on {
        fs::create_dir_all(p.parent().unwrap_or(home))?;
        return fs::write(p, entry(exe));
    }
    if p.exists() {
        fs::remove_file(p)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_entry_is_written_and_removed() {
        let d = tempfile::tempdir().unwrap();
        write(d.path(), "/opt/Spy \"x\"/spypaper", true).unwrap();
        let text = fs::read_to_string(file(d.path())).unwrap();
        if cfg!(target_os = "linux") {
            assert!(text.contains("Exec=\"/opt/Spy \\\"x\\\"/spypaper\""), "{text}");
        }
        write(d.path(), "", false).unwrap();
        write(d.path(), "", false).unwrap();
        assert!(!file(d.path()).exists());
    }
}
