//! Bedrock oyuncuları (core/bedrock_players.py): dünya veritabanındaki bilgileri, izin listesi ve yetkiler.
//!
//! Veritabanında `player_<MsaId>` kaydı `player_server_<id>` kaydını gösterir; asıl veri oradadır. MsaId, xuid'den
//! hesaplanır ama tersi olmaz: adlar ve xuid'ler log'daki "Player connected" satırlarından öğrenilip saklanır.
use crate::bedrock::{is_bedrock, level_name};
use crate::error::{Error, Result};
use crate::gamelang::GameLang;
use crate::leveldb::{self, LevelDb};
use crate::nbt::{self, Tag};
use crate::players::{armor_points, Details, Item, Place, Slot};
use crate::util::{read_text, write_atomic};
use crate::ServerProcess;
use md5::{Digest, Md5};
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

static CONNECT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"Player (?:connected|Spawned|disconnected):\s*(.+?),? xuid:\s*(\d+)").unwrap());

/// Yetki düzeyleri, dünyadaki sayısıyla (0–3).
pub const LEVELS: [&str; 4] = ["visitor", "member", "operator", "custom"];
/// "Özel" yetkide tek tek açılan yetenekler (oyundaki ekranla aynı) ve üyede açık olup olmadığı.
pub const ABILITIES: [(&str, bool); 8] = [
    ("build", true),
    ("mine", true),
    ("doorsandswitches", true),
    ("opencontainers", true),
    ("attackplayers", true),
    ("attackmobs", true),
    ("op", false),
    ("teleport", false),
];
/// Büyülerin veritabanındaki sayıları -> Java'daki kimlikleri (adları oyunun dil dosyasında bunlarla durur).
const ENCHANTS: [&str; 41] = [
    "protection",
    "fire_protection",
    "feather_falling",
    "blast_protection",
    "projectile_protection",
    "thorns",
    "respiration",
    "depth_strider",
    "aqua_affinity",
    "sharpness",
    "smite",
    "bane_of_arthropods",
    "knockback",
    "fire_aspect",
    "looting",
    "efficiency",
    "silk_touch",
    "unbreaking",
    "fortune",
    "power",
    "punch",
    "flame",
    "infinity",
    "luck_of_the_sea",
    "lure",
    "frost_walker",
    "mending",
    "binding_curse",
    "vanishing_curse",
    "impaling",
    "riptide",
    "loyalty",
    "channeling",
    "multishot",
    "piercing",
    "quick_charge",
    "soul_speed",
    "swift_sneak",
    "wind_burst",
    "density",
    "breach",
];

pub type Abilities = BTreeMap<String, bool>;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Player {
    pub name: String,
    /// Bilinmiyorsa boş.
    pub xuid: String,
    /// Dünyadaki kaydı; hiç girmemişse boş.
    pub record: String,
    pub allowed: bool,
}

pub struct Full {
    /// Sunucuya hiç girmemişse yok.
    pub data: Option<Details>,
    pub level: &'static str,
    pub abilities: Abilities,
}

fn fail(e: impl std::fmt::Display) -> Error {
    Error::new("İşlem başarısız: {e}").with("e", e)
}

/// Xbox kimliği -> oyuncunun dünyadaki kimliği.
fn msa_id(xuid: &str) -> String {
    let mut h: [u8; 16] = Md5::digest(format!("pocket-auth-1-xuid:{xuid}")).into();
    h[6] = h[6] & 0x0f | 0x30;
    h[8] = h[8] & 0x3f | 0x80;
    let hex: String = h.iter().map(|b| format!("{b:02x}")).collect();
    [&hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..]].join("-")
}

// ------------------------------------------------------------------ JSON dosyaları
/// Boş listeyi sunucu `null` yazar; türü uymayan içerik boş sayılır. Dosya var ama okunamıyorsa üzerine yazılmasın
/// diye hata verir.
fn read(path: &Path) -> Result<Value> {
    match read_text(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Value::Null),
        Err(e) => Err(fail(e)),
        Ok(t) if t.trim().is_empty() => Ok(Value::Null),
        Ok(t) => serde_json::from_str(t.trim_start_matches('\u{feff}')).map_err(fail),
    }
}

fn write(path: &Path, v: &Value) -> Result<()> {
    fs::create_dir_all(path.parent().unwrap_or(path)).map_err(fail)?;
    write_atomic(path, &serde_json::to_vec_pretty(v).unwrap_or_default()).map_err(fail)
}

fn rows(path: &Path) -> Result<Vec<Value>> {
    Ok(match read(path)? {
        Value::Array(a) => a.into_iter().filter(Value::is_object).collect(),
        _ => Vec::new(),
    })
}

fn map(path: &Path) -> Result<Map<String, Value>> {
    Ok(match read(path)? {
        Value::Object(m) => m,
        _ => Map::new(),
    })
}

fn id(v: &Value) -> String {
    v.as_str().map_or_else(|| v.as_u64().map(|n| n.to_string()).unwrap_or_default(), str::to_owned)
}

fn names_file(server: &Path) -> PathBuf {
    server.join(".spypaper").join("bedrock_names.json")
}

fn pending_file(server: &Path) -> PathBuf {
    server.join(".spypaper").join("pending_perms.json")
}

/// Sunucu satırı: bağlanan oyuncunun adı ve xuid'si kalıcı olarak hatırlanır.
pub(crate) fn on_line(server: &Path, line: &str) {
    let Some(c) = CONNECT.captures(line) else { return };
    let Ok(mut all) = map(&names_file(server)) else { return };
    let name = c[1].trim();
    if all.get(&c[2]).is_none_or(|n| n != name) {
        all.insert(c[2].to_owned(), name.into());
        let _ = write(&names_file(server), &Value::Object(all));
    }
}

/// xuid -> ad
fn names(server: &Path, allowed: &[Value]) -> HashMap<String, String> {
    let mut out: HashMap<String, String> = HashMap::new();
    for e in allowed {
        if let (x, Some(n)) = (id(&e["xuid"]), e["name"].as_str()) {
            out.insert(x, n.to_owned());
        }
    }
    let saved = map(&names_file(server)).unwrap_or_default();
    out.extend(saved.into_iter().filter_map(|(x, n)| Some((x, n.as_str()?.to_owned()))));
    let log = fs::read(server.join("logs").join("latest.log")).unwrap_or_default();
    let log = String::from_utf8_lossy(&log);
    out.extend(CONNECT.captures_iter(&log).map(|c| (c[2].to_owned(), c[1].trim().to_owned())));
    out.remove("");
    out
}

// ------------------------------------------------------------------ liste ve ayrıntı
fn db_dir(server: &Path) -> Result<PathBuf> {
    Ok(server.join("worlds").join(level_name(server)?).join("db"))
}

fn open(server: &Path) -> Result<Option<LevelDb>> {
    let dir = db_dir(server)?;
    let unreadable = |e| Error::new("Dünya veritabanı okunamadı: {e}").with("e", e);
    if dir.is_dir() {
        LevelDb::open(&dir).map(Some).map_err(unreadable)
    } else {
        Ok(None)
    }
}

/// Dünyaya girmiş oyuncular ve izin listesinde olup hiç girmemiş olanlar.
pub fn list(server: &Path) -> Result<Vec<Player>> {
    let allowed = rows(&server.join("allowlist.json"))?;
    let names = names(server, &allowed);
    let ids: HashMap<String, &String> = names.keys().map(|x| (msa_id(x), x)).collect();
    let on = |name: &str, xuid: &str| {
        allowed.iter().any(|e| {
            (!xuid.is_empty() && id(&e["xuid"]) == xuid)
                || e["name"].as_str().is_some_and(|n| n.to_lowercase() == name.to_lowercase())
        })
    };
    let mut out = Vec::new();
    let refs = match open(server)? {
        Some(mut db) => db.scan(b"player_", b"player_server_").map_err(fail)?,
        None => BTreeMap::new(),
    };
    for (key, value) in refs {
        let Ok(t) = nbt::parse(&value, true) else { continue };
        let text = |k: &str| t.get(k).and_then(Tag::text).unwrap_or("").to_owned();
        let (msa, record) = (Some(text("MsaId")).filter(|m| !m.is_empty()), text("ServerId"));
        let msa = msa.unwrap_or_else(|| String::from_utf8_lossy(&key[7..]).into_owned());
        let xuid = ids.get(&msa).map(|x| (*x).clone()).unwrap_or_default();
        let name = names.get(&xuid).cloned().unwrap_or_else(|| msa.chars().take(8).collect());
        out.push(Player { allowed: on(&name, &xuid), name, xuid, record });
    }
    let seen: HashSet<String> = out.iter().flat_map(|p| [p.xuid.clone(), p.name.to_lowercase()]).collect();
    for e in &allowed {
        let (xuid, name) = (id(&e["xuid"]), e["name"].as_str().unwrap_or("").to_owned());
        if !name.is_empty() && (xuid.is_empty() || !seen.contains(&xuid)) && !seen.contains(&name.to_lowercase()) {
            out.push(Player { name, xuid, record: String::new(), allowed: true });
        }
    }
    out.sort_by_key(|p| p.name.to_lowercase());
    Ok(out)
}

pub fn details(server: &Path, p: &Player, lang: &GameLang) -> Result<Full> {
    let tag = match open(server)? {
        Some(mut db) if !p.record.is_empty() => db.get(p.record.as_bytes()).map_err(fail)?,
        _ => None,
    };
    let tag = tag.and_then(|d| nbt::parse(&d, true).ok());
    let number = |k: &str| tag.as_ref().and_then(|t| t.get(k)).and_then(Tag::int);
    let world = number("playerPermissionsLevel").and_then(|n| LEVELS.get(usize::try_from(n).ok()?)).copied();
    let file = permission(server, &p.xuid)?;
    let level = LEVELS.into_iter().find(|l| file.as_deref() == Some(l)).or(world).unwrap_or("member");
    let waiting = pending(server)?.remove(&p.xuid);
    let of = |k: &str, member: bool| match (&waiting, level) {
        (Some(w), _) => w[k].as_bool().unwrap_or_else(|| w[k].as_i64() == Some(1)),
        (None, "visitor") => false,
        (None, "operator") => true,
        (None, "member") => member,
        _ => tag.as_ref().and_then(|t| t.get("abilities")?.get(k)?.int()).map_or(member, |n| n != 0),
    };
    let abilities = ABILITIES.iter().map(|(k, member)| ((*k).to_owned(), of(k, *member))).collect();
    Ok(Full { data: tag.as_ref().map(|t| read_details(t, lang)), level, abilities })
}

fn item(t: &Tag, lang: &GameLang) -> Option<Item> {
    let (name, count) = (t.get("Name")?.text()?, t.get("Count")?.int()?);
    if name.is_empty() || count == 0 {
        return None;
    }
    let id = name.strip_prefix("minecraft:").unwrap_or(name).to_owned();
    let tag = t.get("tag");
    let list = tag.and_then(|t| t.get("ench")).map_or(&[][..], Tag::list);
    let magic: Vec<(String, i64)> = list
        .iter()
        .filter_map(|e| {
            let n = e.get("id")?.int()?;
            let name =
                usize::try_from(n).ok().and_then(|n| ENCHANTS.get(n)).map_or(format!("#{n}"), |s| (*s).to_owned());
            Some((name, e.get("lvl").and_then(Tag::int).unwrap_or(1)))
        })
        .collect();
    let book = id == "enchanted_book";
    Some(Item {
        name: lang.item_name(&id),
        count,
        custom_name: tag.and_then(|t| t.get("display")?.get("Name")?.text()).unwrap_or("").to_owned(),
        // `Damage` alanı eski sürümlerde renk gibi şeyler de taşır; yıpranma `tag` içindedir
        damage: tag.and_then(|t| t.get("Damage")?.int()).unwrap_or(0),
        unbreakable: tag.and_then(|t| t.get("Unbreakable")?.int()) == Some(1),
        enchants: if book { Vec::new() } else { magic.clone() },
        stored: if book { magic } else { Vec::new() },
        id,
        ..Item::default()
    })
}

fn read_details(t: &Tag, lang: &GameLang) -> Details {
    let items = |k: &str| -> Vec<Option<(Slot, Item)>> {
        let all = t.get(k).map_or(&[][..], Tag::list).iter();
        all.map(|i| Some((Slot::Number(i.get("Slot").and_then(Tag::int).unwrap_or(-1)), item(i, lang)?))).collect()
    };
    let attribute = |name: &str| {
        let all = t.get("Attributes").map_or(&[][..], Tag::list);
        let a = all.iter().find(|a| a.get("Name").and_then(Tag::text) == Some(name))?;
        a.get("Current").or_else(|| a.get("Base"))?.number()
    };
    let int = |k: &str| t.get(k).and_then(Tag::int);
    let worn = items("Armor");
    let armor: [Option<Item>; 4] = std::array::from_fn(|i| worn.get(i).cloned().flatten().map(|(_, i)| i));
    let round = |n: f64| (n * 10.0).round() / 10.0;
    let at: Vec<f64> = t.get("Pos").map_or(&[][..], Tag::list).iter().filter_map(Tag::number).map(round).collect();
    let dimension = match int("DimensionId") {
        Some(1) => "minecraft:the_nether",
        Some(2) => "minecraft:the_end",
        _ => "minecraft:overworld",
    };
    Details {
        xp_level: int("PlayerLevel").unwrap_or(0),
        xp_progress: t.get("PlayerLevelProgress").and_then(Tag::number).unwrap_or(0.0).clamp(0.0, 1.0),
        health: attribute("minecraft:health").unwrap_or(0.0),
        absorption: attribute("minecraft:absorption").unwrap_or(0.0),
        food: attribute("minecraft:player.hunger").unwrap_or(0.0) as i64,
        // Java'nın sayıları: izleyici Bedrock'ta 6'dır, 5 "varsayılan" demektir
        gamemode: match int("PlayerGameMode") {
            Some(6) => 3,
            Some(n @ 0..=2) => n,
            _ => -1,
        },
        armor_points: armor_points(armor.iter().flatten().map(|i| i.id.as_str())),
        inventory: items("Inventory").into_iter().flatten().collect(),
        armor,
        offhand: items("Offhand").into_iter().flatten().next().map(|(_, i)| i),
        ender: items("EnderChestInventory").into_iter().flatten().collect(),
        last_death: None,
        pos: match at[..] {
            [x, y, z] => Some(Place { dimension: dimension.into(), x, y, z }),
            _ => None,
        },
        rot: (0.0, 0.0),
    }
}

// ------------------------------------------------------------------ izin listesi ve yetkiler
fn permission(server: &Path, xuid: &str) -> Result<Option<String>> {
    let all = rows(&server.join("permissions.json"))?;
    let mine = all.iter().find(|e| !xuid.is_empty() && id(&e["xuid"]) == xuid);
    Ok(mine.and_then(|e| e["permission"].as_str()).map(str::to_owned))
}

/// `permissions.json`; "member" varsayılandır ve dosyada durmaz.
pub fn set_permission(server: &Path, xuid: &str, level: &str) -> Result<()> {
    let file = server.join("permissions.json");
    let mut all = rows(&file)?;
    all.retain(|e| id(&e["xuid"]) != xuid);
    if level != "member" {
        all.push(json!({"permission": level, "xuid": xuid}));
    }
    write(&file, &all.into())
}

/// İzin listesine ekler ya da çıkarır. Sunucu kapalıyken; açıkken `allowlist add|remove` komutu kullanılır.
pub fn set_allowed(server: &Path, p: &Player, on: bool) -> Result<()> {
    let file = server.join("allowlist.json");
    let mut all = rows(&file)?;
    all.retain(|e| {
        let same = e["name"].as_str().is_some_and(|n| n.to_lowercase() == p.name.to_lowercase());
        !(same || (!p.xuid.is_empty() && id(&e["xuid"]) == p.xuid))
    });
    if on {
        let mut e = json!({"ignoresPlayerLimit": false, "name": p.name});
        if !p.xuid.is_empty() {
            e["xuid"] = p.xuid.clone().into();
        }
        all.push(e);
    }
    write(&file, &all.into())
}

/// Yetkiyi dünyaya da yazar. Sunucu kapalı olmalı. Oyuncunun dünyada kaydı yoksa `false`.
fn write_world(server: &Path, xuid: &str, level: &str, custom: &Abilities) -> Result<bool> {
    let dir = db_dir(server)?;
    let Some(mut db) = open(server)? else { return Ok(false) };
    let Some(r) = db.get(format!("player_{}", msa_id(xuid)).as_bytes()).map_err(fail)? else { return Ok(false) };
    let r = nbt::parse(&r, true).map_err(fail)?;
    let record = r.get("ServerId").and_then(Tag::text).unwrap_or("").as_bytes().to_vec();
    let Some(data) = (if record.is_empty() { None } else { db.get(&record).map_err(fail)? }) else { return Ok(false) };
    let n = LEVELS.iter().position(|l| *l == level).unwrap_or(1) as i64;
    let can: Vec<(&str, i64)> = ABILITIES
        .iter()
        .map(|(k, member)| {
            let on = match level {
                "visitor" => false,
                "operator" => true,
                "custom" => custom.get(*k).copied().unwrap_or(*member),
                _ => *member,
            };
            (*k, i64::from(on))
        })
        .collect();
    let paths: Vec<[&str; 2]> = can.iter().map(|(k, _)| ["abilities", *k]).collect();
    let mut changes: Vec<(&[&str], i64)> =
        vec![(&["playerPermissionsLevel"], n), (&["permissionsLevel"], i64::from(level == "operator"))];
    changes.extend(paths.iter().zip(&can).map(|(p, (_, v))| (&p[..], *v)));
    let new = nbt::patch_le(&data, &changes).map_err(fail)?;
    leveldb::put(&dir, &record, &new).map_err(|e| Error::new("Yetki yazılamadı: {e}").with("e", e))?;
    Ok(true)
}

fn pending(server: &Path) -> Result<Map<String, Value>> {
    map(&pending_file(server))
}

fn set_pending(server: &Path, xuid: &str, custom: Option<&Abilities>) -> Result<()> {
    let mut all = pending(server)?;
    let old = match custom {
        Some(c) => all.insert(xuid.to_owned(), json!(c)),
        None => all.remove(xuid),
    };
    if custom.is_some() || old.is_some() {
        write(&pending_file(server), &Value::Object(all))?;
    }
    Ok(())
}

/// Kapalı sunucuda yetki verir. Oyuncu hiç girmemişse "Özel" yetki ilk girişinden sonra uygulanmak üzere bekler: `true`.
pub fn apply(server: &ServerProcess, xuid: &str, level: &str, custom: &Abilities) -> Result<bool> {
    let _hold = server.hold()?;
    let path = server.profile().path();
    let written = write_world(&path, xuid, level, custom)?;
    let wait = !written && level == "custom";
    set_pending(&path, xuid, wait.then_some(custom))?;
    // sunucu girişte bu dosyaya bakar; "custom" yazılıysa dünyadaki yeteneklere dokunmaz
    set_permission(&path, xuid, level)?;
    Ok(wait)
}

/// Sunucu başlamadan hemen önce: bu arada ilk kez girmiş oyuncuların bekleyen yetkileri yazılır.
pub(crate) fn apply_pending(server: &Path) -> Result<()> {
    if !is_bedrock(server) || !pending_file(server).is_file() {
        return Ok(());
    }
    for (xuid, can) in pending(server)? {
        let can = can.as_object().into_iter().flatten();
        let can = can.map(|(k, v)| (k.clone(), v.as_bool().unwrap_or(v.as_i64() == Some(1)))).collect();
        if write_world(server, &xuid, "custom", &can)? {
            set_pending(server, &xuid, None)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Settings, State};

    /// Mojang'ın LevelDB'siyle üretilmiş dünya: silinen, yeniden yazılan ve hâlâ günlükte olan oyuncular.
    fn world(dir: &Path) -> ServerProcess {
        let db = dir.join("worlds/Dünya/db");
        fs::create_dir_all(&db).unwrap();
        let file = fs::File::open(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/bedrock_db.bin")).unwrap();
        zip::ZipArchive::new(file).unwrap().extract(&db).unwrap();
        fs::write(dir.join("server.properties"), "level-name=Dünya\n").unwrap();
        fs::write(dir.join("bedrock_server"), "").unwrap();
        fs::write(dir.join("permissions.json"), "null").unwrap();
        let allow = r#"[{"name": "Veli Can", "xuid": "2535400000000002"}, {"name": "Yeni", "xuid": "9"}]"#;
        fs::write(dir.join("allowlist.json"), allow).unwrap();
        on_line(dir, "[INFO] Player connected: Ali, xuid: 2535400000000001");
        ServerProcess::new(
            Settings::open(dir.join("config.json")).unwrap().add_server(dir.to_str().unwrap(), "B").unwrap(),
        )
    }

    #[test]
    fn players_are_read_from_the_world() {
        let d = tempfile::tempdir().unwrap();
        let server = world(d.path());
        let all = list(d.path()).unwrap();
        let row = |p: &Player| (p.name.clone(), p.record.clone(), p.allowed);
        assert_eq!(
            all.iter().map(row).collect::<Vec<_>>(),
            [
                ("Ali".to_owned(), "player_server_aaa".to_owned(), false),
                ("Veli Can".to_owned(), "player_server_bbb".to_owned(), true),
                ("Yeni".to_owned(), String::new(), true),
            ]
        );
        let lang = GameLang::default();
        let f = details(d.path(), &all[0], &lang).unwrap();
        assert_eq!(f.level, "operator");
        let x = f.data.unwrap();
        assert_eq!((x.xp_level, x.health, x.food, x.absorption, x.gamemode), (7, 13.5, 17, 4.0, 0));
        assert_eq!(x.pos.unwrap(), Place { dimension: "minecraft:the_nether".into(), x: -12.3, y: 70.6, z: 300.5 });
        assert_eq!(x.inventory.len(), 2);
        let (slot, sword) = &x.inventory[0];
        assert_eq!((*slot, sword.id.as_str(), sword.damage), (Slot::Number(0), "diamond_sword", 61));
        assert_eq!(sword.enchants, [("sharpness".to_owned(), 5), ("#99".to_owned(), 1)]);
        assert_eq!((sword.custom_name.as_str(), x.inventory[1].1.damage), ("Kılıç", 0));
        assert!(x.armor[0].is_none() && x.armor[1].as_ref().unwrap().id == "iron_chestplate" && x.armor_points == 6);
        assert_eq!(details(d.path(), &all[1], &lang).unwrap().data.unwrap().xp_level, 30);
        assert!(details(d.path(), &all[2], &lang).unwrap().data.is_none());
        assert_eq!(server.state(), State::Stopped);
    }

    #[test]
    fn permissions_are_written_into_the_world() {
        let d = tempfile::tempdir().unwrap();
        let (sp, lang) = (d.path(), GameLang::default());
        let server = world(sp);
        let custom: Abilities = [("build".to_owned(), false), ("teleport".to_owned(), true)].into();
        assert!(!apply(&server, "2535400000000002", "custom", &custom).unwrap());
        let veli = list(sp).unwrap().remove(1);
        let f = details(sp, &veli, &lang).unwrap();
        assert!(f.level == "custom" && !f.abilities["build"] && f.abilities["mine"] && f.abilities["teleport"]);
        assert_eq!(f.data.unwrap().inventory.len(), 2, "gerisi değişmez");
        apply(&server, "2535400000000002", "member", &custom).unwrap();
        assert_eq!(fs::read_to_string(sp.join("permissions.json")).unwrap(), "[]");
        let f = details(sp, &veli, &lang).unwrap();
        assert!(f.level == "member" && f.abilities["build"] && !f.abilities["op"]);

        // hiç girmemiş oyuncu: bekler; başka yetki verilince vazgeçilir
        assert!(apply(&server, "9", "custom", &custom).unwrap());
        apply_pending(sp).unwrap();
        assert_eq!(pending(sp).unwrap().len(), 1);
        let new = list(sp).unwrap().remove(2);
        assert!(details(sp, &new, &lang).unwrap().abilities["teleport"]);
        assert!(!apply(&server, "9", "operator", &custom).unwrap());
        assert!(pending(sp).unwrap().is_empty());
        set_pending(sp, "2535400000000001", Some(&custom)).unwrap();
        apply_pending(sp).unwrap();
        assert!(pending(sp).unwrap().is_empty());
        set_allowed(sp, &new, false).unwrap();
        set_allowed(sp, &veli, true).unwrap();
        assert_eq!(rows(&sp.join("allowlist.json")).unwrap().len(), 1);
    }
}
