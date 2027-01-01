//! Spypaper Modları (core/spymods.py): tek tıkla kurulan küçük veri ve kaynak paketleri; oyuncuların bir şey kurması
//! gerekmez. Veri paketi olanlar `<dünya>/datapacks/spypaper_mod_<kimlik>` klasörüne yazılır, kaynak paketi olanlar
//! (`spymods_rp` ayarı) İçerik Editörü'nün paketine eklenir.
use crate::content::{bytes, fail, mcmeta, write_folder, Files, Format};
use crate::error::{Error, Result};
use crate::height::data_format;
use crate::i18n::Translator;
use crate::image::{color, Image};
use serde_json::{json, Value};
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};

pub struct Mod {
    pub id: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    pub warning: &'static str,
    /// Kaynak paketi parçası (veri paketi değil).
    pub resource: bool,
    /// Çalışan sunucudan kaldırılırken gönderilen komutlar.
    pub cleanup: &'static [&'static str],
}

pub const MODS: [Mod; 6] = [
    Mod {
        id: "flat_bars",
        name: "Düz can ve açlık barı",
        about: "Kalpler, açlık, zırh ve hava simgeleri yerine düz, dolan barlar gösterir. Zehir, solma, donma ve emilim kalpleri kendi renginde görünür. Kaynak paketi olarak oyunculara gider.",
        warning: "Oyunculara ulaşması için İçerik Editörü'nde kaynak paketi paylaşımı açık olmalı. Minecraft 1.21 ve sonrası gerekir.",
        resource: true,
        cleanup: &[],
    },
    Mod {
        id: "death_coords",
        name: "Ölüm koordinatları",
        about: "Oyuncu ölünce öldüğü yerin koordinatları ve boyutu yalnızca ona sohbette yazılır.",
        warning: "",
        resource: false,
        cleanup: &["scoreboard objectives remove spd_deaths", "scoreboard objectives remove spd_x", "scoreboard objectives remove spd_y", "scoreboard objectives remove spd_z"],
    },
    Mod {
        id: "keep_items",
        name: "Eşyalar kaybolmasın",
        about: "Yere düşen eşyalar 5 dakika sonra kaybolmaz; ölünce düşenler de dahil. Tüm sunucu türlerinde çalışır, oyuncuların bir şey kurması gerekmez.",
        warning: "Çiftliklerden düşen eşyalar da kalıcı olur ve birikirse sunucuyu yavaşlatabilir. Kaldırınca yüklü alandaki eşyalar yeniden 5 dakika sayar.",
        resource: false,
        cleanup: &["schedule clear spypaper_items:loop", "execute as @e[type=minecraft:item] run data modify entity @s Age set value 0s"],
    },
    Mod {
        id: "coords_hud",
        name: "Koordinat göstergesi",
        about: "Oyuncu sohbete /trigger spc_koord yazınca koordinatları eylem çubuğunda sürekli görünür; tekrar yazınca kapanır. Her oyuncu kendisi açıp kapatır.",
        warning: "",
        resource: false,
        cleanup: &["scoreboard objectives remove spc_koord", "scoreboard objectives remove spc_on", "scoreboard objectives remove spc_x", "scoreboard objectives remove spc_y", "scoreboard objectives remove spc_z"],
    },
    Mod {
        id: "health_tag",
        name: "İsim altında can",
        about: "Oyuncuların isminin altında kalan canları görünür (PvP ve birlikte oynarken).",
        warning: "",
        resource: false,
        cleanup: &["scoreboard objectives remove sph_health"],
    },
    Mod {
        id: "death_tab",
        name: "Tab listesinde ölüm sayısı",
        about: "Tab tuşuyla açılan oyuncu listesinde her oyuncunun kaç kez öldüğü görünür.",
        warning: "Tab listesinde aynı anda yalnızca bir skor görünür; başka bir eklenti listeyi kullanıyorsa sonra yüklenen geçerli olur.",
        resource: false,
        cleanup: &["scoreboard objectives remove spt_deaths"],
    },
];

pub fn find(id: &str) -> Result<&'static Mod> {
    MODS.iter().find(|m| m.id == id).ok_or_else(|| Error::new("Bilinmeyen mod: {id}").with("id", id))
}

/// `name` yazarken 1.21 öncesinin "functions" klasörü de doldurulur.
struct Pack(Files, &'static str);

impl Pack {
    fn function(&mut self, name: &str, lines: &[String]) {
        for dir in ["function", "functions"] {
            self.0.insert(format!("data/{}/{dir}/{name}.mcfunction", self.1), (lines.join("\n") + "\n").into_bytes());
        }
    }

    fn tag(&mut self, when: &str) {
        for dir in ["function", "functions"] {
            let v = json!({"values": [format!("{}:{when}", self.1)]});
            self.0.insert(format!("data/minecraft/tags/{dir}/{when}.json"), bytes(&v));
        }
    }
}

fn lines<const N: usize>(v: [&str; N]) -> Vec<String> {
    v.map(str::to_owned).into()
}

fn objectives(all: &[(&str, &str)]) -> Vec<String> {
    all.iter().map(|(n, k)| format!("scoreboard objectives add {n} {k}")).collect()
}

/// Oyuncunun konumunu skorlara yazan üç komut.
fn position(prefix: &str, path: &str) -> Vec<String> {
    let one = |(i, axis): (usize, &str)| {
        format!("execute store result score @s {prefix}_{axis} run data get entity @s {path}[{i}]")
    };
    ["x", "y", "z"].into_iter().enumerate().map(one).collect()
}

fn files(id: &str, t: &Translator) -> Files {
    let score = |name: &str, color: &str| json!({"score": {"name": "@s", "objective": name}, "color": color});
    let word = |text: &str, color: &str| json!({"text": text, "color": color});
    let space = || word(" ", "gray");
    let mut p = Pack(Files::new(), "");
    match id {
        "keep_items" => {
            p.1 = "spypaper_items";
            p.tag("load");
            p.function("load", &lines(["schedule function spypaper_items:loop 1s replace"]));
            // Age -32768 oyunun kendi "hiç kaybolmaz" değeridir; eşya 5 dakikada kaybolduğu için 30 saniyede bir yeter
            p.function(
                "loop",
                &lines([
                    "execute as @e[type=minecraft:item] run data modify entity @s Age set value -32768s",
                    "schedule function spypaper_items:loop 30s replace",
                ]),
            );
        }
        "death_coords" => {
            p.1 = "spypaper_death";
            p.tag("load");
            p.tag("tick");
            p.function(
                "load",
                &objectives(&[
                    ("spd_deaths", "deathCount"),
                    ("spd_x", "dummy"),
                    ("spd_y", "dummy"),
                    ("spd_z", "dummy"),
                ]),
            );
            p.function("tick", &lines(["execute as @a[scores={spd_deaths=1..}] run function spypaper_death:report"]));
            let msg = json!([word(&format!("☠ {} ", t.t("Öldüğün yer:")), "red"), score("spd_x", "yellow"), space(), score("spd_y", "yellow"),
                space(), score("spd_z", "yellow"), word(" (", "gray"), {"nbt": "LastDeathLocation.dimension", "entity": "@s", "color": "gray"}, word(")", "gray")]);
            let mut all = position("spd", "LastDeathLocation.pos");
            all.push(format!("tellraw @s {}", msg));
            all.push("scoreboard players set @s spd_deaths 0".into());
            p.function("report", &all);
        }
        "coords_hud" => {
            p.1 = "spypaper_coords";
            p.tag("load");
            p.tag("tick");
            p.function(
                "load",
                &objectives(&[
                    ("spc_koord", "trigger"),
                    ("spc_on", "dummy"),
                    ("spc_x", "dummy"),
                    ("spc_y", "dummy"),
                    ("spc_z", "dummy"),
                ]),
            );
            p.function(
                "tick",
                &lines([
                    "scoreboard players enable @a spc_koord",
                    "execute as @a[scores={spc_koord=1..}] run function spypaper_coords:toggle",
                    "execute as @a[scores={spc_on=1}] run function spypaper_coords:show",
                ]),
            );
            p.function(
                "toggle",
                &lines([
                    "scoreboard players set @s spc_koord 0",
                    "execute if score @s spc_on matches 1 run scoreboard players set @s spc_on 2",
                    "execute unless score @s spc_on matches 1..2 run scoreboard players set @s spc_on 1",
                    "execute if score @s spc_on matches 2 run title @s actionbar \"\"",
                    "execute if score @s spc_on matches 2 run scoreboard players set @s spc_on 0",
                ]),
            );
            let (x, y, z) = (score("spc_x", "white"), score("spc_y", "white"), score("spc_z", "white"));
            let msg = json!([word("XYZ ", "gold"), x, word(" / ", "gray"), y, word(" / ", "gray"), z]);
            let mut all = position("spc", "Pos");
            all.push(format!("title @s actionbar {}", msg));
            p.function("show", &all);
        }
        "health_tag" | "death_tab" => {
            let (ns, name, criterion, slot, sign) = if id == "health_tag" {
                ("spypaper_health", "sph_health", "health", "below_name", word("❤", "red"))
            } else {
                ("spypaper_deathtab", "spt_deaths", "deathCount", "list", word("☠", "gray"))
            };
            p.1 = ns;
            p.tag("load");
            p.function(
                "load",
                &[
                    format!("scoreboard objectives add {name} {criterion} {}", sign),
                    format!("scoreboard objectives setdisplay {slot} {name}"),
                ],
            );
        }
        _ => {}
    }
    p.0
}

fn folder(server: &Path, level: &str, id: &str) -> PathBuf {
    server.join(level).join("datapacks").join(format!("spypaper_mod_{id}"))
}

/// `level` `Properties::level_name`den gelir; klasör dışını gösteremez.
pub fn installed(server: &Path, level: &str, id: &str) -> bool {
    folder(server, level, id).join("pack.mcmeta").is_file()
}

pub fn install(server: &Path, level: &str, mc: &str, id: &str, t: &Translator) -> Result<()> {
    let m = find(id)?;
    if !server.join(level).is_dir() {
        let e = Error::new("Dünya klasörü yok: {name}. Sunucuyu bir kez başlatıp dünyayı oluştur.");
        return Err(e.with("name", level));
    }
    let format =
        if Format::or_newest(mc).supported() { data_format(if mc.is_empty() { "99" } else { mc }) } else { 15 };
    let mut all = files(id, t);
    all.insert("pack.mcmeta".into(), bytes(&mcmeta(&format!("Spypaper: {}", t.t(m.name)), format)));
    write_folder(&folder(server, level, id), &all)
}

pub fn remove(server: &Path, level: &str, id: &str) -> Result<()> {
    let dir = folder(server, level, find(id)?.id);
    if dir.is_dir() {
        fs::remove_dir_all(dir).map_err(fail)?;
    }
    Ok(())
}

/// Kurulu kaynak paketi modlarının dosyaları. `ids`: `spymods_rp` ayarı.
pub fn resource_files(ids: &Value) -> Files {
    let has = |id: &str| ids.as_array().is_some_and(|a| a.iter().any(|x| x == id));
    if has("flat_bars") {
        flat_bars()
    } else {
        Files::new()
    }
}

// ------------------------------------------------------------------ düz barlar
fn shade(c: [u8; 4], k: f64) -> [u8; 4] {
    let one = |v: u8| (f64::from(v) * k).clamp(0.0, 255.0) as u8;
    [one(c[0]), one(c[1]), one(c[2]), c[3]]
}

/// Oyun bu 9 piksellik simgeleri 8 piksel arayla çizer; parçalar üst üste binip kesintisiz bar olur.
fn segment(fill: Option<[u8; 4]>, cols: Range<u32>) -> Vec<u8> {
    let mut i = Image::new(9, 9);
    for (x, y) in cols.flat_map(|x| (1..8).map(move |y| (x, y))) {
        let c = match (fill, y) {
            (None, 1 | 7) => Some([16, 16, 16, 255]),
            (None, _) => Some([48, 48, 48, 255]),
            (Some(_), 1 | 7) => None,
            (Some(c), 2) => Some(shade(c, 1.35)),
            (Some(c), 6) => Some(shade(c, 0.7)),
            (Some(c), _) => Some(c),
        };
        if let Some(c) = c {
            i.set(x, y, c);
        }
    }
    i.png()
}

fn flat_bars() -> Files {
    const LEFT: Range<u32> = 0..5;
    const RIGHT: Range<u32> = 4..9;
    let mut out = Files::new();
    let mut put =
        |n: String, d: Vec<u8>| drop(out.insert(format!("assets/minecraft/textures/gui/sprites/hud/{n}.png"), d));
    let hex = |c: &str| color(c).unwrap_or_default();
    let (empty, full) = (|| segment(None, 0..9), |c: &str| segment(Some(hex(c)), 0..9));
    let hearts = [
        ("", "#D8343A"),
        ("poisoned_", "#7FA028"),
        ("withered_", "#3C3C3C"),
        ("absorbing_", "#E8C23A"),
        ("frozen_", "#6CB8EC"),
    ];
    for (blink, k) in [("", 1.0), ("_blinking", 1.25)] {
        for hard in ["", "_hardcore"] {
            put(format!("heart/container{hard}{blink}"), empty());
        }
        for (prefix, c) in hearts {
            for hard in ["", "hardcore_"] {
                put(format!("heart/{prefix}{hard}full{blink}"), segment(Some(shade(hex(c), k)), 0..9));
                put(format!("heart/{prefix}{hard}half{blink}"), segment(Some(shade(hex(c), k)), LEFT));
            }
        }
    }
    put("heart/vehicle_container".into(), empty());
    put("heart/vehicle_full".into(), full("#E08A3C"));
    put("heart/vehicle_half".into(), segment(Some(hex("#E08A3C")), LEFT));
    for (suffix, c) in [("", "#C87A2A"), ("_hunger", "#6E8E2C")] {
        put(format!("food_empty{suffix}"), empty());
        put(format!("food_full{suffix}"), full(c));
        put(format!("food_half{suffix}"), segment(Some(hex(c)), RIGHT)); // açlık sağdan sola dolar
    }
    put("armor_empty".into(), empty());
    put("armor_full".into(), full("#AEBCCB"));
    put("armor_half".into(), segment(Some(hex("#AEBCCB")), LEFT));
    put("air".into(), full("#4A9BE8"));
    put("air_bursting".into(), full("#9ACCF4"));
    put("air_empty".into(), empty());
    out
}
