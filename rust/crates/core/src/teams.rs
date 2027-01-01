//! Takımlar (core/teams.py): dünyanın scoreboard.dat'ından okunur, komutla değiştirilir. Minecraft dosyayı dünya
//! kaydedilince yazar; her değişiklikten sonra `save-all` gerekir.
use crate::nbt::{self, Tag};
use crate::properties::Properties;
use crate::{Error, Result};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use walkdir::WalkDir;

/// (komuttaki ad, görünen ad, renk)
pub const COLORS: [(&str, &str, &str); 17] = [
    ("white", "Beyaz", "#FFFFFF"),
    ("gray", "Gri", "#AAAAAA"),
    ("dark_gray", "Koyu gri", "#555555"),
    ("black", "Siyah", "#000000"),
    ("red", "Kırmızı", "#FF5555"),
    ("dark_red", "Koyu kırmızı", "#AA0000"),
    ("gold", "Altın", "#FFAA00"),
    ("yellow", "Sarı", "#FFFF55"),
    ("green", "Yeşil", "#55FF55"),
    ("dark_green", "Koyu yeşil", "#00AA00"),
    ("aqua", "Turkuaz", "#55FFFF"),
    ("dark_aqua", "Koyu turkuaz", "#00AAAA"),
    ("blue", "Mavi", "#5555FF"),
    ("dark_blue", "Koyu mavi", "#0000AA"),
    ("light_purple", "Pembe", "#FF55FF"),
    ("dark_purple", "Mor", "#AA00AA"),
    ("reset", "Renksiz", ""),
];
pub const VISIBILITY: [(&str, &str); 4] = [
    ("always", "Herkese"),
    ("never", "Hiç kimseye"),
    ("hideForOtherTeams", "Yalnızca takım arkadaşlarına"),
    ("hideForOwnTeam", "Yalnızca diğer takımlara"),
];
pub const COLLISION: [(&str, &str); 4] = [
    ("always", "Herkesle"),
    ("never", "Hiç kimseyle"),
    ("pushOtherTeams", "Yalnızca diğer takımlarla"),
    ("pushOwnTeam", "Yalnızca kendi takımıyla"),
];

/// Takımın değiştirilebilen ayarları.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Options {
    pub display: String,
    pub color: String,
    pub prefix: String,
    pub suffix: String,
    pub friendly_fire: bool,
    pub see_invisible: bool,
    pub nametag: String,
    pub death: String,
    pub collision: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Team {
    pub name: String,
    #[serde(flatten)]
    pub options: Options,
    pub players: Vec<String>,
}

fn file(server: &Path) -> Option<PathBuf> {
    let level = Properties::new(server).level_name().unwrap_or_else(|_| "world".into());
    let data = server.join(level).join("data");
    let known = [data.join("scoreboard.dat"), data.join("minecraft").join("scoreboard.dat")];
    known.into_iter().find(|p| p.is_file()).or_else(|| {
        let all = WalkDir::new(data).sort_by_file_name().into_iter().flatten();
        all.map(walkdir::DirEntry::into_path).find(|p| p.ends_with("scoreboard.dat"))
    })
}

/// Metin bileşeni (düz metin, JSON metni ya da NBT) -> düz metin.
fn plain(t: &Tag) -> String {
    match t {
        Tag::Text(s) => serde_json::from_str(s).map_or_else(|_| s.clone(), |v| plain_json(&v)),
        Tag::List(l) => l.iter().map(plain).collect(),
        Tag::Compound(_) => {
            let own = |k: &str| t.get(k).and_then(Tag::text).filter(|s| !s.is_empty());
            let extra = t.get("extra").map_or(&[][..], Tag::list);
            own("text").or(own("translate")).unwrap_or("").to_owned() + &extra.iter().map(plain).collect::<String>()
        }
        _ => String::new(),
    }
}

fn plain_json(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(a) => a.iter().map(plain_json).collect(),
        Value::Object(o) => {
            let own = |k: &str| o.get(k).and_then(Value::as_str).filter(|s| !s.is_empty());
            let extra = o.get("extra").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
            own("text").or(own("translate")).unwrap_or("").to_owned()
                + &extra.iter().map(plain_json).collect::<String>()
        }
        Value::Null => String::new(),
        v => v.to_string(),
    }
}

/// Ada göre sıralı takımlar; dosya yoksa ya da okunamazsa boş.
pub fn read(server: &Path) -> Vec<Team> {
    let Some(root) = file(server).and_then(|p| nbt::read_file(&p).ok()) else { return Vec::new() };
    let data = root.get("data").unwrap_or(&root);
    // eski sürümler "TeamColor", yeniler "team_color" biçiminde yazar
    fn of<'a>(t: &'a Tag, old: &str, new: &str) -> Option<&'a Tag> {
        t.get(old).or_else(|| t.get(new))
    }
    let team = |t: &Tag| {
        let name = of(t, "Name", "name")?.text().filter(|n| !n.is_empty())?.to_owned();
        let flag = |old, new| of(t, old, new).and_then(Tag::int).is_none_or(|n| n != 0);
        let word = |old, new| of(t, old, new).and_then(Tag::text).unwrap_or("always").to_owned();
        let label = |old, new| of(t, old, new).map(plain).unwrap_or_default();
        let color = of(t, "TeamColor", "color").and_then(Tag::text).filter(|c| !c.is_empty()).unwrap_or("reset");
        let display = Some(label("DisplayName", "display_name")).filter(|d| !d.is_empty());
        let members = of(t, "Players", "players").map_or(&[][..], Tag::list);
        let mut players: Vec<String> = members.iter().filter_map(|p| p.text().map(str::to_owned)).collect();
        players.sort_by_key(|p| p.to_lowercase());
        let options = Options {
            display: display.unwrap_or_else(|| name.clone()),
            color: color.to_owned(),
            prefix: label("MemberNamePrefix", "member_name_prefix"),
            suffix: label("MemberNameSuffix", "member_name_suffix"),
            friendly_fire: flag("AllowFriendlyFire", "allow_friendly_fire"),
            see_invisible: flag("SeeFriendlyInvisibles", "see_friendly_invisibles"),
            nametag: word("NameTagVisibility", "name_tag_visibility"),
            death: word("DeathMessageVisibility", "death_message_visibility"),
            collision: word("CollisionRule", "collision_rule"),
        };
        Some(Team { name, options, players })
    };
    let mut out: Vec<Team> = of(data, "Teams", "teams").map_or(&[][..], Tag::list).iter().filter_map(team).collect();
    out.sort_by_key(|t| t.name.to_lowercase());
    out
}

// ------------------------------------------------------------------ komutlar
fn team_name(name: &str) -> Result<&str> {
    static NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_.+-]{1,32}$").unwrap());
    if !NAME.is_match(name) {
        return Err(Error::new("Takım adı yalnızca harf, rakam ve _ . + - içerebilir (en fazla 32 karakter)."));
    }
    Ok(name)
}

/// Floodgate oyuncularının adı noktayla başlar.
fn player_name(name: &str) -> Result<&str> {
    static NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[.*~+-]?[A-Za-z0-9_]{1,16}$").unwrap());
    if !NAME.is_match(name) {
        return Err(Error::new("Geçersiz oyuncu adı: {name}").with("name", name));
    }
    Ok(name)
}

/// Hem JSON'da hem SNBT'de geçerli tırnaklı metin.
fn quote(text: &str) -> String {
    Value::from(text).to_string()
}

pub fn add(name: &str) -> Result<String> {
    Ok(format!("team add {}", team_name(name)?))
}

pub fn remove(name: &str) -> Result<String> {
    Ok(format!("team remove {}", team_name(name)?))
}

pub fn empty(name: &str) -> Result<String> {
    Ok(format!("team empty {}", team_name(name)?))
}

pub fn join(team: &str, player: &str) -> Result<String> {
    Ok(format!("team join {} {}", team_name(team)?, player_name(player)?))
}

pub fn leave(player: &str) -> Result<String> {
    Ok(format!("team leave {}", player_name(player)?))
}

/// Eski ve yeni ayarların farkı.
pub fn modify(team: &str, old: &Options, new: &Options) -> Result<Vec<String>> {
    let (team, mut out) = (team_name(team)?, Vec::new());
    let mut set = |option: &str, value: &str| out.push(format!("team modify {team} {option} {value}"));
    let known = |list: &[&str], v: &str| {
        if list.contains(&v) {
            Ok(())
        } else {
            Err(Error::new("Geçersiz değer."))
        }
    };
    if new.display != old.display {
        set("displayName", &quote(if new.display.is_empty() { team } else { &new.display }));
    }
    if new.color != old.color {
        known(&COLORS.map(|c| c.0), &new.color)?;
        set("color", &new.color);
    }
    for (option, a, b) in [("prefix", &old.prefix, &new.prefix), ("suffix", &old.suffix, &new.suffix)] {
        if a != b {
            set(option, &quote(b));
        }
    }
    for (option, a, b) in [
        ("friendlyFire", old.friendly_fire, new.friendly_fire),
        ("seeFriendlyInvisibles", old.see_invisible, new.see_invisible),
    ] {
        if a != b {
            set(option, if b { "true" } else { "false" });
        }
    }
    for (option, a, b, list) in [
        ("nametagVisibility", &old.nametag, &new.nametag, VISIBILITY),
        ("deathMessageVisibility", &old.death, &new.death, VISIBILITY),
        ("collisionRule", &old.collision, &new.collision, COLLISION),
    ] {
        if a != b {
            known(&list.map(|x| x.0), b)?;
            set(option, b);
        }
    }
    Ok(out)
}
