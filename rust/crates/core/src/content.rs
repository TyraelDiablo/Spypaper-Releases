//! İçerik Editörü (core/content.py): mod gerektirmeden veri paketi ve kaynak paketiyle oyuna tablo, müzik diski,
//! alet/silah, yiyecek ve HUD görseli ekler (Minecraft 1.21+). Kaynak dosyalar `<sunucu>/spypaper_content/`dedir.
//!
//! Sürüm farkları: 1.21.2'de öznitelik adlarından "generic." kalktı, tarifte anahtar düz metin oldu, "consumable" geldi;
//! 1.21.4'te item_model; 1.21.5'te bileşen biçimleri sadeleşti.
use crate::error::{Error, Result};
use crate::height::data_format;
use crate::image::Image;
use crate::packhost::PACK;
use crate::settings::{truthy, whole};
use crate::util::write_atomic;
use crate::{bedrock_content, voxel};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use zip::{write::SimpleFileOptions, ZipWriter};

/// (anahtar, ad); "block" yalnızca Bedrock'ta, "painting", "disc" ve "hud" yalnızca Java'da var.
pub const TYPES: [(&str, &str); 6] = [
    ("painting", "Tablo"),
    ("disc", "Müzik Diski"),
    ("tool", "Alet / Silah"),
    ("food", "Yiyecek"),
    ("hud", "HUD"),
    ("block", "Blok"),
];
pub const BEDROCK_TYPES: [&str; 3] = ["tool", "food", "block"];
/// Oyunun HUD görselleri: (gui/sprites/hud/ altındaki ad, görünen ad, genişlik, yükseklik)
pub const HUD: [(&str, &str, u32, u32); 28] = [
    ("heart/full", "Kalp (dolu)", 9, 9),
    ("heart/half", "Kalp (yarım)", 9, 9),
    ("heart/container", "Kalp (boş çerçeve)", 9, 9),
    ("heart/hardcore_full", "Hardcore kalp (dolu)", 9, 9),
    ("heart/hardcore_half", "Hardcore kalp (yarım)", 9, 9),
    ("heart/poisoned_full", "Zehirli kalp (dolu)", 9, 9),
    ("heart/poisoned_half", "Zehirli kalp (yarım)", 9, 9),
    ("heart/withered_full", "Solmuş kalp (dolu)", 9, 9),
    ("heart/withered_half", "Solmuş kalp (yarım)", 9, 9),
    ("heart/absorbing_full", "Emilim kalbi (dolu)", 9, 9),
    ("heart/absorbing_half", "Emilim kalbi (yarım)", 9, 9),
    ("heart/frozen_full", "Donmuş kalp (dolu)", 9, 9),
    ("heart/frozen_half", "Donmuş kalp (yarım)", 9, 9),
    ("food_full", "Açlık (dolu)", 9, 9),
    ("food_half", "Açlık (yarım)", 9, 9),
    ("food_empty", "Açlık (boş)", 9, 9),
    ("armor_full", "Zırh (dolu)", 9, 9),
    ("armor_half", "Zırh (yarım)", 9, 9),
    ("armor_empty", "Zırh (boş)", 9, 9),
    ("air", "Hava baloncuğu", 9, 9),
    ("air_bursting", "Hava baloncuğu (patlayan)", 9, 9),
    ("hotbar", "Hotbar", 182, 22),
    ("hotbar_selection", "Hotbar seçimi", 24, 23),
    ("hotbar_offhand_left", "İkinci el yuvası (sol)", 29, 24),
    ("hotbar_offhand_right", "İkinci el yuvası (sağ)", 29, 24),
    ("crosshair", "Nişangah", 15, 15),
    ("experience_bar_background", "XP çubuğu (arka plan)", 182, 5),
    ("experience_bar_progress", "XP çubuğu (dolu kısım)", 182, 5),
];
/// Blok yüzlerinin yan yana PNG'deki sırası.
pub const FACES: [&str; 6] = ["up", "down", "north", "south", "east", "west"];
const DATAPACK: &str = "spypaper_content";

pub(crate) fn fail(e: impl std::fmt::Display) -> Error {
    Error::new("İşlem başarısız: {e}").with("e", e)
}

/// Sunucu sürümünün biçimleri.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Format(u32, u32, u32);

impl Format {
    pub fn of(mc: &str) -> Self {
        let mut p = mc.split('.').map(|x| x.parse().unwrap_or(0));
        Self(p.next().unwrap_or(0), p.next().unwrap_or(0), p.next().unwrap_or(0))
    }

    /// Sürüm bilinmiyorsa en yenisi sayılır.
    pub fn or_newest(mc: &str) -> Self {
        Self::of(if mc.is_empty() { "99" } else { mc })
    }

    pub fn supported(self) -> bool {
        self >= Self(1, 21, 0)
    }

    fn v2(self) -> bool {
        self >= Self(1, 21, 2)
    }

    fn v4(self) -> bool {
        self >= Self(1, 21, 4)
    }

    fn v5(self) -> bool {
        self >= Self(1, 21, 5)
    }

    fn resource(self) -> u32 {
        match self {
            v if v.v5() => 55,
            v if v.v4() => 46,
            v if v.v2() => 42,
            _ => 34,
        }
    }

    fn text(self) -> String {
        format!("{}.{}.{}", self.0, self.1, self.2)
    }
}

/// Kayıtlı içerik. Biçim Python sürümüyle aynıdır (`config.json` → `content`).
#[derive(Clone, Copy)]
pub(crate) struct Item<'a>(pub &'a Value);

impl<'a> Item<'a> {
    pub fn text(self, key: &str) -> &'a str {
        self.0[key].as_str().unwrap_or("").trim()
    }

    pub fn num(self, key: &str, normal: f64) -> f64 {
        match &self.0[key] {
            Value::String(s) => s.trim().parse().unwrap_or(normal),
            v => v.as_f64().unwrap_or(normal),
        }
    }

    pub fn int(self, key: &str, normal: i64) -> i64 {
        whole(&self.0[key]).unwrap_or(normal)
    }

    pub fn on(self, key: &str) -> bool {
        truthy(&self.0[key])
    }

    pub fn recipe(self) -> Option<&'a Value> {
        Some(&self.0["recipe"]).filter(|r| truthy(&r["enabled"]))
    }

    pub fn grid(self) -> [&'a str; 9] {
        std::array::from_fn(|i| self.0["recipe"]["grid"][i].as_str().unwrap_or("").trim())
    }

    /// İçerik klasöründeki dosyası. Ad klasör dışını gösteremez.
    pub fn file(self, server: &Path, key: &str) -> Option<PathBuf> {
        let n = self.text(key);
        let ok = !n.is_empty() && !n.starts_with('.') && !n.contains(['/', '\\', ':']);
        ok.then(|| folder(server).join(n))
    }
}

pub fn folder(server: &Path) -> PathBuf {
    server.join("spypaper_content")
}

/// İçeriğin `key` alanındaki dosya (`image`, `texture`, `faces`, `voxels`, `sound`).
pub fn file(c: &Value, server: &Path, key: &str) -> Option<PathBuf> {
    Item(c).file(server, key)
}

pub fn valid_id(id: &str) -> bool {
    (1..=32).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

fn valid_item(id: &str) -> bool {
    let id = id.strip_prefix("minecraft:").unwrap_or(id);
    (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

pub(crate) fn mc(item: &str) -> String {
    let i = item.trim().to_lowercase();
    if i.contains(':') {
        i
    } else {
        format!("minecraft:{i}")
    }
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// Kaydedilebilir mi? `bedrock`: Bedrock'ta doku zorunludur, Java'ya özgü türler yoktur.
pub fn validate(v: &Value, mc: &str, bedrock: bool) -> Result<()> {
    let (c, kind) = (Item(v), Item(v).text("type"));
    if !TYPES.iter().any(|t| t.0 == kind) {
        return Err(Error::new("Bilinmeyen içerik türü."));
    }
    if !valid_id(c.text("id")) {
        return Err(Error::new("Kimlik yalnızca küçük harf, rakam ve _ içerebilir (en fazla 32)."));
    }
    if c.text("name").is_empty() {
        return Err(Error::new("Bir ad yaz."));
    }
    if bedrock && !BEDROCK_TYPES.contains(&kind) {
        return Err(Error::new("Bu içerik türü Bedrock'ta yok."));
    }
    match kind {
        "painting" if c.text("image").is_empty() => return Err(Error::new("Tablo için resim seç.")),
        "painting" if !["width", "height"].iter().all(|k| (1..=16).contains(&c.int(k, 0))) => {
            return Err(Error::new("Tablo boyutu 1-16 blok olmalı."));
        }
        "disc" if c.text("sound").is_empty() => {
            return Err(Error::new("Disk için müzik ekle (Newgrounds ID ya da ses dosyası)."));
        }
        "disc" if !c.on("rights_ok") => {
            return Err(Error::new(
                "Bu diskin dağıtma onayı işaretlenmemiş. Ses dosyasını kullanma ve dağıtma hakkın olduğunu onayla.",
            ));
        }
        "hud" if !HUD.iter().any(|h| h.0 == c.text("sprite")) => {
            return Err(Error::new("Değiştirilecek HUD parçasını seç."));
        }
        "hud" if c.text("image").is_empty() => return Err(Error::new("HUD parçası için resim seç.")),
        "tool" | "food" if !bedrock && !valid_item(c.text("base")) => return Err(Error::new("Geçersiz temel eşya.")),
        "food" if !bedrock && !Format::or_newest(mc).v2() => {
            return Err(Error::new("Yiyecekler için sunucu en az Minecraft {v} olmalı.").with("v", "1.21.2"));
        }
        _ => {}
    }
    if c.recipe().is_some() {
        if c.grid().iter().all(|g| g.is_empty()) {
            return Err(Error::new("Tarifte en az bir eşya olmalı."));
        }
        if let Some(bad) = c.grid().iter().find(|g| !g.is_empty() && !valid_item(g)) {
            return Err(Error::new("Tarifte geçersiz eşya: {item}").with("item", bad));
        }
    }
    Ok(())
}

// ------------------------------------------------------------------ bileşenler
fn text(s: &str, color: &str) -> Value {
    let mut v = json!({"text": s, "italic": false});
    if !color.is_empty() {
        v["color"] = color.into();
    }
    v
}

pub(crate) fn base_item(c: Item) -> String {
    match c.text("type") {
        "painting" => "minecraft:painting".into(),
        "disc" => mc(Some(c.text("base")).filter(|b| !b.is_empty()).unwrap_or("music_disc_13")),
        _ => mc(c.text("base")),
    }
}

fn components(c: Item, f: Format) -> Map<String, Value> {
    let (kind, own) = (c.text("type"), format!("spypaper:{}", c.text("id")));
    let mut out = Map::new();
    let mut put = |k: &str, v: Value| drop(out.insert(format!("minecraft:{k}"), v));
    let name = if matches!(kind, "painting" | "disc") { "item_name" } else { "custom_name" };
    put(name, text(c.text("name"), c.text("color")));
    let lore: Vec<Value> = c.0["lore"]
        .as_str()
        .unwrap_or("")
        .lines()
        .filter(|l| !l.trim().is_empty())
        .take(8)
        .map(|l| text(l, "gray"))
        .collect();
    if !lore.is_empty() {
        put("lore", lore.into());
    }
    match kind {
        "painting" if f.v5() => put("painting/variant", own.clone().into()),
        "painting" => put("entity_data", json!({"id": "minecraft:painting", "variant": own})),
        "disc" => put("jukebox_playable", if f.v5() { own.clone().into() } else { json!({"song": own}) }),
        "tool" => {
            let attribute = |new: &str, old: &str| format!("minecraft:{}{new}", if f.v2() { "" } else { old });
            let one = |kind: String, id: String, amount: f64| json!({"type": kind, "id": id, "amount": amount, "operation": "add_value", "slot": "mainhand"});
            let (damage, speed) = (round2(c.num("damage", 7.0) - 1.0), round2(c.num("speed", 1.6) - 4.0));
            let mut mods = vec![
                one(attribute("attack_damage", "generic."), "minecraft:base_attack_damage".into(), damage),
                one(attribute("attack_speed", "generic."), "minecraft:base_attack_speed".into(), speed),
            ];
            let mining = c.num("mining", 0.0);
            if mining > 0.0 {
                mods.push(one(attribute("mining_efficiency", "player."), format!("{own}_mining"), mining));
            }
            put("attribute_modifiers", if f.v5() { mods.into() } else { json!({"modifiers": mods}) });
            if c.on("unbreakable") {
                put("unbreakable", json!({}));
            } else if c.int("durability", 0) > 0 {
                put("max_damage", c.int("durability", 0).into());
            }
            let all = c.0["enchants"].as_array().into_iter().flatten();
            let ench: Map<String, Value> = all
                .filter_map(|e| Some((e[0].as_str().filter(|n| !n.is_empty())?, whole(&e[1]).filter(|l| *l > 0)?)))
                .map(|(n, l)| (mc(n), l.min(255).into()))
                .collect();
            if !ench.is_empty() {
                put("enchantments", if f.v5() { ench.into() } else { json!({"levels": ench}) });
            }
            if c.on("glint") {
                put("enchantment_glint_override", true.into());
            }
        }
        "food" => {
            put(
                "food",
                json!({"nutrition": c.int("nutrition", 4), "saturation": c.num("saturation", 2.4), "can_always_eat": c.on("always_eat")}),
            );
            let all = c.0["effects"].as_array().into_iter().flatten();
            let effects: Vec<Value> = all
                .filter_map(|e| {
                    Some((e[0].as_str().filter(|n| !n.is_empty())?, whole(&e[1]).filter(|s| *s > 0)?, whole(&e[2])?))
                })
                .map(|(n, sec, amp)| json!({"id": mc(n), "duration": sec * 20, "amplifier": amp.max(0)}))
                .collect();
            let mut eat = json!({"consume_seconds": c.num("seconds", 1.6)});
            if !effects.is_empty() {
                eat["on_consume_effects"] = json!([{"type": "minecraft:apply_effects", "effects": effects}]);
            }
            put("consumable", eat);
        }
        _ => {}
    }
    if has_model(c, f) {
        put("item_model", own.into());
    }
    out
}

fn has_model(c: Item, f: Format) -> bool {
    !c.text("texture").is_empty() && matches!(c.text("type"), "tool" | "food" | "disc") && f.v4()
}

/// Tarif ızgarası: boş kenarlar kırpılmış satırlar ve (harf, eşya) listesi.
pub(crate) fn pattern<'a>(c: Item<'a>) -> (Vec<String>, Vec<(char, &'a str)>) {
    let g = c.grid();
    let full = |v: &[usize]| v.iter().any(|i| !g[*i].is_empty());
    let rows: Vec<usize> = (0..3).filter(|r| full(&[r * 3, r * 3 + 1, r * 3 + 2])).collect();
    let cols: Vec<usize> = (0..3).filter(|c| full(&[*c, c + 3, c + 6])).collect();
    // ortadaki boş satır ya da sütun tarifin parçasıdır, yalnızca kenarlar kırpılır
    let span = |v: &[usize]| v.first().copied().unwrap_or(0)..v.last().map_or(0, |x| x + 1);
    let mut key: Vec<(char, &str)> = Vec::new();
    let mut out = Vec::new();
    for r in span(&rows) {
        let mut line = String::new();
        for col in span(&cols) {
            let i = g[r * 3 + col];
            let ch = match key.iter().find(|k| k.1 == i) {
                _ if i.is_empty() => ' ',
                Some(k) => k.0,
                None => {
                    let ch = (b'A' + key.len() as u8) as char;
                    key.push((ch, i));
                    ch
                }
            };
            line.push(ch);
        }
        out.push(line);
    }
    (out, key)
}

fn recipe(c: Item, f: Format) -> Value {
    let (rows, key) = pattern(c);
    let one = |(ch, i): (char, &str)| (ch.to_string(), if f.v2() { mc(i).into() } else { json!({"item": mc(i)}) });
    let count = whole(&c.0["recipe"]["count"]).unwrap_or(1).clamp(1, 64);
    json!({
        "type": "minecraft:crafting_shaped", "category": if c.text("type") == "tool" { "equipment" } else { "misc" },
        "pattern": rows, "key": key.into_iter().map(one).collect::<Map<_, _>>(),
        "result": {"id": base_item(c), "count": count, "components": components(c, f)},
    })
}

/// JSON değerinin komutlardaki (SNBT) biçimi.
fn snbt(v: &Value) -> String {
    let quoted = |s: &str| format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""));
    let bare = |k: &str| !k.is_empty() && k.bytes().all(|b| b.is_ascii_alphanumeric() || b"._+-".contains(&b));
    match v {
        Value::String(s) => quoted(s),
        Value::Array(a) => format!("[{}]", a.iter().map(snbt).collect::<Vec<_>>().join(",")),
        Value::Object(o) => {
            let one =
                |(k, v): (&String, &Value)| format!("{}:{}", if bare(k) { k.clone() } else { quoted(k) }, snbt(v));
            format!("{{{}}}", o.iter().map(one).collect::<Vec<_>>().join(","))
        }
        v => v.to_string(),
    }
}

/// Bileşenler komutun içinde verilir: ganimet tablosundaki `set_components` bazı sunucularda (Paper 26.x) uygulanmıyor.
pub fn give_command(player: &str, v: &Value, mc: &str) -> String {
    let (c, f) = (Item(v), Format::or_newest(mc));
    let one = |(k, v): (String, Value)| {
        // 1.21.5'ten önce metinler JSON yazısı olarak verilir
        let v = match k.as_str() {
            "minecraft:item_name" | "minecraft:custom_name" if !f.v5() => v.to_string().into(),
            "minecraft:lore" if !f.v5() => {
                v.as_array().into_iter().flatten().map(|l| Value::from(l.to_string())).collect()
            }
            _ => v,
        };
        format!("{k}={}", snbt(&v))
    };
    let parts: Vec<String> = components(c, f).into_iter().map(one).collect();
    format!("give {player} {}[{}]", base_item(c), parts.join(","))
}

// ------------------------------------------------------------------ paketler
/// Doğru pack_format sürüme göre değişir; geniş aralık verilir ki sonraki sürümler de kabul etsin.
pub(crate) fn mcmeta(text: &str, format: u32) -> Value {
    json!({"pack": {"description": text, "pack_format": format, "supported_formats": [format, 1000], "min_format": format, "max_format": 1000}})
}

pub type Files = BTreeMap<String, Vec<u8>>;

pub(crate) fn bytes(v: &Value) -> Vec<u8> {
    serde_json::to_vec_pretty(v).unwrap_or_default()
}

pub(crate) fn read_file(c: Item, server: &Path, key: &str) -> Result<Vec<u8>> {
    let missing = || Error::new("Dosya bulunamadı: {path}").with("path", c.text(key));
    fs::read(c.file(server, key).ok_or_else(missing)?).map_err(|_| missing())
}

/// Yan yana altı yüzün olduğu PNG.
pub(crate) fn faces(c: Item, server: &Path) -> Option<[Image; 6]> {
    let all = Image::read(&fs::read(c.file(server, "faces")?).ok()?).filter(|i| i.width >= 96 && i.height >= 16)?;
    Some(std::array::from_fn(|n| all.cut(n as u32 * 16, 0, 16, 16)))
}

/// Veri paketi klasörü ve (gerekiyorsa) kaynak paketi yeniden yazılır. `extra`: kaynak paketine girecek başka dosyalar.
/// Kaynak paketi üretildiyse `true`.
pub fn build(server: &Path, level: &str, mc_version: &str, items: &[Value], extra: Files) -> Result<bool> {
    let f = Format::of(mc_version);
    if !f.supported() {
        return Err(Error::new("İçerik editörü için sunucu en az Minecraft {v} olmalı.").with("v", "1.21"));
    }
    let items: Vec<Item> = items.iter().map(Item).filter(|c| c.text("type") != "block").collect();
    for c in &items {
        validate(c.0, mc_version, false)?;
    }
    let (mut data, mut rp, mut sounds, mut paintings) = (Files::new(), extra, Map::new(), Vec::new());
    data.insert("pack.mcmeta".into(), bytes(&mcmeta("Spypaper içerikleri", data_format(&f.text()))));
    for &c in &items {
        let (id, kind) = (c.text("id"), c.text("type"));
        let own = format!("spypaper:{id}");
        if kind == "hud" {
            let to = format!("assets/minecraft/textures/gui/sprites/hud/{}.png", c.text("sprite"));
            rp.insert(to, read_file(c, server, "image")?);
            continue;
        }
        let mut put = |kind: &str, v: Value| drop(data.insert(format!("data/spypaper/{kind}/{id}.json"), bytes(&v)));
        put(
            "loot_table",
            json!({"pools": [{"rolls": 1, "entries": [{"type": "minecraft:item", "name": base_item(c), "functions": [
            {"function": "minecraft:set_components", "components": components(c, f)}]}]}]}),
        );
        if c.recipe().is_some() {
            put("recipe", recipe(c, f));
        }
        match kind {
            "painting" => {
                let author = Some(c.text("author")).filter(|a| !a.is_empty()).unwrap_or("Spypaper");
                put(
                    "painting_variant",
                    json!({"asset_id": own, "width": c.int("width", 1), "height": c.int("height", 1),
                    "title": text(c.text("name"), "yellow"), "author": text(author, "gray")}),
                );
                rp.insert(format!("assets/spypaper/textures/painting/{id}.png"), read_file(c, server, "image")?);
                paintings.push(own.clone());
            }
            "disc" => {
                let (artist, name) = (c.text("artist"), c.text("name"));
                let title = if artist.is_empty() { name.to_owned() } else { format!("{artist} - {name}") };
                put(
                    "jukebox_song",
                    json!({"sound_event": {"sound_id": format!("spypaper:music_disc.{id}")}, "description": text(&title, ""),
                    "length_in_seconds": c.num("length", 60.0).max(1.0), "comparator_output": c.int("comparator", 1).clamp(1, 15)}),
                );
                let file = format!("spypaper:records/{id}");
                sounds.insert(format!("music_disc.{id}"), json!({"sounds": [{"name": file, "stream": true}]}));
                rp.insert(format!("assets/spypaper/sounds/records/{id}.ogg"), read_file(c, server, "sound")?);
            }
            _ => {}
        }
        if has_model(c, f) {
            item_model(c, server, &mut rp)?;
        }
    }
    if !paintings.is_empty() {
        let tag = json!({"replace": false, "values": paintings});
        data.insert("data/minecraft/tags/painting_variant/placeable.json".into(), bytes(&tag));
    }
    write_folder(&server.join(level).join("datapacks").join(DATAPACK), &data)?;
    // Geyser varsa Bedrock oyuncuları için ayrı paket ve eşleme
    bedrock_content::build(server, &items, f.v4())?;
    let zip = server.join(PACK);
    if rp.is_empty() {
        let _ = fs::remove_file(&zip);
        return Ok(false);
    }
    if !sounds.is_empty() {
        rp.insert("assets/spypaper/sounds.json".into(), bytes(&sounds.into()));
    }
    rp.insert("pack.mcmeta".into(), bytes(&mcmeta("Spypaper içerikleri", f.resource())));
    write_atomic(&zip, &zipped(&rp)?).map_err(fail)?;
    Ok(true)
}

/// Eşyanın dokusu ve modeli: voksel, yüzleri ayrı küp, tek dokulu küp ya da düz resim.
fn item_model(c: Item, server: &Path, rp: &mut Files) -> Result<()> {
    let id = c.text("id");
    let (own, png) = (format!("spypaper:item/{id}"), |n: &str| format!("assets/spypaper/textures/item/{n}.png"));
    let mut picture = read_file(c, server, "texture")?;
    let voxels =
        c.file(server, "voxels").filter(|_| c.text("model") == "voxel").and_then(|p| fs::read_to_string(p).ok());
    let six = (c.text("model") == "cube").then(|| faces(c, server)).flatten();
    let model = if let Some(t) = voxels {
        let (model, palette) = voxel::model(&voxel::read(&t), &own);
        picture = palette;
        model
    } else if let Some(six) = six {
        let mut all = Map::new();
        for (name, image) in FACES.iter().zip(&six) {
            rp.insert(png(&format!("{id}_{name}")), image.png());
            all.insert((*name).to_owned(), format!("{own}_{name}").into());
        }
        all.insert("particle".into(), format!("{own}_north").into());
        json!({"parent": "minecraft:block/cube", "textures": all})
    } else if c.text("model") == "cube" {
        json!({"parent": "minecraft:block/cube_all", "textures": {"all": own}})
    } else {
        let parent = if c.text("type") == "tool" { "handheld" } else { "generated" };
        json!({"parent": format!("minecraft:item/{parent}"), "textures": {"layer0": own}})
    };
    rp.insert(png(id), picture);
    rp.insert(format!("assets/spypaper/models/item/{id}.json"), bytes(&model));
    let item = json!({"model": {"type": "minecraft:model", "model": own}});
    rp.insert(format!("assets/spypaper/items/{id}.json"), bytes(&item));
    Ok(())
}

pub(crate) fn zipped(files: &Files) -> Result<Vec<u8>> {
    let mut z = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, data) in files {
        z.start_file(name.as_str(), SimpleFileOptions::default()).map_err(fail)?;
        z.write_all(data).map_err(fail)?;
    }
    Ok(z.finish().map_err(fail)?.into_inner())
}

/// Klasörün bütün içeriğini değiştirir; yarıda kalırsa eskisi durur.
pub(crate) fn write_folder(to: &Path, files: &Files) -> Result<()> {
    let tmp = to.with_extension("part");
    let _ = fs::remove_dir_all(&tmp);
    for (name, data) in files {
        let p = tmp.join(name);
        fs::create_dir_all(p.parent().unwrap_or(&tmp)).map_err(fail)?;
        fs::write(p, data).map_err(fail)?;
    }
    if to.is_dir() {
        fs::remove_dir_all(to).map_err(fail)?;
    }
    fs::rename(&tmp, to).map_err(fail)
}
