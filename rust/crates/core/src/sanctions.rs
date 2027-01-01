//! Sicil: uyarı, atma, ban, süreli ban ve ban kaldırma kayıtları (core/sanctions.py). Süresi dolan ban, sunucu açıkken
//! kendiliğinden kaldırılır.
use crate::players::quote;
use crate::{Error, Lang, Result, ServerProcess, ServerProfile};
use chrono::{Duration, NaiveDateTime};
use serde_json::{json, Value};

const MAX: usize = 2000;
const TIME: &str = "%Y-%m-%dT%H:%M:%S";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Warn,
    Kick,
    Ban,
    TempBan,
    Pardon,
}

impl Kind {
    pub fn from_key(k: &str) -> Option<Self> {
        Some(match k {
            "warn" => Kind::Warn,
            "kick" => Kind::Kick,
            "ban" => Kind::Ban,
            "tempban" => Kind::TempBan,
            "pardon" => Kind::Pardon,
            _ => return None,
        })
    }

    fn key(self) -> &'static str {
        match self {
            Kind::Warn => "warn",
            Kind::Kick => "kick",
            Kind::Ban => "ban",
            Kind::TempBan => "tempban",
            Kind::Pardon => "pardon",
        }
    }
}

fn clean(reason: &str) -> String {
    reason.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(200).collect()
}

/// Komuta yazılacak oyuncu adı. Seçiciler (`@a`) ve boşluk kabul edilmez: tek oyuncu yerine herkese uygulanmasın.
pub fn player_name(name: &str) -> Result<&str> {
    let name = name.trim();
    let ok = (1..=40).contains(&name.len()) && name.chars().all(|c| c.is_ascii_alphanumeric() || "_.*~-".contains(c));
    ok.then_some(name).ok_or_else(|| Error::new("Geçersiz oyuncu adı: {name}").with("name", name))
}

/// Sunucuya gönderilecek komut.
pub fn command(kind: Kind, player: &str, reason: &str, lang: &Lang) -> Result<String> {
    let (p, r) = (player_name(player)?, clean(reason));
    let cmd = match kind {
        Kind::Warn => {
            let text = if r.is_empty() { lang.get().t("Uyarı").to_owned() } else { r };
            format!(
                "tellraw {} {}",
                quote(p),
                json!([{"text": "⚠ ", "color": "gold"}, {"text": text, "color": "yellow"}])
            )
        }
        Kind::Kick => format!("kick {} {r}", quote(p)),
        Kind::Ban | Kind::TempBan => format!("ban {p} {r}"),
        Kind::Pardon => format!("pardon {p}"),
    };
    Ok(cmd.trim_end().to_owned())
}

pub struct Sanctions {
    profile: ServerProfile,
}

fn same(e: &Value, player: &str) -> bool {
    e["player"].as_str().is_some_and(|p| p.eq_ignore_ascii_case(player))
}

impl Sanctions {
    pub fn new(profile: ServerProfile) -> Self {
        Self { profile }
    }

    /// Eskiden yeniye.
    pub fn entries(&self) -> Vec<Value> {
        self.profile.get("sanctions").as_array().cloned().unwrap_or_default()
    }

    fn save(&self, mut all: Vec<Value>) -> Result<()> {
        let extra = all.len().saturating_sub(MAX);
        all.drain(..extra);
        self.profile.set("sanctions", all)
    }

    pub fn record(&self, kind: Kind, player: &str, reason: &str, seconds: i64, now: NaiveDateTime) -> Result<()> {
        let mut all = self.entries();
        // yeni ban öncekinin süresini geçersiz kılar, elle kaldırma da bekleyen süreyi bitirir
        if matches!(kind, Kind::Pardon | Kind::Ban | Kind::TempBan) {
            for e in all.iter_mut().filter(|e| e["active"] == true && same(e, player)) {
                e["active"] = false.into();
            }
        }
        let at = now.format(TIME).to_string();
        let mut e = json!({"kind": kind.key(), "player": player, "reason": clean(reason), "at": at});
        if kind == Kind::TempBan {
            e["until"] = (now + Duration::seconds(seconds)).format(TIME).to_string().into();
            e["active"] = true.into();
        }
        all.push(e);
        self.save(all)
    }

    pub fn warnings(&self, player: &str) -> usize {
        self.entries().iter().filter(|e| e["kind"] == "warn" && same(e, player)).count()
    }

    /// Süresi dolan banları kaldırır (sunucu açıksa).
    pub fn tick(&self, server: &ServerProcess, now: NaiveDateTime) {
        let due = |e: &Value| {
            let until = e["until"].as_str().and_then(|u| NaiveDateTime::parse_from_str(u, TIME).ok());
            e["kind"] == "tempban" && e["active"] == true && until.is_some_and(|u| u <= now)
        };
        if !server.is_running() || !self.entries().iter().any(due) {
            return;
        }
        let mut all = self.entries();
        let mut done = Vec::new();
        for e in all.iter_mut().filter(|e| due(e)) {
            let name = e["player"].as_str().unwrap_or("").to_owned();
            let sent = player_name(&name).and_then(|n| server.send(&format!("pardon {n}")));
            if sent.is_err() {
                continue; // sunucu henüz komut almıyor olabilir: sonra yeniden denenir
            }
            e["active"] = false.into();
            e["expired"] = true.into();
            done.push(json!({"kind": "pardon", "player": name, "reason": "auto", "at": now.format(TIME).to_string()}));
        }
        if !done.is_empty() {
            all.extend(done);
            if let Err(e) = self.save(all) {
                eprintln!("[sicil] {e}");
            }
        }
    }
}
