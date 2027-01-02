//! Bot oyuncular (core/bots.py, core/botwatch.py): AFK çiftliklerde duran, istenirse vuran ya da sağ tıklayan sahte
//! oyuncular. Botu Spypaper değil sunucudaki bir motor oluşturur: Paper/Purpur'da SpypaperMessages eklentisi,
//! Fabric/Quilt'te Carpet modu. Botlar panelin başka yerlerinde gerçek oyuncu sayılmaz.
use crate::attach::{connect_rcon, rcon_settings};
use crate::error::{Error, Result};
use crate::net::Net;
use crate::players::offline_uuid;
use crate::rcon::Rcon;
use crate::util::read_text;
use crate::{detect, playermsg, ServerProcess, ServerProfile, State};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex};
use std::thread;
use std::time::Duration;

pub const ACTIONS: [&str; 4] = ["none", "attack", "use", "sneak"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Engine {
    Spypaper,
    Carpet,
}

impl Engine {
    /// Folia'nın bölgesel zamanlayıcısı farklı olduğu için orada çalışmaz.
    pub fn of(software: &str) -> Option<Self> {
        match software {
            "Paper" | "Purpur" | "Pufferfish" => Some(Engine::Spypaper),
            "Fabric" | "Quilt" => Some(Engine::Carpet),
            _ => None,
        }
    }

    pub fn installed(self, server: &Path) -> bool {
        match self {
            Engine::Spypaper => playermsg::plugin_installed(server),
            Engine::Carpet => std::fs::read_dir(server.join("mods")).into_iter().flatten().flatten().any(|e| {
                let n = e.file_name().to_string_lossy().to_lowercase();
                n.ends_with(".jar") && (n.starts_with("fabric-carpet") || n.starts_with("carpet"))
            }),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bot {
    pub name: String,
    pub dim: String,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub yaw: f64,
    pub pitch: f64,
    pub action: String,
    /// İki vuruş arası (tick); 0: sürekli.
    pub interval: u32,
    /// Sunucu açılınca kendiliğinden gelsin.
    pub auto: bool,
}

impl Default for Bot {
    fn default() -> Self {
        Self {
            name: String::new(),
            dim: "minecraft:overworld".into(),
            x: 0.0,
            y: 64.0,
            z: 0.0,
            yaw: 0.0,
            pitch: 0.0,
            action: "none".into(),
            interval: 0,
            auto: false,
        }
    }
}

pub fn valid_name(name: &str) -> bool {
    (3..=16).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Ad bu sunucuda gerçek bir oyuncunun mu? Öyleyse bulunduğu dosya.
pub fn known_player(server: &Path, name: &str) -> Option<&'static str> {
    let has = |file: &str, other_id: bool| {
        let all: Value =
            read_text(&server.join(file)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        all.as_array().is_some_and(|a| {
            a.iter().any(|e| {
                let n = e["name"].as_str().unwrap_or("");
                // botun kendisi de usercache'e çevrimdışı kimliğiyle yazılır; Carpet adı küçük harfe çevirir
                let bot = || [n, &n.to_lowercase()].iter().any(|n| e["uuid"] == offline_uuid(n));
                n.eq_ignore_ascii_case(name) && !(other_id && bot())
            })
        })
    };
    ["whitelist.json", "ops.json", "banned-players.json"]
        .into_iter()
        .find(|f| has(f, false))
        .or_else(|| has("usercache.json", true).then_some("usercache.json"))
}

/// Bu adla bir Minecraft hesabı var mı? Öğrenilemezse `None`.
pub fn mojang_account(net: &Net, name: &str) -> Option<bool> {
    let url = format!("https://api.mojang.com/users/profiles/minecraft/{name}");
    match net.get_with(&url, ("Accept", "application/json")).ok()?.0 {
        200 => Some(true),
        204 | 404 => Some(false),
        _ => None,
    }
}

// ------------------------------------------------------------------ komutlar
fn round(n: f64, digits: i32) -> f64 {
    let k = 10f64.powi(digits);
    (n * k).round() / k
}

fn spawn_commands(engine: Engine, b: &Bot, level: &str) -> Vec<String> {
    let (n, x, y, z) = (&b.name, round(b.x, 2), round(b.y, 2), round(b.z, 2));
    let (yaw, pitch) = (round(b.yaw, 1), round(b.pitch, 1));
    match engine {
        Engine::Carpet => {
            vec![format!("player {n} spawn at {x:?} {y:?} {z:?} facing {yaw:?} {pitch:?} in {} in survival", b.dim)]
        }
        Engine::Spypaper => {
            // Bukkit'te dünya klasör adıyla bilinir
            let world = match b.dim.as_str() {
                "minecraft:the_nether" => format!("{level}_nether"),
                "minecraft:the_end" => format!("{level}_the_end"),
                _ => level.to_owned(),
            };
            vec![format!("spypaper-bot spawn {n} {world} {x:?} {y:?} {z:?} {yaw:?} {pitch:?}")]
        }
    }
}

fn action_commands(engine: Engine, b: &Bot) -> Vec<String> {
    let (n, every) = (&b.name, b.interval);
    if engine == Engine::Spypaper {
        return vec![format!("spypaper-bot action {n} {} {every}", b.action)];
    }
    let mut out = vec![format!("player {n} stop")];
    let how = if every > 0 { format!("interval {every}") } else { "continuous".into() };
    match b.action.as_str() {
        a @ ("attack" | "use") => out.push(format!("player {n} {a} {how}")),
        "sneak" => out.push(format!("player {n} sneak")),
        _ => {}
    }
    out
}

fn remove_command(engine: Engine, name: &str) -> String {
    match engine {
        Engine::Carpet => format!("player {name} kill"),
        Engine::Spypaper => format!("spypaper-bot remove {name}"),
    }
}

// ------------------------------------------------------------------ yönetici
#[derive(Clone)]
pub struct Bots(Arc<Inner>);

struct Inner {
    profile: ServerProfile,
    /// Bu çalıştırmada sunucunun içinden ("local") bağlanan oyuncular, küçük harfle.
    local: Mutex<HashSet<String>>,
    /// Carpet botu birkaç saniye sonra girer; işi girince verilir (önce gönderilen komut boşa gider).
    waiting: Mutex<HashSet<String>>,
    rcon: Mutex<Option<((u16, String), Rcon)>>,
}

impl Bots {
    pub(crate) fn new(server: &ServerProcess) -> Self {
        static LOCAL: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"(\w{1,16})\[/?(?:local|null|127\.0\.0\.1:0)\] logged in").unwrap());
        let me = Self(Arc::new(Inner {
            profile: server.profile().clone(),
            local: Mutex::default(),
            waiting: Mutex::default(),
            rcon: Mutex::default(),
        }));
        let (m, weak) = (me.clone(), server.downgrade());
        server.on_line(move |line| {
            // sohbete yazılan aynı metin bot saydırmasın
            let body = line.split_once("]: ").map_or(line, |(_, b)| b);
            if let Some(c) = LOCAL.captures(body).filter(|c| c.get(0).is_some_and(|m| m.start() == 0)) {
                let name = c[1].to_lowercase();
                let wait = m.0.waiting.lock().unwrap().remove(&name);
                m.0.local.lock().unwrap().insert(name);
                if let Some(b) = m.get(&c[1]).filter(|_| wait) {
                    let weak = weak.clone();
                    thread::spawn(move || {
                        thread::sleep(Duration::from_secs(1));
                        for c in action_commands(Engine::Carpet, &b) {
                            let _ = weak.upgrade().map(|s| s.send(&c));
                        }
                    });
                }
            }
        });
        let (m, weak) = (me.clone(), server.downgrade());
        server.on_state(move |s| match s {
            State::Running if m.list().iter().any(|b| b.auto) => {
                let (m, weak) = (m.clone(), weak.clone());
                thread::spawn(move || {
                    thread::sleep(Duration::from_secs(5)); // eklentiler tamamen hazır olsun
                    let Some(server) = weak.upgrade().filter(|s| s.state() == State::Running) else { return };
                    for b in m.list().into_iter().filter(|b| b.auto) {
                        for c in m.spawn(&b).unwrap_or_default() {
                            let _ = server.send(&c);
                        }
                    }
                });
            }
            State::Stopped => {
                m.0.local.lock().unwrap().clear();
                m.0.waiting.lock().unwrap().clear();
            }
            _ => {}
        });
        me
    }

    pub fn list(&self) -> Vec<Bot> {
        let all = self.0.profile.get("bots");
        all.as_array().into_iter().flatten().filter_map(|b| serde_json::from_value(b.clone()).ok()).collect()
    }

    pub fn get(&self, name: &str) -> Option<Bot> {
        self.list().into_iter().find(|b| b.name.eq_ignore_ascii_case(name))
    }

    /// Ekler ya da aynı adlısının yerine koyar.
    pub fn put(&self, b: Bot) -> Result<()> {
        if !valid_name(&b.name) {
            return Err(Error::new("Bot adı 3-16 karakter olmalı; yalnızca harf, rakam ve _ kullanılabilir."));
        }
        let dim = b.dim.split_once(':').is_some_and(|(a, d)| {
            let ok = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_alphanumeric() || b"_-./".contains(&c));
            ok(a) && ok(d)
        });
        let numbers = [b.x, b.y, b.z, b.yaw, b.pitch].iter().all(|n| n.is_finite() && n.abs() <= 30_000_000.0);
        if !dim || !numbers || !ACTIONS.contains(&b.action.as_str()) {
            return Err(Error::new("Geçersiz değer."));
        }
        let mut all = self.list();
        match all.iter_mut().find(|x| x.name.eq_ignore_ascii_case(&b.name)) {
            Some(old) => *old = b,
            None => all.push(b),
        }
        self.0.profile.set("bots", json!(all))
    }

    pub fn delete(&self, name: &str) -> Result<()> {
        let mut all = self.list();
        all.retain(|b| !b.name.eq_ignore_ascii_case(name));
        self.0.profile.set("bots", json!(all))
    }

    pub fn is_bot(&self, name: &str) -> bool {
        self.0.local.lock().unwrap().contains(&name.to_lowercase()) || self.get(name).is_some()
    }

    pub fn engine(&self) -> Option<Engine> {
        Engine::of(&detect::software(&self.0.profile.path()).name)
    }

    fn ready(&self) -> Result<Engine> {
        let none = || Error::new("Bu sunucu türünde bot desteklenmiyor (Paper, Purpur ya da Fabric gerekir).");
        let engine = self.engine().ok_or_else(none)?;
        if !engine.installed(&self.0.profile.path()) {
            let name = if engine == Engine::Carpet { "Carpet" } else { "Spypaper" };
            return Err(
                Error::new("{name} kurulu değil; önce Kur'a bas ve sunucuyu yeniden başlat.").with("name", name)
            );
        }
        Ok(engine)
    }

    /// Botu getirip işine başlatan komutlar.
    pub fn spawn(&self, b: &Bot) -> Result<Vec<String>> {
        let engine = self.ready()?;
        let level = crate::properties::Properties::new(&self.0.profile.path()).level_name()?;
        let mut out = spawn_commands(engine, b, &level);
        if engine == Engine::Carpet {
            self.0.waiting.lock().unwrap().insert(b.name.to_lowercase());
        } else {
            out.extend(action_commands(engine, b));
        }
        Ok(out)
    }

    pub fn act(&self, b: &Bot) -> Result<Vec<String>> {
        Ok(action_commands(self.ready()?, b))
    }

    /// Sohbetten verilen iş (oyun içi yapay zeka): sabit komutlar; `what` come, stop, attack, use ya da sneak.
    pub(crate) fn obey(&self, b: &Bot, what: &str, player: &str) -> Result<Vec<String>> {
        let engine = self.ready()?;
        if !valid_name(player) {
            return Ok(Vec::new());
        }
        if what == "come" {
            return Ok(vec![match engine {
                Engine::Carpet => format!("tp {} {player}", b.name),
                Engine::Spypaper => format!("spypaper-bot come {} {player}", b.name),
            }]);
        }
        let action = if what == "stop" { "none" } else { what }.to_owned();
        Ok(action_commands(engine, &Bot { action, ..b.clone() }))
    }

    pub fn remove(&self, name: &str) -> Result<String> {
        Ok(remove_command(self.ready()?, name))
    }

    /// Yerine ışınlar.
    pub fn home(&self, b: &Bot) -> String {
        format!("execute in {} run tp {} {:.2} {:.2} {:.2} {:.1} {:.1}", b.dim, b.name, b.x, b.y, b.z, b.yaw, b.pitch)
    }

    // ---- izleme
    /// Çalışan sunucudaki botun durumu; sunucuda değilse `None`. RCON yanıtları konsola ve günlüğe yazılmaz.
    pub fn watch(&self, name: &str) -> Result<Option<Status>> {
        let none = || Error::new("RCON kapalı.");
        let path = self.0.profile.path();
        let now = rcon_settings(&path).ok_or_else(none)?;
        let mut conn = self.0.rcon.lock().unwrap();
        if conn.as_ref().is_none_or(|(old, _)| *old != now) {
            *conn = connect_rcon(&path).map(|r| (now, r));
        }
        let Some((_, r)) = conn.as_ref() else { return Err(none()) };
        let done = read_status(&|what: &str| r.command(&format!("data get entity {name} {what}")));
        if done.is_err() {
            *conn = None;
        }
        done.map_err(|e| Error::new("İşlem başarısız: {e}").with("e", e))
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct Status {
    pub pos: Option<[f64; 3]>,
    pub dim: String,
    pub health: f64,
    pub food: f64,
    pub xp: f64,
    /// (kimlik, adet)
    pub hand: Option<(String, i64)>,
    /// Aynı eşyalar toplanmış, çoktan aza.
    pub items: Vec<(String, i64)>,
}

fn read_status(ask: &dyn Fn(&str) -> std::io::Result<String>) -> std::io::Result<Option<Status>> {
    let get = |what: &str| -> std::io::Result<Option<String>> {
        let r = ask(what)?;
        Ok(r.split_once("has the following entity data: ").map(|(_, v)| v.trim().to_owned()))
    };
    let Some(pos) = get("Pos")? else { return Ok(None) };
    let number = |what: &str| -> std::io::Result<f64> {
        Ok(numbers(&get(what)?.unwrap_or_default()).first().copied().unwrap_or(0.0))
    };
    let inventory = stacks(&get("Inventory")?.unwrap_or_default());
    let slot = number("SelectedItemSlot")? as i64;
    let mut hand = inventory.iter().find(|s| s.slot == Some(slot)).cloned();
    if hand.is_none() {
        hand = stacks(&get("equipment.mainhand")?.unwrap_or_default()).into_iter().next();
    }
    let mut items: Vec<(String, i64)> = Vec::new();
    for s in inventory {
        match items.iter_mut().find(|(id, _)| *id == s.id) {
            Some(i) => i.1 += s.count,
            None => items.push((s.id, s.count)),
        }
    }
    items.sort_by_key(|(_, n)| -n);
    Ok(Some(Status {
        pos: <[f64; 3]>::try_from(numbers(&pos)).ok(),
        dim: get("Dimension")?.unwrap_or_default().trim_matches('"').to_owned(),
        health: number("Health")?,
        food: number("foodLevel")?,
        xp: number("XpLevel")?,
        hand: hand.map(|s| (s.id, s.count)),
        items,
    }))
}

fn numbers(snbt: &str) -> Vec<f64> {
    let part = |c: char| !(c.is_ascii_digit() || "+-.eE".contains(c));
    snbt.split(part).filter_map(|s| s.trim_end_matches(['e', 'E']).parse().ok()).collect()
}

#[derive(Debug, Clone, PartialEq)]
struct Stack {
    slot: Option<i64>,
    id: String,
    count: i64,
}

/// SNBT'deki eşyalar: `[{count: 64, Slot: 0b, id: "minecraft:bread"}, …]` ya da tek eşya. İç içe veriler atlanır.
fn stacks(snbt: &str) -> Vec<Stack> {
    let (mut out, mut depth, mut quote) = (Vec::new(), 0i32, None::<char>);
    let base = i32::from(snbt.trim_start().starts_with('['));
    let (mut word, mut key, mut escaped) = (String::new(), String::new(), false);
    let mut now = (None, String::new(), 1);
    for c in snbt.chars() {
        if let Some(q) = quote {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                _ if c == q => quote = None,
                _ => word.push(c),
            }
            continue;
        }
        let own = depth == base + 1;
        match c {
            '"' | '\'' => quote = Some(c),
            '{' | '[' => {
                depth += 1;
                word.clear();
            }
            ':' if own => key = std::mem::take(&mut word).trim().to_owned(),
            ',' | '}' | ']' => {
                if own {
                    let v = std::mem::take(&mut word);
                    let n = || v.trim().trim_end_matches(['b', 's', 'L']).parse::<i64>().ok();
                    match std::mem::take(&mut key).as_str() {
                        "Slot" => now.0 = n(),
                        "id" => now.1 = v.trim().trim_start_matches("minecraft:").to_owned(),
                        "count" | "Count" => now.2 = n().unwrap_or(1),
                        _ => {}
                    }
                }
                if c != ',' {
                    depth -= 1;
                    if depth == base {
                        let (slot, id, count) = std::mem::replace(&mut now, (None, String::new(), 1));
                        if !id.is_empty() {
                            out.push(Stack { slot, id, count });
                        }
                    }
                }
                word.clear();
            }
            c if own => word.push(c),
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Settings;

    #[test]
    fn commands_match_the_engine() {
        let b = Bot {
            name: "Bot_1".into(),
            x: 1.0,
            y: 64.5,
            z: -3.256,
            yaw: 90.0,
            action: "attack".into(),
            interval: 20,
            ..Bot::default()
        };
        assert_eq!(
            spawn_commands(Engine::Carpet, &b, "world"),
            ["player Bot_1 spawn at 1.0 64.5 -3.26 facing 90.0 0.0 in minecraft:overworld in survival"]
        );
        let n = Bot { dim: "minecraft:the_nether".into(), ..b.clone() };
        assert_eq!(
            spawn_commands(Engine::Spypaper, &n, "w"),
            ["spypaper-bot spawn Bot_1 w_nether 1.0 64.5 -3.26 90.0 0.0"]
        );
        assert_eq!(action_commands(Engine::Carpet, &b), ["player Bot_1 stop", "player Bot_1 attack interval 20"]);
        assert_eq!(action_commands(Engine::Spypaper, &b), ["spypaper-bot action Bot_1 attack 20"]);
        let c = Bot { action: "use".into(), interval: 0, ..b };
        assert_eq!(action_commands(Engine::Carpet, &c)[1], "player Bot_1 use continuous");
    }

    #[test]
    fn bots_are_saved_and_recognised() {
        let d = tempfile::tempdir().unwrap();
        let p = Settings::open(d.path().join("c.json")).unwrap().add_server(d.path().to_str().unwrap(), "A").unwrap();
        let server = ServerProcess::new(p.clone());
        let bots = Bots::new(&server);
        let b = Bot { name: "Bot_1".into(), ..Bot::default() };
        bots.put(b.clone()).unwrap();
        bots.put(Bot { name: "bot_1".into(), auto: true, ..b.clone() }).unwrap();
        assert!(bots.list().len() == 1 && bots.get("BOT_1").unwrap().auto && bots.is_bot("bot_1"));
        for bad in [
            Bot { name: "a b".into(), ..b.clone() },
            Bot { dim: "x run stop".into(), ..b.clone() },
            Bot { x: f64::NAN, ..b.clone() },
            Bot { action: "x".into(), ..b },
        ] {
            assert!(bots.put(bad).is_err());
        }
        std::fs::write(
            d.path().join("usercache.json"),
            format!(r#"[{{"name": "Ali", "uuid": "x"}}, {{"name": "Bot_1", "uuid": "{}"}}]"#, offline_uuid("Bot_1")),
        )
        .unwrap();
        assert_eq!((known_player(d.path(), "ali"), known_player(d.path(), "Bot_1")), (Some("usercache.json"), None));
        bots.delete("BOT_1").unwrap();
        assert!(bots.list().is_empty() && bots.spawn(&Bot::default()).is_err());
    }

    #[test]
    fn status_is_read_from_data_commands() {
        let inv = r#"[{count: 3, Slot: 1b, id: "minecraft:bread", components: {"minecraft:lore": ['{"id":"x"}'], x: {id: "minecraft:no", count: 9}}}, {Slot: 0b, id: "minecraft:stone", Count: 64b}, {count: 2, Slot: 9b, id: "minecraft:bread"}]"#;
        let ask = |what: &str| {
            let v = match what {
                "Pos" => "[1.5d, 64.0d, -2.25d]",
                "Dimension" => "\"minecraft:overworld\"",
                "Health" => "20.0f",
                "SelectedItemSlot" => "1",
                "Inventory" => inv,
                _ => "7",
            };
            Ok(format!("Bot_1 has the following entity data: {v}"))
        };
        let s = read_status(&ask).unwrap().unwrap();
        assert_eq!((s.pos, s.health, s.food, s.hand), (Some([1.5, 64.0, -2.25]), 20.0, 7.0, Some(("bread".into(), 3))));
        assert_eq!(s.items, [("stone".to_owned(), 64), ("bread".to_owned(), 5)]);
        assert_eq!(stacks(r#"{count: 1, id: "minecraft:diamond_sword"}"#)[0].id, "diamond_sword");
        assert!(read_status(&|_| Ok("No entity was found".into())).unwrap().is_none());
    }
}
