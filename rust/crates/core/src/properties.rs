//! server.properties: yorumlar, sıra, satır sonu ve kodlama korunarak okunur/yazılır.
use crate::util::write_atomic;
use crate::{Error, Result};
use std::path::{Path, PathBuf};

pub struct Properties {
    file: PathBuf,
}

struct Text {
    lines: Vec<String>,
    crlf: bool,
    /// Eski Minecraft sürümleri dosyayı ISO-8859-1 yazar; UTF-8 değilse aynı kodlamayla geri yazılır.
    latin1: bool,
}

fn key_value(line: &str) -> Option<(&str, &str)> {
    let s = line.trim();
    if s.starts_with('#') {
        return None;
    }
    s.split_once('=').map(|(k, v)| (k.trim(), v.trim()))
}

impl Properties {
    pub fn new(server_path: &Path) -> Self {
        Self { file: server_path.join("server.properties") }
    }

    pub fn exists(&self) -> bool {
        self.file.is_file()
    }

    fn read(&self) -> std::io::Result<Text> {
        let raw = std::fs::read(&self.file)?;
        let raw = raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&raw);
        let (text, latin1) = match std::str::from_utf8(raw) {
            Ok(s) => (s.to_owned(), false),
            Err(_) => (raw.iter().map(|&b| b as char).collect(), true),
        };
        Ok(Text { crlf: text.contains("\r\n"), lines: text.lines().map(str::to_owned).collect(), latin1 })
    }

    /// Dosyadaki sırayla (anahtar, değer). Dosya yoksa boş.
    pub fn load(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        for line in self.read().map(|t| t.lines).unwrap_or_default() {
            if let Some((k, v)) = key_value(&line) {
                match out.iter_mut().find(|(x, _)| x == k) {
                    Some(e) => e.1 = v.to_owned(), // Java gibi: aynı anahtar iki kez yazılmışsa sonuncusu geçerli
                    None => out.push((k.to_owned(), v.to_owned())),
                }
            }
        }
        out
    }

    pub fn get(&self, key: &str) -> Option<String> {
        self.load().into_iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    /// Verilen anahtarları günceller; dosyada olmayanlar sona eklenir.
    pub fn save(&self, values: &[(&str, &str)]) -> Result<()> {
        if !self.exists() {
            return Err(Error::new("server.properties dosyası bulunamadı!"));
        }
        let fail = |e: std::io::Error| Error::new("Kaydedilemedi: {e}").with("e", e);
        let mut t = self.read().map_err(fail)?;
        // değerdeki satır sonu dosyaya yeni bir ayar satırı sokamasın
        let line = |k: &str, v: &str| format!("{k}={}", v.replace(['\r', '\n'], " "));
        let mut written = Vec::new();
        for l in &mut t.lines {
            let hit = key_value(l).and_then(|(k, _)| values.iter().find(|(x, _)| *x == k));
            if let Some((k, v)) = hit {
                *l = line(k, v);
                written.push(*k);
            }
        }
        for (k, v) in values.iter().filter(|(k, _)| !written.contains(k)) {
            t.lines.push(line(k, v));
        }
        let eol = if t.crlf { "\r\n" } else { "\n" };
        let text = t.lines.join(eol) + eol;
        let bytes = if t.latin1 && text.chars().all(|c| (c as u32) < 256) {
            text.chars().map(|c| c as u8).collect()
        } else {
            text.into_bytes()
        };
        write_atomic(&self.file, &bytes).map_err(fail)
    }

    /// Java sunucusunun dünya klasörü.
    pub fn level_name(&self) -> Result<String> {
        self.folder_setting("level-name", "world")
    }

    /// Klasör adı olarak kullanılan ayar, `/` ile ve sadeleşmiş ("./a/" -> "a"). Sunucu klasörünün dışını ya da
    /// kendisini (".") gösteren ad kabul edilmez: o "dünyayı" silmek bütün sunucuyu silerdi.
    pub(crate) fn folder_setting(&self, key: &str, default: &str) -> Result<String> {
        let name = self.get(key).filter(|s| !s.is_empty()).unwrap_or_else(|| default.into());
        let norm = name.replace('\\', "/");
        let parts: Vec<&str> = norm.split('/').filter(|p| !p.is_empty() && *p != ".").collect();
        if norm.starts_with('/') || norm.contains(':') || parts.is_empty() || parts.contains(&"..") {
            return Err(Error::new("level-name geçersiz: {name}").with("name", name));
        }
        Ok(parts.join("/"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(body: &[u8]) -> (tempfile::TempDir, Properties) {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("server.properties"), body).unwrap();
        let p = Properties::new(d.path());
        (d, p)
    }

    #[test]
    fn keeps_comments_order_and_line_endings() {
        let (d, p) = file(b"#not\r\nmotd=A\r\nlevel-name = dunya \r\n");
        p.save(&[("motd", "B=C"), ("yeni", "1\nop=x")]).unwrap();
        let got = std::fs::read(d.path().join("server.properties")).unwrap();
        assert_eq!(got, b"#not\r\nmotd=B=C\r\nlevel-name = dunya \r\nyeni=1 op=x\r\n");
        assert_eq!(p.level_name().unwrap(), "dunya");
    }

    #[test]
    fn latin1_is_not_damaged() {
        let (d, p) = file(b"motd=\xfc\n");
        p.save(&[("x", "1")]).unwrap();
        assert_eq!(std::fs::read(d.path().join("server.properties")).unwrap(), b"motd=\xfc\nx=1\n");
    }

    #[test]
    fn level_name_cannot_leave_the_server() {
        for bad in ["../x", "/etc", "a/../../b", "C:\\x", "..\\x", ".", "./", "x:y"] {
            assert!(file(format!("level-name={bad}\n").as_bytes()).1.level_name().is_err(), "{bad}");
        }
        for (name, want) in
            [("", "world"), ("./worlds/ana/", "worlds/ana"), ("a\\b", "a/b"), ("dünya 1.5", "dünya 1.5")]
        {
            assert_eq!(file(format!("level-name={name}\n").as_bytes()).1.level_name().unwrap(), want);
        }
    }
}
