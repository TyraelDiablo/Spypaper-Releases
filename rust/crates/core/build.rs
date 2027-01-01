//! Google Drive istemci bilgileri depoda tutulmaz; `src/gdrive_client.json` varsa derlenirken programa eklenir.
use std::{env, fs, path::Path};

fn main() {
    let from = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../../src/gdrive_client.json");
    println!("cargo:rerun-if-changed={}", from.display());
    let text = fs::read(&from).unwrap_or_else(|_| b"{}".to_vec());
    if text == b"{}" && env::var("PROFILE").is_ok_and(|p| p == "release") {
        println!("cargo:warning=src/gdrive_client.json yok: bu derlemede Google Drive yedeği çalışmaz.");
    }
    fs::write(Path::new(&env::var("OUT_DIR").unwrap()).join("gdrive_client.json"), text).unwrap();
}
