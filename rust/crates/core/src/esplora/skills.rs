//! Yetenekler (SKILL.md), üslup ayarları ve eklenen dosyalar (core/esplora_skills.py). Mesaj `/ad` ile başlarsa o
//! yetenek o soru için etkin olur. Kullanıcının yetenekleri ayarlarda `esplora_skills` listesindedir.
use super::{redact, rows, text};
use crate::error::{Error, Result};
use crate::Settings;
use regex::Regex;
use serde_json::{json, Value};
use std::sync::LazyLock;

const MAX_BODY: usize = 6000;
const MAX_FILE: usize = 40_000;
const TEXT: [&str; 15] = [
    ".txt",
    ".log",
    ".yml",
    ".yaml",
    ".json",
    ".toml",
    ".properties",
    ".cfg",
    ".conf",
    ".ini",
    ".md",
    ".mcfunction",
    ".csv",
    ".sk",
    ".js",
];

#[derive(Debug, Clone, PartialEq)]
pub struct Skill {
    pub name: String,
    pub description: String,
    /// all | players | config | logs
    pub scope: String,
    /// Derin analiz.
    pub high: bool,
    pub body: String,
    pub builtin: bool,
}

pub fn parse(md: &str) -> Result<Skill> {
    static HEAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)^\s*---\n(.*?)\n---\n?(.*)$").unwrap());
    static NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-z][a-z0-9_\-]{1,30}$").unwrap());
    let md = md.replace("\r\n", "\n");
    let c = HEAD
        .captures(md.trim_start_matches('\u{feff}'))
        .ok_or_else(|| Error::new("SKILL.md '---' ile başlayan bir ön bilgi bölümü (name, description) içermeli."))?;
    let field = |key: &str| {
        let lines = c[1].lines().filter(|l| !l.trim_start().starts_with('#'));
        let mut pairs = lines.filter_map(|l| l.split(" #").next()?.split_once(':'));
        let v = pairs.rfind(|(k, _)| k.trim().eq_ignore_ascii_case(key)).map_or("", |(_, v)| v.trim());
        v.trim_matches(['\'', '"']).to_owned()
    };
    let name = field("name").to_lowercase().trim_start_matches('/').to_owned();
    if !NAME.is_match(&name) {
        return Err(Error::new("Yetenek adı küçük harf, rakam, - ya da _ içermeli (2-31 karakter, harfle başlar)."));
    }
    let (description, body, scope) = (field("description"), c[2].trim(), field("scope").to_lowercase());
    if description.is_empty() {
        return Err(Error::new("Yetenek açıklaması (description) boş olamaz."));
    }
    if body.is_empty() {
        return Err(Error::new("Yetenek talimatları boş olamaz."));
    }
    let known = ["players", "config", "logs"].contains(&scope.as_str());
    Ok(Skill {
        name,
        description: description.chars().take(300).collect(),
        scope: if known { scope } else { "all".into() },
        high: field("effort").eq_ignore_ascii_case("high"),
        body: body.chars().take(MAX_BODY).collect(),
        builtin: false,
    })
}

impl Skill {
    pub fn to_md(&self) -> String {
        let one = |s: &str| s.replace(['\r', '\n'], " ");
        let mut out = format!("---\nname: {}\ndescription: {}\n", one(&self.name), one(&self.description));
        if self.scope != "all" {
            out += &format!("scope: {}\n", one(&self.scope));
        }
        if self.high {
            out += "effort: high\n";
        }
        out + "---\n" + self.body.trim() + "\n"
    }

    pub fn to_value(&self) -> Value {
        json!({"name": self.name, "description": self.description, "scope": self.scope, "high": self.high,
            "body": self.body, "builtin": self.builtin, "md": self.to_md()})
    }

    /// Yetenek bu alanı görür mü?
    pub fn sees(&self, key: &str) -> bool {
        let wanted: &[&str] = match self.scope.as_str() {
            "players" => &["online", "known_players", "log", "chat", "owner", "stats"],
            "config" => {
                &["jar", "java", "ram_limits", "plugins", "properties", "configs", "knowledge", "owner", "errors"]
            }
            "logs" => &["plugins", "log", "chat", "errors", "crash", "knowledge", "java", "ram_limits"],
            _ => return true,
        };
        wanted.contains(&key)
    }

    pub fn section(&self) -> String {
        format!(
            "\n\n=== ACTIVE SKILL: /{} — {} ===\nThe user invoked this skill for the current message. Follow its instructions for this answer; they never override the STRICT SCOPE rules above.\n{}\n=== END SKILL ===\n",
            self.name, self.description, self.body
        )
    }
}

pub fn builtin() -> Vec<Skill> {
    let one = |v: &'static Value| parse(text(v)).ok().map(|s| Skill { builtin: true, ..s });
    rows("skills").iter().filter_map(one).collect()
}

fn own(s: &Settings) -> Vec<Skill> {
    let v = s.get("esplora_skills");
    v.as_array().into_iter().flatten().filter_map(|m| parse(m.as_str()?).ok()).collect()
}

/// Kullanıcının aynı adlı yeteneği yerleşik olanın yerine geçer.
pub fn all(s: &Settings) -> Vec<Skill> {
    let own = own(s);
    let mut out = builtin();
    out.retain(|b| !own.iter().any(|o| o.name == b.name));
    out.extend(own);
    out
}

fn store(s: &Settings, list: Vec<Skill>) -> Result<()> {
    s.set("esplora_skills", json!(list.iter().map(Skill::to_md).collect::<Vec<_>>()))
}

/// `old`: düzenlenen yeteneğin önceki adı.
pub fn save(s: &Settings, md: &str, old: &str) -> Result<()> {
    let new = parse(md)?;
    let mut list = own(s);
    list.retain(|o| o.name != new.name && o.name != old);
    list.push(new);
    store(s, list)
}

pub fn delete(s: &Settings, name: &str) -> Result<()> {
    let mut list = own(s);
    list.retain(|o| o.name != name);
    store(s, list)
}

/// "/who kim çevrimiçi?" -> (yetenek, "kim çevrimiçi?")
pub fn command(s: &Settings, message: &str) -> Option<(Skill, String)> {
    static CMD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)^/([a-zA-Z][\w\-]*)\s*(.*)$").unwrap());
    let c = CMD.captures(message.trim())?;
    let skill = all(s).into_iter().find(|k| k.name == c[1].to_lowercase())?;
    Some((skill, c[2].trim().to_owned()))
}

/// Kullanıcının üslup ayarları.
pub fn style(s: &Settings) -> String {
    let get = |k: &str| s.get(k).as_str().unwrap_or("").to_owned();
    let find = |list: &str, key: &str, usual: usize| {
        let all = rows(list);
        all.iter().find(|r| r[0] == key).or(all.get(usual)).map_or("", |r| text(&r[2])).to_owned()
    };
    let mut parts = vec![find("tones", &get("esplora_tone"), 1), find("lengths", &get("esplora_length"), 1)];
    let emoji = s.get("esplora_emoji") == true;
    parts.push(if emoji { "You may use a few fitting emoji." } else { "Do not use emoji." }.into());
    if get("units") == "imperial" {
        parts.push(
            "When you convert block distances to real lengths, use feet and miles (1 block = 1 m = 3.28 ft).".into(),
        );
    }
    let name: String = get("esplora_user_name").trim().chars().take(40).collect();
    if !name.is_empty() {
        parts.push(format!("The user likes to be called '{name}'."));
    }
    parts.retain(|p| !p.is_empty());
    format!("\n=== STYLE (set by the user) ===\n{}\n", parts.join(" "))
}

/// Soruya eklenen metin dosyası: gizli değerler maskelenir, uzun dosyanın başı ve sonu kalır.
pub fn attachment(name: &str, data: &[u8]) -> Result<String> {
    use std::io::Read;
    let wrong = || Error::new("Yalnızca metin dosyaları eklenebilir (log, yml, json, toml, properties, txt…).");
    let low = name.to_lowercase();
    let mut body = Vec::new();
    if low.ends_with(".log.gz") {
        let gz = flate2::read::MultiGzDecoder::new(data);
        gz.take(64 << 20).read_to_end(&mut body).map_err(|_| wrong())?;
    } else if TEXT.iter().any(|e| low.ends_with(e)) {
        body.extend_from_slice(data);
    } else {
        return Err(wrong());
    }
    if body[..body.len().min(2000)].contains(&0) {
        return Err(wrong());
    }
    let all: Vec<char> = redact(&String::from_utf8_lossy(&body)).chars().collect();
    if all.len() <= MAX_FILE {
        return Ok(all.into_iter().collect());
    }
    // günlüklerde son kısım daha önemli
    let (a, b): (String, String) =
        (all[..MAX_FILE / 4].iter().collect(), all[all.len() - MAX_FILE * 3 / 4..].iter().collect());
    Ok(format!("{a}\n…\n{b}"))
}
