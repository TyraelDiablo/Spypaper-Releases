use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

/// Yanına `.tmp` yazıp yerine taşır: yazarken elektrik giderse eski dosya sağlam kalır.
pub fn write_atomic(path: &Path, data: &[u8]) -> io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    let done = (|| {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, path)
    })();
    if done.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    done
}

/// Metin dosyası: baştaki BOM atılır, bozuk baytlar yer tutucuya döner (Python errors="replace").
pub fn read_text(path: &Path) -> io::Result<String> {
    let mut buf = Vec::new();
    fs::File::open(path)?.read_to_end(&mut buf)?;
    let body = buf.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&buf);
    Ok(String::from_utf8_lossy(body).into_owned())
}

pub fn random_bytes<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).expect("işletim sistemi rastgele sayı üretemedi");
    b
}

/// Python'daki `uuid.uuid4().hex[:10]`.
pub fn short_id() -> String {
    random_bytes::<5>().iter().map(|b| format!("{b:02x}")).collect()
}

/// Windows'ta dosyaya gizli (+ sistem) özniteliği verir/kaldırır; diğer sistemlerde bir şey yapmaz.
#[cfg(windows)]
pub fn hide_file(path: &Path, on: bool, system: bool) {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileAttributesW, SetFileAttributesW, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM, INVALID_FILE_ATTRIBUTES,
    };
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let both = FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM;
    // SAFETY: `wide` sıfırla biten geçerli bir UTF-16 yol ve çağrılar boyunca yaşıyor.
    unsafe {
        let a = GetFileAttributesW(wide.as_ptr());
        if a == INVALID_FILE_ATTRIBUTES {
            return;
        }
        let a = match (on, system) {
            (true, true) => a | both,
            (true, false) => a | FILE_ATTRIBUTE_HIDDEN,
            (false, _) => a & !both,
        };
        SetFileAttributesW(wide.as_ptr(), a);
    }
}

#[cfg(not(windows))]
pub fn hide_file(_path: &Path, _on: bool, _system: bool) {}

/// Windows'ta komut penceresi açılmasın.
pub fn no_window(cmd: &mut std::process::Command) -> &mut std::process::Command {
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(cmd, 0x0800_0000);
    cmd
}
