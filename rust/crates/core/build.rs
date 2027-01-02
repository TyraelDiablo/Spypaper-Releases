//! Derlerken programa eklenen dosyalar. Google Drive istemci bilgileri depoda tutulmaz; `src/gdrive_client.json` varsa derlenirken programa eklenir.
use std::{env, fs, path::Path};

fn main() {
    let from = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../../src/gdrive_client.json");
    println!("cargo:rerun-if-changed={}", from.display());
    let text = fs::read(&from).unwrap_or_else(|_| b"{}".to_vec());
    if text == b"{}" && env::var("PROFILE").is_ok_and(|p| p == "release") {
        println!("cargo:warning=src/gdrive_client.json yok: bu derlemede Google Drive yedeği çalışmaz.");
    }
    let out = env::var("OUT_DIR").unwrap();
    fs::write(Path::new(&out).join("gdrive_client.json"), text).unwrap();
    // Android: Geyser'ın NetherNet kitaplığı (android/webrtc/build.sh'nin o işlemciye ait çıktı klasörü); yoksa boş
    println!("cargo:rerun-if-env-changed=SPYPAPER_WEBRTC");
    let dir = env::var("SPYPAPER_WEBRTC").unwrap_or_default();
    for name in ["libdatachannel-java.so", "surface.txt"] {
        let file = Path::new(&dir).join(name);
        let data = if dir.is_empty() { Vec::new() } else { fs::read(&file).expect("SPYPAPER_WEBRTC") };
        fs::write(Path::new(&out).join(name), data).unwrap();
        if !dir.is_empty() {
            println!("cargo:rerun-if-changed={}", file.display());
        }
    }
}
