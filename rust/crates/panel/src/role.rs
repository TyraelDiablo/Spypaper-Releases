//! Uzak cihazın yetkisi. Masaüstü penceresi ve penceresiz sürümün ekrandaki koduyla giren tarayıcılar tam yetkilidir;
//! Spypaper Remote ile eşlenen cihaza ne yapabileceği bilgisayardan verilir.
use crate::call::Code;
use crate::call::Fail;
use regex::Regex;
use spypaper_core::error::Error;
use std::sync::LazyLock;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Yalnızca izler.
    View,
    /// Sunucuyu başlatıp durdurabilir, bakım modunu açıp kapatabilir.
    Control,
    #[default]
    Full,
}

/// İzleyen cihazın okuyabildikleri. Ayar dosyaları, notlar, parolalar ve Esplora sohbetleri burada değildir.
const VIEW: [&str; 31] = [
    "strings",
    "servers",
    "program",
    "legal",
    "job",
    "server.unlock",
    "server.open",
    "server.lock",
    "server.online",
    "server.console",
    "server.dashboard",
    "server.week",
    "server.usage",
    "server.perf",
    "server.spark",
    "server.events",
    "server.log_files",
    "server.players",
    "server.player",
    "server.player_history",
    "server.skin",
    "server.skin_state",
    "server.icons",
    "server.items",
    "server.map",
    "server.map_probe",
    "server.upkeep",
    "server.bedrock_players",
    "server.bedrock_player",
    "asleep",
    "wake",
];
const CONTROL: [&str; 4] = ["server.start", "server.stop", "server.restart", "server.maintenance"];

impl Role {
    pub const ALL: [Role; 3] = [Role::View, Role::Control, Role::Full];

    pub fn key(self) -> &'static str {
        match self {
            Role::View => "view",
            Role::Control => "control",
            Role::Full => "full",
        }
    }

    pub fn from_key(k: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.key() == k)
    }

    pub(crate) fn allows(self, method: &str) -> bool {
        match self {
            Role::Full => true,
            Role::Control => CONTROL.contains(&method) || VIEW.contains(&method),
            Role::View => VIEW.contains(&method),
        }
    }
}

pub(crate) fn denied() -> Fail {
    Fail { code: Code::Error, text: Error::new("Bu cihaza izin verilmemiş.") }
}

/// Oyuncuların IP adresleri sınırlı yetkili cihazlara gitmez.
pub(crate) fn mask_addresses(text: &str) -> String {
    static V4: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(?:[0-9]{1,3}\.){3}[0-9]{1,3}\b").unwrap());
    static V6: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(?:[0-9a-f]{1,4}:){3,7}[0-9a-f]{1,4}\b|\b(?:[0-9a-f]{1,4}:){1,6}:(?:[0-9a-f]{1,4}:?){1,6}\b")
            .unwrap()
    });
    V6.replace_all(&V4.replace_all(text, "•••"), "•••").into_owned()
}
