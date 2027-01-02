//! Geyser'ın NetherNet bağlantısı (Bedrock 26.60'tan beri tek yol) Android'de.
//!
//! Geyser'ın WebRTC kitaplığı bilgisayar Linux'u için derlenmiştir, Termux'taki Java onu açamaz. Android için derlenen
//! hâli (android/webrtc) programın içindedir ve Java'ya ayarla gösterilir. Kitaplığın Geyser'daki Java tarafı birebir
//! aynı değilse verilmez: yanlış çağrı sunucuyu düşürebilir.
use crate::util::write_atomic;
use crate::{Error, Result};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Cursor, Read, Seek};
use std::path::{Path, PathBuf};
use zip::ZipArchive;

const LIBRARY: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/libdatachannel-java.so"));
/// android/webrtc/surface.py'nin çıktısı.
const SURFACE: &str = include_str!(concat!(env!("OUT_DIR"), "/surface.txt"));
const PACKAGE: &str = "tel/schich/libdatachannel/";
const PROPERTY: &str = "-Dlibdatachannel.native.datachannel-java.path=";

/// Sunucuda Geyser varsa Java'ya verilecek ayar. Hata: bu Geyser ile kullanılamıyor (konsola yazılır).
pub fn argument(server: &Path) -> Result<Option<String>> {
    if LIBRARY.is_empty() {
        return Ok(None);
    }
    let Some(found) = geyser(server).and_then(|jar| surface_of(&jar)) else { return Ok(None) };
    if found != SURFACE {
        return Err(Error::new(
            "Geyser'ın bu sürümünün yeni bağlantı yöntemi (NetherNet) telefonda açılamaz. Spypaper'ı güncelle.",
        ));
    }
    let hash: String = Sha256::digest(LIBRARY).iter().take(6).map(|b| format!("{b:02x}")).collect();
    let dir = std::env::home_dir().unwrap_or_default().join(".cache").join("spypaper-webrtc");
    let file = dir.join(format!("{hash}.so"));
    if fs::metadata(&file).map_or(0, |m| m.len()) != LIBRARY.len() as u64 {
        let fail = |e: std::io::Error| Error::new("Kaydedilemedi: {e}").with("e", e);
        fs::create_dir_all(&dir).and_then(|()| write_atomic(&file, LIBRARY)).map_err(fail)?;
    }
    Ok(Some(format!("{PROPERTY}{}", file.display())))
}

fn geyser(server: &Path) -> Option<PathBuf> {
    ["plugins", "mods"].iter().find_map(|d| {
        let names = fs::read_dir(server.join(d)).ok()?.flatten().map(|e| e.path());
        names.into_iter().find(|p| {
            let n = p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
            n.starts_with("geyser") && n.ends_with(".jar")
        })
    })
}

/// Jar'daki yerel yöntemler, sıralı; kitaplık yoksa (eski Geyser) `None`.
fn surface_of(jar: &Path) -> Option<String> {
    let mut zip = ZipArchive::new(File::open(jar).ok()?).ok()?;
    read(&mut zip).or_else(|| {
        // Fabric ve NeoForge: kitaplık ayrı bir jar olarak içindedir
        let inner = zip.file_names().find(|n| n.contains("libdatachannel-java") && n.ends_with(".jar"))?.to_owned();
        let mut data = Vec::new();
        zip.by_name(&inner).ok()?.take(64 << 20).read_to_end(&mut data).ok()?;
        read(&mut ZipArchive::new(Cursor::new(data)).ok()?)
    })
}

fn read<R: Read + Seek>(zip: &mut ZipArchive<R>) -> Option<String> {
    let names: Vec<String> =
        zip.file_names().filter(|n| n.starts_with(PACKAGE) && n.ends_with(".class")).map(str::to_owned).collect();
    let mut all = Vec::new();
    for n in names {
        let mut data = Vec::new();
        zip.by_name(&n).ok()?.take(4 << 20).read_to_end(&mut data).ok()?;
        let class = &n[PACKAGE.len()..n.len() - ".class".len()];
        all.extend(natives(&data)?.into_iter().map(|m| format!("{class}.{m}\n")));
    }
    all.sort();
    (!all.is_empty()).then(|| all.concat())
}

/// Sınıf dosyasındaki `native` yöntemler: "ad(tür)dönüş".
fn natives(data: &[u8]) -> Option<Vec<String>> {
    let u2 = |at: usize| data.get(at..at + 2).map(|b| usize::from(u16::from_be_bytes([b[0], b[1]])));
    let u4 = |at: usize| data.get(at..at + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize);
    let count = u2(8)?;
    let (mut text, mut at, mut i) = (vec![""; count], 10, 1);
    while i < count {
        let tag = *data.get(at)?;
        at += match tag {
            1 => {
                let size = u2(at + 1)?;
                text[i] = std::str::from_utf8(data.get(at + 3..at + 3 + size)?).unwrap_or("");
                3 + size
            }
            5 | 6 => 9,
            3 | 4 | 9..=12 | 17 | 18 => 5,
            15 => 4,
            7 | 8 | 16 | 19 | 20 => 3,
            _ => return None,
        };
        i += if matches!(tag, 5 | 6) { 2 } else { 1 }; // long ve double iki yer kaplar
    }
    at += 6;
    at += 2 + 2 * u2(at)?;
    let mut out = Vec::new();
    for methods in [false, true] {
        let total = u2(at)?;
        at += 2;
        for _ in 0..total {
            let (flags, name, kind, attributes) = (u2(at)?, u2(at + 2)?, u2(at + 4)?, u2(at + 6)?);
            at += 8;
            for _ in 0..attributes {
                at += 6 + u4(at + 2)?;
            }
            if methods && flags & 0x0100 != 0 {
                out.push(format!("{}{}", text.get(name)?, text.get(kind)?));
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// `package tel.schich.libdatachannel; class A { native int b(String s, long d); void c() {} static native void a(); }`
    const CLASS: &[u8] = include_bytes!("../tests/native.class");

    fn jar(at: &Path, files: &[(&str, &[u8])]) {
        let mut z = zip::ZipWriter::new(File::create(at).unwrap());
        for (n, d) in files {
            z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(d).unwrap();
        }
        z.finish().unwrap();
    }

    #[test]
    fn native_methods_are_listed() {
        let want = "A.a()V\nA.b(Ljava/lang/String;J)I\n";
        let d = tempfile::tempdir().unwrap();
        fs::create_dir(d.path().join("mods")).unwrap();
        let inner = d.path().join("i.jar");
        jar(&inner, &[("tel/schich/libdatachannel/A.class", CLASS), ("x/A.class", CLASS)]);
        assert_eq!(surface_of(&inner).unwrap(), want);
        let outer = d.path().join("mods/Geyser-Fabric-1.jar");
        jar(&outer, &[("META-INF/jars/libdatachannel-java-0.24.jar", &fs::read(&inner).unwrap())]);
        assert_eq!(geyser(d.path()).as_deref(), Some(outer.as_path()));
        assert_eq!(surface_of(&outer).unwrap(), want);
        jar(&outer, &[("a.txt", b"")]);
        assert_eq!(surface_of(&outer), None);
        assert_eq!(natives(&CLASS[..40]), None);
    }
}
