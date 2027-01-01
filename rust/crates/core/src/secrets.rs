//! Gizli alanların saklanması: Windows'ta DPAPI (yalnızca aynı Windows kullanıcısı çözebilir), diğer sistemlerde
//! base64 (yalnızca gizleme, şifreleme değil). Biçim Python sürümüyle aynıdır: `dpapi:` / `b64:` öneki.
use base64::{engine::general_purpose::STANDARD, Engine};

const DPAPI: &str = "dpapi:";
const B64: &str = "b64:";

pub fn protect(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    #[cfg(windows)]
    if let Some(enc) = dpapi::run(text.as_bytes(), true) {
        return format!("{DPAPI}{}", STANDARD.encode(enc));
    }
    format!("{B64}{}", STANDARD.encode(text))
}

/// Çözülemezse boş metin; öneksiz (eski, düz) değer olduğu gibi döner.
pub fn unprotect(stored: &str) -> String {
    let decode = |s: &str| STANDARD.decode(s).ok();
    if let Some(s) = stored.strip_prefix(DPAPI) {
        #[cfg(windows)]
        return decode(s)
            .and_then(|b| dpapi::run(&b, false))
            .and_then(|b| String::from_utf8(b).ok())
            .unwrap_or_default();
        #[cfg(not(windows))]
        {
            let _ = s;
            return String::new();
        }
    }
    match stored.strip_prefix(B64) {
        Some(s) => decode(s).and_then(|b| String::from_utf8(b).ok()).unwrap_or_default(),
        None => stored.to_owned(),
    }
}

#[cfg(windows)]
mod dpapi {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    pub fn run(data: &[u8], protect: bool) -> Option<Vec<u8>> {
        let src = CRYPT_INTEGER_BLOB { cbData: u32::try_from(data.len()).ok()?, pbData: data.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
        // SAFETY: src çağrı boyunca yaşayan `data`yı gösterir ve değiştirilmez; out'u Windows ayırır, kopyalanıp bırakılır.
        unsafe {
            let ok = if protect {
                CryptProtectData(&src, null(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
            } else {
                CryptUnprotectData(&src, null_mut(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
            };
            if ok == 0 || out.pbData.is_null() {
                return None;
            }
            let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
            LocalFree(out.pbData.cast());
            Some(v)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        for s in ["", "anahtar-ğüşİ", "x"] {
            assert_eq!(unprotect(&protect(s)), s);
        }
        assert_eq!(unprotect("duz-metin"), "duz-metin");
        assert_eq!(unprotect("b64:%%%"), "");
        assert_eq!(unprotect("dpapi:AAAA"), "");
        #[cfg(windows)]
        assert!(protect("x").starts_with(DPAPI));
    }
}
