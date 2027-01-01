//! Konsol / log satırının yorumlanması.
use regex::Regex;
use std::sync::LazyLock;

// "[12:00:00 INFO]: ", "[12:00:00] [Server thread/INFO] [minecraft/…]: " | Bedrock "[2026-12-04 14:00:00:123 INFO] "
static PREFIX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:NO LOG FILE! - )?[\d\-: ]*(?:(?:\[[^\]]*\]\s*)+:\s+|\[[^\]]*\]\s+)").unwrap());
static ANSI: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\x1b\[[0-9;]*[A-Za-z]").unwrap());
static LEVEL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\[/ ](INFO|WARN|ERROR|FATAL|SEVERE)\]").unwrap());
static LOGFMT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\[(\d\d:\d\d:\d\d)\] \[[^\]]*/(INFO|WARN|ERROR|FATAL|DEBUG)\]: ?(.*)$").unwrap());
static NOISE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(Thread RCON Client .* (started|shutting down)|RCON Client .* shutting down)").unwrap()
});

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Error,
    Warn,
    Cmd,
    Info,
    Plain,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Error => "error",
            Kind::Warn => "warn",
            Kind::Cmd => "cmd",
            Kind::Info => "info",
            Kind::Plain => "plain",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Ready,
    Stopping,
}

pub fn strip_ansi(line: &str) -> std::borrow::Cow<'_, str> {
    ANSI.replace_all(line, "")
}

/// Saat/düzey önekinden sonraki ileti.
pub fn message(line: &str) -> &str {
    PREFIX.find(line).map_or(line, |m| &line[m.end()..])
}

/// Satır sunucunun açıldığını ya da durduğunu mu bildiriyor? Yalnızca iletinin başına bakılır: sohbete
/// "Stopping server" yazan oyuncu durumu değiştiremez.
pub fn phase(line: &str) -> Option<Phase> {
    let clean = strip_ansi(line);
    let msg = message(&clean);
    let starts = |list: &[&str]| list.iter().any(|p| msg.starts_with(p));
    if starts(&["Done (", "For help, type", "Server started."]) {
        Some(Phase::Ready)
    } else if starts(&["Stopping server", "Stopping the server", "Server stop requested"]) {
        Some(Phase::Stopping)
    } else {
        None
    }
}

pub fn classify(text: &str) -> Kind {
    let head = text.char_indices().nth(60).map_or(text, |(i, _)| &text[..i]);
    let level = LEVEL.captures(head).map_or("", |c| c.get(1).unwrap().as_str());
    if matches!(level, "ERROR" | "FATAL" | "SEVERE") || text.contains("Exception") {
        Kind::Error
    } else if level == "WARN" {
        Kind::Warn
    } else if text.contains("issued server command:") {
        Kind::Cmd
    } else if level == "INFO" {
        Kind::Info
    } else {
        Kind::Plain
    }
}

/// latest.log biçimini konsol biçimine çevirir; RCON bağlantı gürültüsü için `None`.
pub fn normalize(line: &str) -> Option<String> {
    let line = line.trim_end_matches(['\r', '\n']);
    let out = match LOGFMT.captures(line) {
        Some(c) => format!("[{} {}]: {}", &c[1], &c[2], &c[3]),
        None => line.to_owned(),
    };
    (!NOISE.is_match(&out)).then_some(out)
}
