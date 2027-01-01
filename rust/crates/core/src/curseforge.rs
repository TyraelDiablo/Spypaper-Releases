//! CurseForge'dan Bedrock add-on'u arama ve indirme (resmi API, kullanıcının kendi anahtarıyla).
use crate::error::{Error, Result};
use crate::net::{Check, Net};
use crate::secrets::{protect, unprotect};
use crate::settings::Settings;
use serde::Serialize;
use serde_json::Value;
use std::path::{Path, PathBuf};

const API: &str = "https://api.curseforge.com/v1";
const SETTING: &str = "curseforge_key";

pub fn key(s: &Settings) -> String {
    unprotect(s.get(SETTING).as_str().unwrap_or(""))
}

/// Boş anahtar kaydı siler.
pub fn set_key(s: &Settings, key: &str) -> Result<()> {
    let key = key.trim();
    s.set(SETTING, if key.is_empty() { String::new() } else { protect(key) })
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Addon {
    pub id: u64,
    pub name: String,
    pub summary: String,
    pub downloads: u64,
    pub authors: String,
    pub url: String,
    /// Kurulabilecek en yeni dosya.
    pub file: Option<FileInfo>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct FileInfo {
    pub id: u64,
    pub name: String,
    pub versions: Vec<String>,
}

fn get(net: &Net, key: &str, path: &str) -> Result<Value> {
    if key.is_empty() {
        return Err(Error::new("CurseForge API anahtarı ayarlanmamış."));
    }
    let fail = |e: String| Error::new("CurseForge'a ulaşılamadı: {e}").with("e", e);
    let (code, body) = net.get_with(&format!("{API}{path}"), ("x-api-key", key)).map_err(fail)?;
    match code {
        401 | 403 => Err(Error::new("CurseForge API anahtarı geçersiz.")),
        200..=299 => serde_json::from_slice(&body).map_err(|e| fail(e.to_string())),
        _ => Err(fail(format!("HTTP {code}"))),
    }
}

fn game(net: &Net, key: &str) -> Result<u64> {
    let mut at = 0;
    loop {
        let v = get(net, key, &format!("/games?index={at}&pageSize=50"))?;
        let list = v["data"].as_array().map_or(&[][..], Vec::as_slice);
        if let Some(id) = list.iter().find(|g| g["slug"] == "minecraft-bedrock").and_then(|g| g["id"].as_u64()) {
            return Ok(id);
        }
        at += list.len();
        if list.is_empty() || at as u64 >= v["pagination"]["totalCount"].as_u64().unwrap_or(0) {
            return Err(Error::new("CurseForge'da Minecraft Bedrock bulunamadı."));
        }
    }
}

fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| if b.is_ascii_alphanumeric() { char::from(b).to_string() } else { format!("%{b:02X}") })
        .collect()
}

/// `(oyun kimliği, sonuçlar)`; kimlik sonraki aramalarda verilirse yeniden sorulmaz.
pub fn search(net: &Net, key: &str, known: Option<u64>, text: &str) -> Result<(u64, Vec<Addon>)> {
    let game = known.map_or_else(|| game(net, key), Ok)?;
    let q = format!("/mods/search?gameId={game}&searchFilter={}&sortField=2&sortOrder=desc&pageSize=30", encode(text));
    let v = get(net, key, &q)?;
    Ok((game, v["data"].as_array().into_iter().flatten().filter_map(addon).collect()))
}

fn addon(m: &Value) -> Option<Addon> {
    let text = |v: &Value| v.as_str().unwrap_or("").to_owned();
    let usable = |f: &&Value| {
        let n = text(&f["fileName"]).to_lowercase();
        [".mcaddon", ".mcpack", ".zip"].iter().any(|e| n.ends_with(e))
    };
    let file = m["latestFiles"].as_array().into_iter().flatten().filter(usable).max_by_key(|f| text(&f["fileDate"]));
    let authors = m["authors"].as_array().into_iter().flatten().filter_map(|a| a["name"].as_str());
    Some(Addon {
        id: m["id"].as_u64()?,
        name: text(&m["name"]),
        summary: text(&m["summary"]),
        downloads: m["downloadCount"].as_f64().unwrap_or(0.0) as u64,
        authors: authors.collect::<Vec<_>>().join(", "),
        url: Some(text(&m["links"]["websiteUrl"])).filter(|u| u.starts_with("https://")).unwrap_or_default(),
        file: file.and_then(|f| {
            let versions = f["gameVersions"].as_array().into_iter().flatten().filter_map(Value::as_str);
            Some(FileInfo {
                id: f["id"].as_u64()?,
                name: text(&f["fileName"]),
                versions: versions.map(str::to_owned).collect(),
            })
        }),
    })
}

/// Dosyayı `folder`a indirir. Yazar başka programlardan indirmeye izin vermiyorsa `None`: sayfası açılmalıdır.
pub fn download(
    net: &Net,
    key: &str,
    project: u64,
    file: u64,
    folder: &Path,
    progress: &mut dyn FnMut(u64, u64) -> bool,
) -> Result<Option<PathBuf>> {
    let f = get(net, key, &format!("/mods/{project}/files/{file}"))?;
    let Some(url) = f["data"]["downloadUrl"].as_str().filter(|u| u.starts_with("https://")) else { return Ok(None) };
    let sha1 = f["data"]["hashes"].as_array().into_iter().flatten().find(|h| h["algo"] == 1);
    let to = folder.join(format!("curseforge-{file}.mcaddon"));
    let check = Check::sha1(sha1.and_then(|h| h["value"].as_str()).unwrap_or(""));
    net.download(url, &to, &check, progress)?;
    Ok(Some(to))
}
