//! Oyuncu verileri: adlar, UUID, envanter, istatistik (core/players.py). Dünya klasörü server.properties'teki
//! `level-name`dir.
use crate::error::{Error, Result};
use crate::gamelang::GameLang;
use crate::nbt::{self, Tag};
use crate::properties::Properties;
use crate::util::read_text;
use chrono::Local;
use md5::{Digest, Md5};
use regex::Regex;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::{Duration, SystemTime};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Player {
    pub name: String,
    pub uuid: String,
    pub file: PathBuf,
    pub online: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    /// 0-35 ana envanter, 0-26 ender sandığı.
    Number(i64),
    Helmet,
    Chestplate,
    Leggings,
    Boots,
    Offhand,
}

impl Slot {
    /// Zırh ve ikinci el için gösterilecek ad (çeviri anahtarı).
    pub fn label(self) -> &'static str {
        match self {
            Slot::Number(_) => "",
            Slot::Helmet => "Miğfer",
            Slot::Chestplate => "Göğüslük",
            Slot::Leggings => "Pantolon",
            Slot::Boots => "Bot",
            Slot::Offhand => "2. El",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Item {
    /// `minecraft:` öneki atılmış kimlik.
    pub id: String,
    pub name: String,
    pub count: i64,
    /// (kimlik, düzey)
    pub enchants: Vec<(String, i64)>,
    /// Büyülü kitabın taşıdıkları.
    pub stored: Vec<(String, i64)>,
    /// (desen, malzeme)
    pub trim: Option<(String, String)>,
    pub custom_name: String,
    pub damage: i64,
    pub color: Option<i64>,
    pub unbreakable: bool,
    /// Ayrıca gösterilmeyen veri bileşenlerinin adları.
    pub extra: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub dimension: String,
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Details {
    pub xp_level: i64,
    /// Sonraki düzeye ilerleme, 0-1.
    pub xp_progress: f64,
    pub health: f64,
    /// Altın kalpler.
    pub absorption: f64,
    pub food: i64,
    /// 0 hayatta kalma, 1 yaratıcı, 2 macera, 3 izleyici; bilinmiyorsa -1.
    pub gamemode: i64,
    pub armor_points: u32,
    pub inventory: Vec<(Slot, Item)>,
    /// Miğfer, göğüslük, pantolon, bot.
    pub armor: [Option<Item>; 4],
    pub offhand: Option<Item>,
    pub ender: Vec<(Slot, Item)>,
    pub last_death: Option<Place>,
    pub pos: Option<Place>,
    /// (sağ-sol, yukarı-aşağı)
    pub rot: (f64, f64),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Stats {
    pub play_time_sec: i64,
    pub deaths: i64,
    pub jumps: i64,
    pub mob_kills: i64,
    pub player_kills: i64,
    pub walk_cm: i64,
    /// Sunucu oyuncu dosyalarını çıkışta yazar.
    pub last_seen: Option<SystemTime>,
}

// ------------------------------------------------------------------ UUID
/// 32 haneli UUID'yi tireli ve küçük harfli yazar; 32 hane değilse tiresiz döner.
pub fn hyphenate(u: &str) -> String {
    let u = u.replace('-', "").to_lowercase();
    if u.len() != 32 || !u.is_ascii() {
        return u;
    }
    format!("{}-{}-{}-{}-{}", &u[..8], &u[8..12], &u[12..16], &u[16..20], &u[20..])
}

/// online-mode=false sunucunun oyuncuya verdiği UUID (Java'daki `UUID.nameUUIDFromBytes`).
pub fn offline_uuid(name: &str) -> String {
    let mut h: [u8; 16] = Md5::digest(format!("OfflinePlayer:{name}")).into();
    h[6] = (h[6] & 0x0f) | 0x30;
    h[8] = (h[8] & 0x3f) | 0x80;
    hyphenate(&h.iter().map(|b| format!("{b:02x}")).collect::<String>())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Account {
    /// Mojang / Microsoft hesabı.
    Premium,
    Offline,
    Unknown,
}

pub fn account_type(uuid: &str) -> Account {
    let u = uuid.replace('-', "");
    match (u.len(), u.as_bytes().get(12)) {
        (32, Some(b'4')) => Account::Premium,
        (32, Some(b'3')) => Account::Offline,
        _ => Account::Unknown,
    }
}

// ------------------------------------------------------------------ eşyalar
fn short(id: &str) -> String {
    id.replace("minecraft:", "")
}

fn id_of(t: Option<&Tag>) -> String {
    short(t.and_then(Tag::text).unwrap_or(""))
}

/// Büyüler: 1.20.5+ `{levels:{id:n}}`, 1.21.5+ `{id:n}`, eski `[{id, lvl}]`.
fn enchants(t: Option<&Tag>) -> Vec<(String, i64)> {
    match t {
        Some(Tag::List(v)) => v
            .iter()
            .map(|e| (id_of(e.get("id")), e.get("lvl").and_then(Tag::int).unwrap_or(1)))
            .filter(|(id, _)| !id.is_empty())
            .collect(),
        Some(t) => {
            let src = t.get("levels").filter(|l| matches!(l, Tag::Compound(_))).unwrap_or(t);
            let skip = ["show_in_tooltip", "levels"];
            src.entries()
                .iter()
                .filter(|(k, _)| !skip.contains(&k.as_str()))
                .filter_map(|(k, v)| Some((short(k), v.int()?)))
                .collect()
        }
        None => Vec::new(),
    }
}

/// Özel ad: düz metin, JSON metni ya da NBT metin bileşeni.
fn plain_text(t: &Tag) -> String {
    let Some(s) = t.text() else {
        return t.get("text").and_then(Tag::text).unwrap_or("").to_owned();
    };
    match serde_json::from_str(s) {
        Ok(Value::String(s)) => s,
        Ok(v @ Value::Object(_)) => {
            let part = |v: &Value| v["text"].as_str().unwrap_or("").to_owned();
            let extra = v["extra"].as_array().map_or(&[][..], Vec::as_slice);
            part(&v) + &extra.iter().map(part).collect::<String>()
        }
        _ => s.to_owned(),
    }
}

fn trim_of(t: &Tag) -> (String, String) {
    (id_of(t.get("pattern")), id_of(t.get("material")))
}

fn read_item(t: &Tag, lang: &GameLang) -> Item {
    let id = t.get("id").and_then(Tag::text).unwrap_or("");
    // tam eşleşme önce arandığı için yeni "count" ile eski "Count" aynı çağrıda bulunur
    let count = t.get("count").and_then(Tag::int).unwrap_or(1);
    let mut it = Item { id: short(id), name: lang.item_name(id), count, ..Item::default() };
    if let Some(c) = t.get("components") {
        let get = |k: &str| c.get(&format!("minecraft:{k}")).or_else(|| c.get(k));
        it.enchants = enchants(get("enchantments"));
        it.stored = enchants(get("stored_enchantments"));
        it.trim = get("trim").map(trim_of);
        it.custom_name = get("custom_name").map(plain_text).unwrap_or_default();
        it.damage = get("damage").and_then(Tag::int).unwrap_or(0);
        it.color = get("dyed_color").and_then(|d| d.get("rgb").unwrap_or(d).int());
        it.unbreakable = get("unbreakable").is_some();
        const SHOWN: [&str; 8] = [
            "enchantments",
            "stored_enchantments",
            "trim",
            "custom_name",
            "damage",
            "dyed_color",
            "unbreakable",
            "repair_cost",
        ];
        it.extra = c.entries().iter().map(|(k, _)| short(k)).filter(|k| !SHOWN.contains(&k.as_str())).collect();
    } else if let Some(tag) = t.get("tag") {
        it.enchants = enchants(tag.get("Enchantments"));
        it.stored = enchants(tag.get("StoredEnchantments"));
        it.trim = tag.get("Trim").map(trim_of);
        if let Some(d) = tag.get("display") {
            it.custom_name = d.get("Name").map(plain_text).unwrap_or_default();
            it.color = d.get("color").and_then(Tag::int);
        }
        it.damage = tag.get("Damage").and_then(Tag::int).unwrap_or(0);
        it.unbreakable = tag.get("Unbreakable").and_then(Tag::int).unwrap_or(0) != 0;
    }
    it
}

/// Giyilen zırhın puanı (0-20).
pub fn armor_points<'a>(ids: impl IntoIterator<Item = &'a str>) -> u32 {
    const POINTS: [(&str, [u32; 4]); 7] = [
        ("leather", [1, 3, 2, 1]),
        ("golden", [2, 5, 3, 1]),
        ("chainmail", [2, 5, 4, 1]),
        ("copper", [2, 4, 3, 1]),
        ("iron", [2, 6, 5, 2]),
        ("diamond", [3, 8, 6, 3]),
        ("netherite", [3, 8, 6, 3]),
    ];
    const PIECES: [&str; 4] = ["helmet", "chestplate", "leggings", "boots"];
    let one = |id: &str| {
        if id == "turtle_helmet" {
            return 2;
        }
        let (mat, piece) = id.rsplit_once('_').unwrap_or((id, ""));
        let p = PIECES.iter().position(|x| *x == piece);
        POINTS.iter().find(|(m, _)| *m == mat).zip(p).map_or(0, |((_, v), i)| v[i])
    };
    ids.into_iter().map(one).sum::<u32>().min(20)
}

/// Eşyanın dayanıklılığı; aşınmayan eşyada 0.
pub fn max_durability(id: &str) -> u32 {
    const SINGLE: [(&str, u32); 14] = [
        ("elytra", 432),
        ("bow", 384),
        ("crossbow", 465),
        ("trident", 250),
        ("shield", 336),
        ("fishing_rod", 64),
        ("shears", 238),
        ("flint_and_steel", 64),
        ("mace", 500),
        ("carrot_on_a_stick", 25),
        ("brush", 64),
        ("warped_fungus_on_a_stick", 100),
        ("turtle_helmet", 275),
        ("wolf_armor", 64),
    ];
    const ARMOR: [(&str, u32); 7] = [
        ("leather", 5),
        ("chainmail", 15),
        ("iron", 15),
        ("golden", 7),
        ("diamond", 33),
        ("netherite", 37),
        ("copper", 11),
    ];
    const PIECE: [(&str, u32); 4] = [("helmet", 11), ("chestplate", 16), ("leggings", 15), ("boots", 13)];
    const TOOL: [(&str, u32); 7] = [
        ("wooden", 59),
        ("stone", 131),
        ("iron", 250),
        ("golden", 32),
        ("diamond", 1561),
        ("netherite", 2031),
        ("copper", 190),
    ];
    let of = |list: &[(&str, u32)], k: &str| list.iter().find(|(n, _)| *n == k).map(|(_, v)| *v);
    if let Some(n) = of(&SINGLE, id) {
        return n;
    }
    let (mat, kind) = id.split_once('_').unwrap_or((id, ""));
    if let (Some(a), Some(b)) = (of(&ARMOR, mat), of(&PIECE, kind)) {
        return a * b;
    }
    if ["sword", "pickaxe", "axe", "shovel", "hoe"].contains(&kind) {
        return of(&TOOL, mat).unwrap_or(0);
    }
    0
}

// ------------------------------------------------------------------ dosyalar
pub struct Players {
    path: PathBuf,
}

/// Adlar: UUID -> ad.
pub type Names = HashMap<String, String>;

impl Players {
    pub fn new(server_path: &Path) -> Self {
        Self { path: server_path.to_owned() }
    }

    fn level(&self) -> String {
        Properties::new(&self.path).level_name().unwrap_or_else(|_| "world".into())
    }

    /// `kind`: "stats" ya da "advancements"; yeni sürümlerde `players/` altındadır.
    fn side_files(&self, kind: &str, file: &str) -> [PathBuf; 2] {
        let w = self.path.join(self.level());
        [w.join(kind).join(file), w.join("players").join(kind).join(file)]
    }

    fn data_files(&self) -> BTreeMap<String, PathBuf> {
        let w = self.path.join(self.level());
        let dirs =
            [w.join("playerdata"), w.join("players").join("data"), w.join("players"), self.path.join("playerdata")];
        let mut out = BTreeMap::new();
        for d in dirs {
            for e in fs::read_dir(d).into_iter().flatten().flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if let Some(u) = name.strip_suffix(".dat") {
                    out.insert(hyphenate(u), e.path());
                }
            }
        }
        out
    }

    /// usercache.json, sonra latest.log'daki giriş satırları.
    pub fn names(&self) -> Names {
        let mut names = Names::new();
        let cache = read_text(&self.path.join("usercache.json")).ok().and_then(|t| serde_json::from_str(&t).ok());
        if let Some(Value::Array(list)) = cache {
            for e in &list {
                if let (Some(n), Some(u)) = (e["name"].as_str(), e["uuid"].as_str()) {
                    if !n.is_empty() {
                        names.insert(hyphenate(u), n.to_owned());
                    }
                }
            }
        }
        static UUID: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"(?i)UUID of player ([A-Za-z0-9_.*~-]+) is ([a-f0-9-]+)").unwrap());
        static JOIN: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"(?i)INFO\]:\s*(?:System chat:\s*)?([A-Za-z0-9_.*~-]+)\s+joined the game").unwrap()
        });
        let Ok(log) = fs::File::open(self.path.join("logs").join("latest.log")) else { return names };
        let mut known: HashSet<String> = names.values().cloned().collect();
        for raw in std::io::BufReader::new(log).split(b'\n').map_while(std::io::Result::ok) {
            let line = String::from_utf8_lossy(&raw);
            if let Some(c) = UUID.captures(&line) {
                names.insert(hyphenate(&c[2]), c[1].to_owned());
                known.insert(c[1].to_owned());
            } else if let Some(c) = JOIN.captures(&line) {
                if known.insert(c[1].to_owned()) {
                    names.insert(offline_uuid(&c[1]), c[1].to_owned());
                }
            }
        }
        names
    }

    /// Kayıtlı bütün oyuncular; çevrimiçiler önce, sonra ada göre. `online` verilmezse (sunucu panelin dışında
    /// çalışıyor olabilir) son bir dakikada yazılmış istatistik dosyası çevrimiçi sayılır.
    pub fn list(&self, online: Option<&[String]>) -> Vec<Player> {
        let names = self.names();
        let mut out: Vec<Player> = self
            .data_files()
            .into_iter()
            .map(|(uuid, file)| {
                let name = names.get(&uuid).cloned().or_else(|| name_in(&file));
                let name = name.unwrap_or_else(|| format!("Bilinmeyen ({})", uuid.chars().take(8).collect::<String>()));
                let online = match online {
                    Some(list) => list.contains(&name),
                    None => self.stats_file(&uuid).and_then(|p| modified(&p)).is_some_and(|t| {
                        SystemTime::now().duration_since(t).unwrap_or_default() < Duration::from_secs(60)
                    }),
                };
                Player { name, uuid, file, online }
            })
            .collect();
        out.sort_by_cached_key(|p| (!p.online, p.name.to_lowercase()));
        out
    }

    fn stats_file(&self, uuid: &str) -> Option<PathBuf> {
        let plain = uuid.replace('-', "");
        [hyphenate(uuid), plain]
            .iter()
            .flat_map(|u| self.side_files("stats", &format!("{u}.json")))
            .find(|p| p.exists())
    }

    pub fn stats(&self, p: &Player) -> Option<Stats> {
        let file = self.stats_file(&p.uuid)?;
        let all: Value = serde_json::from_str(&read_text(&file).ok()?).ok()?;
        let c = &all["stats"]["minecraft:custom"];
        let n = |k: &str| c[format!("minecraft:{k}")].as_i64();
        Some(Stats {
            play_time_sec: n("play_time").or_else(|| n("play_one_minute")).unwrap_or(0) / 20,
            deaths: n("deaths").unwrap_or(0),
            jumps: n("jump").unwrap_or(0),
            mob_kills: n("mob_kills").unwrap_or(0),
            player_kills: n("player_kills").unwrap_or(0),
            walk_cm: n("walk_one_cm").unwrap_or(0),
            last_seen: modified(&file).max(modified(&p.file)),
        })
    }

    /// Tamamlanan gelişimler (tarifler hariç), ada göre.
    pub fn advancements(&self, p: &Player) -> Vec<String> {
        let files = self.side_files("advancements", &format!("{}.json", p.uuid));
        let Some(text) = files.iter().find_map(|f| read_text(f).ok()) else { return Vec::new() };
        let Ok(Value::Object(all)) = serde_json::from_str(&text) else { return Vec::new() };
        let done = |(k, v): (&String, &Value)| {
            (v["done"] == Value::Bool(true) && !k.starts_with("minecraft:recipes/")).then(|| short(k))
        };
        let mut out: Vec<String> = all.iter().filter_map(done).collect();
        out.sort();
        out
    }

    /// Oyuncunun dosyalarını sunucu klasöründeki `spypaper_deleted_players/` altına taşır (silmez). Taşınan sayı.
    pub fn delete(&self, p: &Player) -> Result<usize> {
        let fail = |f: &Path| {
            Error::new("Silinemedi: {path}\nSunucu ya da başka bir program dosyayı kullanıyor olabilir.")
                .with("path", f.display())
        };
        let safe: String = p.name.chars().map(|c| if r#"<>:"/\|?*"#.contains(c) { '_' } else { c }).collect();
        let stamp = Local::now().format("%Y%m%d-%H%M%S");
        let id: String = p.uuid.chars().take(8).collect();
        let dest = self.path.join("spypaper_deleted_players").join(format!("{safe}_{id}_{stamp}"));
        let mut files = vec![p.file.clone(), p.file.with_extension("dat_old")];
        for kind in ["stats", "advancements"] {
            files.extend(self.side_files(kind, &format!("{}.json", p.uuid)));
        }
        let mut n = 0;
        for f in files.iter().filter(|f| f.is_file()) {
            let Ok(rel) = f.strip_prefix(&self.path) else { continue };
            let to = dest.join(rel);
            fs::create_dir_all(to.parent().unwrap_or(&dest)).map_err(|_| fail(&dest))?;
            fs::rename(f, &to).map_err(|_| fail(f))?;
            n += 1;
        }
        Ok(n)
    }

    pub fn details(&self, p: &Player, lang: &GameLang) -> std::io::Result<Details> {
        nbt::read_file(&p.file).map(|t| read_details(&t, lang))
    }
}

fn modified(p: &Path) -> Option<SystemTime> {
    fs::metadata(p).and_then(|m| m.modified()).ok()
}

/// Bukkit tabanlı sunucular son bilinen adı oyuncu dosyasına yazar.
fn name_in(file: &Path) -> Option<String> {
    let t = nbt::read_file(file).ok()?;
    let name = t.get("bukkit")?.get("lastKnownName")?.text()?;
    (!name.is_empty()).then(|| name.to_owned())
}

fn round1(n: f64) -> f64 {
    (n * 10.0).round() / 10.0
}

pub fn read_details(t: &Tag, lang: &GameLang) -> Details {
    let num = |k: &str| t.get(k).and_then(Tag::number);
    let int = |k: &str, or: i64| t.get(k).and_then(Tag::int).unwrap_or(or);
    let item = |t: &Tag| read_item(t, lang);
    let filled = |t: &&Tag| t.get("id").and_then(Tag::text).is_some_and(|s| !s.is_empty());

    let inv = t.get("Inventory").map_or(&[][..], Tag::list);
    // aynı yuva iki kez yazılmışsa sonuncusu geçerlidir
    let slots: BTreeMap<i64, &Tag> = inv.iter().map(|i| (i.get("Slot").and_then(Tag::int).unwrap_or(0), i)).collect();

    // Zırh: 1.21.5+ "equipment", eski düzende 100-103 arası yuvalar, varlık düzeninde "ArmorItems" (bottan miğfere)
    let eq = |k: &str| t.get("equipment").and_then(|e| e.get(k)).filter(filled);
    let worn = t.get("ArmorItems").map_or(&[][..], Tag::list);
    let armor: [Option<Item>; 4] = [("head", 103), ("chest", 102), ("legs", 101), ("feet", 100)].map(|(key, slot)| {
        let old = || slots.get(&slot).copied();
        eq(key).or_else(old).or_else(|| worn.get((slot - 100) as usize).filter(filled)).map(item)
    });
    let hand = || t.get("HandItems").and_then(|h| h.list().get(1)).filter(filled);
    let offhand = eq("offhand").or_else(|| slots.get(&-106).copied()).or_else(hand).map(item);

    let ender = ["EnderItems", "ender_items"].iter().find_map(|k| t.get(k)).map_or(&[][..], Tag::list);
    let slot_of = |t: &Tag| Slot::Number(t.get("Slot").and_then(Tag::int).unwrap_or(-1));

    let triple = |t: Option<&Tag>| match t {
        Some(Tag::List(v)) => v.iter().filter_map(Tag::number).collect(),
        Some(Tag::Ints(v)) => v.iter().map(|n| f64::from(*n)).collect::<Vec<_>>(),
        _ => Vec::new(),
    };
    let dimension = |t: Option<&Tag>| match t {
        Some(Tag::Text(s)) => s.clone(),
        // 1.16 öncesi sayısal boyut
        Some(n) if n.int() == Some(-1) => "minecraft:the_nether".into(),
        Some(n) if n.int() == Some(1) => "minecraft:the_end".into(),
        _ => "minecraft:overworld".into(),
    };
    let place = |dim: Option<&Tag>, at: Option<&Tag>| match triple(at)[..] {
        [x, y, z] => Some(Place { dimension: dimension(dim), x: round1(x), y: round1(y), z: round1(z) }),
        _ => None,
    };
    let death = t.get("LastDeathLocation");
    Details {
        xp_level: int("XpLevel", 0),
        xp_progress: num("XpP").unwrap_or(0.0).clamp(0.0, 1.0),
        health: num("Health").unwrap_or(0.0),
        absorption: num("AbsorptionAmount").unwrap_or(0.0),
        food: int("foodLevel", 0),
        gamemode: int("playerGameType", -1),
        armor_points: armor_points(armor.iter().flatten().map(|i| i.id.as_str())),
        inventory: slots.range(0..=35).map(|(s, t)| (Slot::Number(*s), item(t))).collect(),
        armor,
        offhand,
        ender: ender.iter().filter(filled).map(|t| (slot_of(t), item(t))).collect(),
        last_death: death.and_then(|d| place(d.get("dimension"), d.get("pos"))),
        pos: place(t.get("Dimension"), t.get("Pos")),
        rot: match triple(t.get("Rotation"))[..] {
            [a, b] => (round1(a), round1(b)),
            _ => (0.0, 0.0),
        },
    }
}

// ------------------------------------------------------------------ komutlar
/// Komutta kullanılacak ad; harf, rakam ve `_` dışında karakter varsa tırnak içine alınır.
pub fn quote(name: &str) -> String {
    if !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        name.to_owned()
    } else {
        format!("\"{}\"", name.replace(['"', '\\'], ""))
    }
}

pub fn heal(p: &str) -> String {
    format!("effect give {} minecraft:instant_health 1 10", quote(p))
}

pub fn feed(p: &str) -> String {
    format!("effect give {} minecraft:saturation 1 20", quote(p))
}

pub fn starve(p: &str) -> String {
    format!("effect give {} minecraft:hunger 30 255", quote(p))
}

pub fn kill(p: &str) -> String {
    format!("kill {}", quote(p))
}

pub fn to_spawn(p: &str) -> String {
    format!("execute in minecraft:overworld run tp {} 0 ~ 0", quote(p))
}

pub fn give(p: &str, item: &str, amount: u32) -> String {
    format!("give {} minecraft:{item} {amount}", quote(p))
}

pub fn teleport(p: &str, to: &Place) -> String {
    format!("execute in {} run tp {} {} {} {}", to.dimension, quote(p), to.x, to.y, to.z)
}

pub fn teleport_to(p: &str, target: &str) -> String {
    format!("tp {} {}", quote(p), quote(target))
}

/// Rastgele ışınlama. Geniş alanlı tek bir spreadplayers, boşluk dünyasında inecek yer bulamayınca binlerce parça
/// üretip sunucuyu kilitler; bunun yerine birkaç noktanın dar çevresi denenir. Oyuncu birine ışınlandıysa sonraki
/// denemeler çalışmaz (nokta deniz olabilir).
pub fn random_teleport(p: &str, points: &[(i32, i32)]) -> Vec<String> {
    const NEAR: i32 = 48;
    let p = quote(p);
    let side = 2 * NEAR + 4;
    let mut skip = String::new();
    let mut out = Vec::new();
    for (x, z) in points {
        let cmd = format!("spreadplayers {x} {z} 0 {NEAR} false {p}");
        out.push(if skip.is_empty() { cmd } else { format!("execute{skip} run {cmd}") });
        let (a, b) = (x - NEAR - 2, z - NEAR - 2);
        skip += &format!(" unless entity @a[name={p},x={a},y=-2048,z={b},dx={side},dy=4096,dz={side}]");
    }
    out
}

/// "There are 2 of a max of 20 players online: a, b" -> a, b
pub fn parse_list(line: &str) -> Option<Vec<String>> {
    let (_, names) = line.split_once("players online:")?;
    Some(names.split(',').map(str::trim).filter(|n| !n.is_empty()).map(str::to_owned).collect())
}
