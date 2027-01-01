//! Velocity proxy: oluştururken seçilen port ve MOTD. velocity.toml'u Velocity ilk açılışta kendisi yazdığı için istenen
//! ayarlar bir dosyada bekler ve sonraki başlatmadan önce uygulanır.
use crate::util::{random_bytes, write_atomic};
use crate::{Error, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

const TOML: &str = "velocity.toml";
const PENDING: &str = ".spypaper-velocity.json";
const SECRET: &str = "forwarding.secret";

fn fail(e: std::io::Error) -> Error {
    Error::new("Kaydedilemedi: {e}").with("e", e)
}

fn quoted(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// İlk `[bölüm]`den önceki `key = …` satırını değiştirir ya da ekler; yorumlar ve sıra korunur.
fn set_top(lines: &mut Vec<String>, key: &str, value: &str) {
    let end = lines.iter().position(|l| l.trim_start().starts_with('[')).unwrap_or(lines.len());
    let new = format!("{key} = {value}");
    match lines[..end].iter().position(|l| l.split_once('=').is_some_and(|(k, _)| k.trim() == key)) {
        Some(i) => lines[i] = new,
        None => lines.insert(end, new),
    }
}

/// Yeni proxy: ayarlar ilk açılıştan sonra uygulanmak üzere saklanır, sunucularla paylaşılacak anahtar üretilir.
pub(crate) fn prepare(path: &Path, motd: &str, port: u16, online_mode: bool) -> Result<()> {
    let o =
        json!({"bind": format!("0.0.0.0:{port}"), "motd": motd, "online_mode": online_mode, "forwarding": "modern"});
    write_atomic(&path.join(PENDING), o.to_string().as_bytes()).map_err(fail)?;
    write_atomic(&path.join(SECRET), URL_SAFE_NO_PAD.encode(random_bytes::<12>()).as_bytes()).map_err(fail)
}

/// Bekleyen ayarları uygular; bekleyen yoksa ya da velocity.toml henüz oluşmadıysa bir şey yapmaz.
pub(crate) fn apply_pending(path: &Path) -> Result<()> {
    let (pending, toml) = (path.join(PENDING), path.join(TOML));
    let (Ok(o), Ok(text)) = (fs::read_to_string(&pending), fs::read_to_string(&toml)) else { return Ok(()) };
    let o: Value = serde_json::from_str(&o).unwrap_or_default();
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    for (key, from) in [("bind", "bind"), ("motd", "motd"), ("player-info-forwarding-mode", "forwarding")] {
        if let Some(v) = o[from].as_str() {
            set_top(&mut lines, key, &quoted(v));
        }
    }
    if let Some(v) = o["online_mode"].as_bool() {
        set_top(&mut lines, "online-mode", &v.to_string());
    }
    write_atomic(&toml, (lines.join("\n") + "\n").as_bytes()).map_err(fail)?;
    fs::remove_file(pending).map_err(fail)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_settings_wait_for_velocity_to_write_its_file() {
        let d = tempfile::tempdir().unwrap();
        prepare(d.path(), "Ağ \"1\"", 25577, true).unwrap();
        apply_pending(d.path()).unwrap();
        assert!(d.path().join(PENDING).exists());
        let toml = d.path().join(TOML);
        fs::write(&toml, "# not\nbind = \"0.0.0.0:25565\"\nonline-mode = false\n\n[servers]\nmotd = \"x\"\n").unwrap();
        apply_pending(d.path()).unwrap();
        let want = "# not\nbind = \"0.0.0.0:25577\"\nonline-mode = true\n\nmotd = \"Ağ \\\"1\\\"\"\n\
                    player-info-forwarding-mode = \"modern\"\n[servers]\nmotd = \"x\"\n";
        assert_eq!(fs::read_to_string(&toml).unwrap(), want);
        assert!(!d.path().join(PENDING).exists());
        assert_eq!(fs::read_to_string(d.path().join(SECRET)).unwrap().len(), 16);
    }
}
