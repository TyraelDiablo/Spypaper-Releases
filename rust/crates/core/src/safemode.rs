//! Güvenli mod ve PIN (core/safemode.py).
//! 0 kapalı · 1 tehlikeli komutlar onay ister · 2 tehlikeliler engellenir, diğerleri onay ister · 3 salt okunur.
//! Panelin kendi iç komutları (save-all, list, bakım) bu denetime girmez.
use crate::util::random_bytes;
use regex::Regex;
use sha2::Sha256;
use std::sync::LazyLock;

pub const LEVELS: [&str; 4] = ["Devre dışı", "Düşük", "Orta", "Yüksek"];
pub const LEVEL_INFO: [&str; 4] = [
    "Tüm komutlar serbest.",
    "Tehlikeli komutlar onay ister.",
    "Tehlikeli komutlar engellenir, diğer komutlar onay ister.",
    "Salt okunur: komut gönderilemez, eklenti ve ayarlar değiştirilemez.",
];

/// Sunucuyu, dünyayı ya da yetkileri kalıcı etkileyen komutlar.
const DANGEROUS: [&str; 37] = [
    "stop",
    "restart",
    "reload",
    "rl",
    "op",
    "deop",
    "ban",
    "ban-ip",
    "pardon",
    "pardon-ip",
    "whitelist",
    "allowlist",
    "permission",
    "kill",
    "clear",
    "fill",
    "clone",
    "setblock",
    "worldborder",
    "difficulty",
    "gamerule",
    "save-off",
    "forceload",
    "kick",
    "execute",
    "function",
    "data",
    "attribute",
    "datapack",
    "jfr",
    "debug",
    "perf",
    "plugins",
    "pl",
    "lp",
    "luckperms",
    "wipe",
];
const MASS: [&str; 8] = ["tp", "teleport", "give", "effect", "gamemode", "xp", "experience", "enchant"];
static EVERYONE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"@[ae]\b").unwrap());

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    /// Kullanıcıya sorulmalı; neden boş olabilir.
    Confirm(&'static str),
    Block(&'static str),
}

/// Komutun adı: baştaki `/` ve ad alanı (`minecraft:`, `bukkit:`…) atılmış, küçük harfli.
pub fn command_root(cmd: &str) -> String {
    let first = cmd.trim().trim_start_matches('/').split_whitespace().next().unwrap_or("").to_lowercase();
    first.rsplit(':').next().unwrap_or("").to_owned()
}

pub fn is_dangerous(cmd: &str) -> bool {
    let root = command_root(cmd);
    DANGEROUS.contains(&root.as_str()) || (EVERYONE.is_match(cmd) && MASS.contains(&root.as_str()))
}

pub fn check(level: i64, cmd: &str) -> Verdict {
    match (level, is_dangerous(cmd)) {
        (..=0, _) => Verdict::Allow,
        (1, true) => Verdict::Confirm("Bu komut tehlikeli olarak işaretli."),
        (1, false) => Verdict::Allow,
        (2, true) => Verdict::Block("Güvenli mod (Orta): tehlikeli komutlar engellendi."),
        (2, false) => Verdict::Confirm(""),
        (3.., _) => Verdict::Block("Güvenli mod (Yüksek): komut gönderilemez."),
    }
}

// ------------------------------------------------------------------ PIN
const ROUNDS: u32 = 200_000;

fn derive(pin: &str, salt: &[u8]) -> [u8; 32] {
    pbkdf2::pbkdf2_hmac_array::<Sha256, 32>(pin.as_bytes(), salt, ROUNDS)
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) || !s.is_ascii() {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}

/// `tuz$özet` (onaltılık); Python sürümüyle aynı biçim.
pub fn hash_pin(pin: &str) -> String {
    let salt = random_bytes::<16>();
    format!("{}${}", hex(&salt), hex(&derive(pin, &salt)))
}

pub fn verify_pin(pin: &str, stored: &str) -> bool {
    let Some((salt, want)) = stored.split_once('$') else { return false };
    let (Some(salt), Some(want)) = (unhex(salt), unhex(want)) else { return false };
    let got = derive(pin, &salt);
    // süre, kaç baytın tuttuğunu ele vermesin
    want.len() == got.len() && got.iter().zip(&want).fold(0, |d, (a, b)| d | (a ^ b)) == 0
}
