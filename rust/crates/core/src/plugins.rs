//! Eklenti / mod klasörü ve oyuncu listeleri (core/files.py: PluginStore, read_name_list).
use crate::util::read_text;
use crate::{detect, Error, Result, ServerProfile};
use serde_json::Value;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const OFF: &str = ".disabled";

/// Paper/Purpur/Spigot için plugins/, Fabric/Quilt/Forge/NeoForge için mods/ klasörü. Yazılım her seferinde yeniden
/// algılanır (Güncelle ile değişebilir).
pub struct PluginStore {
    profile: ServerProfile,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginFile {
    pub name: String,
    pub size: u64,
    pub enabled: bool,
}

fn fail(e: io::Error) -> Error {
    Error::new("İşlem başarısız: {e}").with("e", e)
}

impl PluginStore {
    pub fn new(profile: ServerProfile) -> Self {
        Self { profile }
    }

    pub fn folder(&self) -> PathBuf {
        let sp = self.profile.path();
        if !detect::is_modded(&sp) {
            return sp.join("plugins");
        }
        let custom = self.profile.text("mods_folder");
        if custom.is_empty() {
            sp.join("mods")
        } else {
            custom.into()
        }
    }

    /// Ad sırasıyla; `.jar.disabled` dosyaları devre dışı sayılır.
    pub fn list(&self) -> Vec<PluginFile> {
        let Ok(dir) = fs::read_dir(self.folder()) else { return Vec::new() };
        let mut v: Vec<PluginFile> = dir
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().into_string().ok()?;
                let low = name.to_lowercase();
                let enabled = low.ends_with(".jar");
                (enabled || low.ends_with(".jar.disabled")).then(|| PluginFile {
                    name,
                    size: fs::metadata(e.path()).map_or(0, |m| m.len()),
                    enabled,
                })
            })
            .collect();
        v.sort_by_cached_key(|f| (f.name.to_lowercase(), f.name.clone()));
        v
    }

    /// Klasörün içindeki dosyanın yolu. Yol içeren ad kabul edilmez: uzaktan gelen ad başka bir dosyayı gösteremesin.
    fn file(&self, name: &str) -> Result<PathBuf> {
        if name.is_empty() || name.contains(['/', '\\', ':']) || name == "." || name == ".." {
            return Err(Error::new("Geçersiz dosya adı: {name}").with("name", name));
        }
        Ok(self.folder().join(name))
    }

    pub fn add(&self, sources: &[PathBuf]) -> Result<()> {
        fs::create_dir_all(self.folder()).map_err(fail)?;
        for src in sources {
            let name = src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            fs::copy(src, self.file(&name)?).map_err(fail)?;
        }
        Ok(())
    }

    pub fn remove(&self, name: &str) -> Result<()> {
        match fs::remove_file(self.file(name)?) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(fail(e)),
            _ => Ok(()),
        }
    }

    /// Etkinse kapatır, kapalıysa açar; yeni adı döndürür.
    pub fn toggle(&self, name: &str) -> Result<String> {
        let new = name.strip_suffix(OFF).map_or_else(|| format!("{name}{OFF}"), str::to_owned);
        let (from, to) = (self.file(name)?, self.file(&new)?);
        if to.exists() {
            // aynı eklentinin açık ve kapalı hali birlikte: biri diğerinin üzerine yazılmasın
            return Err(Error::new("Hedef dosya zaten var: {name}").with("name", new));
        }
        fs::rename(from, to).map_err(fail)?;
        Ok(new)
    }
}

/// whitelist.json, ops.json, banned-players.json… içindeki adlar.
pub fn read_name_list(server_path: &Path, file: &str) -> Vec<String> {
    let text = read_text(&server_path.join(file)).unwrap_or_default();
    let Ok(Value::Array(a)) = serde_json::from_str(&text) else { return Vec::new() };
    a.iter().map(|e| e["name"].as_str().unwrap_or("?").to_owned()).collect()
}
