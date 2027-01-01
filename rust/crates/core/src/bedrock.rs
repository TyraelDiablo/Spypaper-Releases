//! Bedrock Dedicated Server'ın tanınması (core/bedrock.py'nin çevrimdışı kısmı).
use crate::properties::Properties;
use crate::util::read_text;
use serde_json::Value;
use std::path::Path;

const META: &str = ".spypaper-bedrock.json";

pub fn exe_name() -> &'static str {
    if cfg!(windows) {
        "bedrock_server.exe"
    } else {
        "bedrock_server"
    }
}

pub fn is_bedrock(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && ["bedrock_server.exe", "bedrock_server", META].iter().any(|f| path.join(f).is_file())
}

fn meta(path: &Path) -> Value {
    read_text(&path.join(META)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null)
}

pub fn is_preview(path: &Path) -> bool {
    meta(path)["preview"].as_bool().unwrap_or(false)
}

pub fn installed_version(path: &Path) -> String {
    meta(path)["version"].as_str().unwrap_or_default().to_owned()
}

/// `worlds/` altındaki dünya klasörünün adı.
pub fn level_name(path: &Path) -> String {
    Properties::new(path).get("level-name").filter(|s| !s.is_empty()).unwrap_or_else(|| "Bedrock level".into())
}
