//! Lisanssız oyuncular için giriş sistemi (core/offline_auth.py): sunucu `online-mode=false` çalışırken her oyuncu
//! /register ve /login ile şifre koyar. Fabric ve NeoForge'da EasyAuth modu, Paper ailesinde AuthMeReloaded eklentisi.
use crate::error::{Error, Result};
use crate::modrinth;
use crate::net::Net;
use crate::properties::Properties;
use crate::software::Kind;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Login {
    pub name: &'static str,
    project: &'static str,
    loader: &'static str,
    folder: &'static str,
    file: &'static str,
    /// Şifre sıfırlama komutunun adı.
    reset: &'static str,
}

impl Login {
    pub fn of(kind: Kind) -> Option<Self> {
        let easy = |loader| Login {
            name: "EasyAuth",
            project: "aZj58GfX",
            loader,
            folder: "mods",
            file: "easyauth",
            reset: "auth remove",
        };
        let authme = |loader| Login {
            name: "AuthMeReloaded",
            project: "9js4IEHC",
            loader,
            folder: "plugins",
            file: "authme",
            reset: "authme unregister",
        };
        match kind {
            Kind::Fabric => Some(easy("fabric")),
            Kind::NeoForge => Some(easy("neoforge")),
            Kind::Paper | Kind::Purpur => Some(authme("paper")),
            Kind::Folia => Some(authme("folia")),
            _ => None,
        }
    }

    fn jar(&self, server: &Path) -> Option<PathBuf> {
        let all = fs::read_dir(server.join(self.folder)).into_iter().flatten().flatten();
        let mine = |n: &str| n.starts_with(self.file) && n.ends_with(".jar");
        all.filter(|e| mine(&e.file_name().to_string_lossy().to_lowercase())).map(|e| e.path()).max()
    }

    pub fn installed(&self, server: &Path) -> bool {
        self.jar(server).is_some()
    }

    pub fn reset_command(&self, player: &str) -> String {
        format!("{} {player}", self.reset)
    }

    /// Gerekirse kurar, sonra sunucuyu lisanssız oyunculara açar. Kurulan dosya.
    pub fn enable(
        &self,
        net: &Net,
        server: &Path,
        mc: &str,
        progress: &mut dyn FnMut(u64, u64) -> bool,
    ) -> Result<String> {
        let file = match self.jar(server) {
            Some(j) => j.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            None => {
                let loaders = [self.loader.to_owned()];
                let found =
                    if mc.is_empty() { Vec::new() } else { modrinth::versions(net, self.project, &loaders, mc)? };
                let v = found.into_iter().next().ok_or_else(|| {
                    let e = Error::new("{name} için {mc} sürümüne uygun bir sürüm bulunamadı.");
                    e.with("name", self.name).with("mc", if mc.is_empty() { "?" } else { mc })
                })?;
                let r = modrinth::install(net, &server.join(self.folder), &v, &loaders, mc, progress)?;
                r.files.join(", ")
            }
        };
        Properties::new(server).save(&[("online-mode", "false")])?;
        Ok(file)
    }

    /// Önce yalnızca lisanslı hesaplara kapatır, sonra giriş sistemini kaldırır; kayıtlı şifreler klasöründe kalır.
    pub fn disable(&self, server: &Path) -> Result<()> {
        Properties::new(server).save(&[("online-mode", "true")])?;
        match self.jar(server) {
            Some(j) => fs::remove_file(j).map_err(|e| Error::new("İşlem başarısız: {e}").with("e", e)),
            None => Ok(()),
        }
    }
}

pub fn online_mode(server: &Path) -> bool {
    Properties::new(server).get("online-mode").is_none_or(|v| v.eq_ignore_ascii_case("true"))
}
