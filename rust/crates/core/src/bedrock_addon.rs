//! İçerik Editörü → Bedrock Dedicated Server (core/bedrock_addon.py): kendi eşyaların ve bloklarınla bir add-on.
//! `behavior_packs/spypaper_content` ve `resource_packs/spypaper_content` yazılır ve dünyada açılır.
use crate::bedrock_content::version;
use crate::bedrock_packs::{self, Pack};
use crate::content::{bytes, faces, mc, pattern, read_file, validate, write_folder, Files, Item, FACES};
use crate::error::Result;
use crate::packhost::uuid5;
use crate::settings::whole;
use serde_json::{json, Map, Value};
use std::fs;
use std::path::Path;

const NAME: &str = "spypaper_content";
const FORMAT: &str = "1.21.60";

fn item_json(c: Item) -> Value {
    let (id, mut m) = (c.text("id"), Map::new());
    let mut put = |k: &str, v: Value| drop(m.insert(format!("minecraft:{k}"), v));
    put("icon", json!({"textures": {"default": format!("spypaper_{id}")}}));
    put("display_name", json!({"value": c.text("name")}));
    let tool = c.text("type") == "tool";
    if tool {
        put("max_stack_size", 1.into());
        put("hand_equipped", true.into());
        put("damage", (c.num("damage", 7.0).round().max(0.0) as i64).into());
        let durability = c.int("durability", 0);
        if !c.on("unbreakable") && durability > 0 {
            put("durability", json!({"max_durability": durability}));
        }
        if c.on("glint") {
            put("glint", true.into());
        }
        put("enchantable", json!({"slot": "sword", "value": 10}));
        let mining = c.num("mining", 0.0);
        if mining > 0.0 {
            let tags = "query.any_tag('stone', 'metal', 'wood', 'dirt', 'sand', 'gravel', 'plant', 'grass')";
            let speed = ((mining + 1.0).round() as i64).max(1);
            put(
                "digger",
                json!({"use_efficiency": true, "destroy_speeds": [{"block": {"tags": tags}, "speed": speed}]}),
            );
        }
    } else {
        let (food, full) = (c.int("nutrition", 4), c.num("saturation", 2.4));
        let k = if food > 0 { (full / (2.0 * food as f64) * 1000.0).round() / 1000.0 } else { 0.0 };
        put("food", json!({"nutrition": food, "saturation_modifier": k, "can_always_eat": c.on("always_eat")}));
        put("use_animation", "eat".into());
        put("use_modifiers", json!({"use_duration": c.num("seconds", 1.6), "movement_modifier": 0.35}));
    }
    let group = if tool { "equipment" } else { "nature" };
    json!({"format_version": FORMAT, "minecraft:item": {
        "description": {"identifier": format!("spypaper:{id}"), "menu_category": {"category": group}}, "components": m}})
}

fn block_json(c: Item, six: bool) -> Value {
    let id = c.text("id");
    let side = |name: String| json!({"texture": name, "render_method": "alpha_test"});
    let mut mats = json!({"*": side(if six { format!("spypaper_{id}_north") } else { format!("spypaper_{id}") })});
    for f in FACES.iter().filter(|_| six) {
        mats[*f] = side(format!("spypaper_{id}_{f}"));
    }
    let hard = c.num("hardness", 1.5).max(0.0);
    let mut comps = json!({
        "minecraft:display_name": c.text("name"),
        "minecraft:destructible_by_mining": {"seconds_to_destroy": hard},
        "minecraft:destructible_by_explosion": {"explosion_resistance": hard * 3.0},
        "minecraft:geometry": "minecraft:geometry.full_block", // 1.21.80'den beri material_instances ile birlikte şart
        "minecraft:material_instances": mats,
    });
    let light = c.int("light", 0).clamp(0, 15);
    if light > 0 {
        comps["minecraft:light_emission"] = light.into();
    }
    json!({"format_version": FORMAT, "minecraft:block": {
        "description": {"identifier": format!("spypaper:{id}"), "menu_category": {"category": "construction"}}, "components": comps}})
}

fn recipe_json(c: Item) -> Value {
    let (rows, key) = pattern(c);
    let key: Map<String, Value> = key.into_iter().map(|(ch, i)| (ch.to_string(), json!({"item": mc(i)}))).collect();
    let count = whole(&c.0["recipe"]["count"]).unwrap_or(1).clamp(1, 64);
    json!({"format_version": "1.20.10", "minecraft:recipe_shaped": {
        "description": {"identifier": format!("spypaper:{}_recipe", c.text("id"))}, "tags": ["crafting_table"],
        "pattern": rows, "key": key, "result": {"item": format!("spypaper:{}", c.text("id")), "count": count}}})
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Built {
    pub count: usize,
    /// Bedrock'ta olmayan ya da dokusuz içerikler.
    pub skipped: Vec<String>,
    /// (ad, hiç boyanmamış yüz sayısı, yarım boyalı yüz sayısı)
    pub faces: Vec<(String, usize, usize)>,
}

/// Kapalı sunucuda da açıkta da yazılabilir; değişiklik yeniden başlayınca gelir.
pub fn build(server: &Path, items: &[Value]) -> Result<Built> {
    let (mut out, mut ok) = (Built::default(), Vec::new());
    for v in items {
        if validate(v, "", true).is_ok() && !Item(v).text("texture").is_empty() {
            ok.push(Item(v));
        } else {
            out.skipped.push(Item(v).text("name").to_owned());
        }
    }
    let id = |k: &str| uuid5(&format!("spypaper-bedrock:{}:{k}", server.display()));
    let (bp, rp) = (server.join("behavior_packs").join(NAME), server.join("resource_packs").join(NAME));
    let ver = version();
    let packs = [Pack::own("behavior", id("bp"), ver), Pack::own("resource", id("rp"), ver)];
    if ok.is_empty() {
        for (p, dir) in packs.iter().zip([&bp, &rp]) {
            bedrock_packs::set_enabled(server, p, false)?;
            let _ = fs::remove_dir_all(dir);
        }
        return Ok(out);
    }
    let (mut b, mut r, mut item_tex, mut block_tex) = (Files::new(), Files::new(), Map::new(), Map::new());
    for &c in &ok {
        let (i, main) = (c.text("id"), read_file(c, server, "texture")?);
        if c.text("type") == "block" {
            let six = faces(c, server);
            let (mut empty, mut part) = (0, 0);
            let sides: Vec<(String, Vec<u8>)> = match &six {
                Some(six) => FACES
                    .iter()
                    .zip(six)
                    .map(|(f, image)| {
                        let painted = image.rgba.chunks_exact(4).filter(|p| p[3] > 0).count();
                        empty += usize::from(painted == 0);
                        part += usize::from(painted > 0 && painted < 256);
                        // hiç boyanmamış yüz oyunda görünmez olurdu: ana doku konur
                        (format!("{i}_{f}"), if painted == 0 { main.clone() } else { image.png() })
                    })
                    .collect(),
                None => vec![(i.to_owned(), main)],
            };
            if empty + part > 0 {
                out.faces.push((c.text("name").to_owned(), empty, part));
            }
            for (name, data) in sides {
                block_tex.insert(
                    format!("spypaper_{name}"),
                    json!({"textures": format!("textures/spypaper/blocks/{name}")}),
                );
                r.insert(format!("textures/spypaper/blocks/{name}.png"), data);
            }
            b.insert(format!("blocks/{i}.json"), bytes(&block_json(c, six.is_some())));
        } else {
            r.insert(format!("textures/spypaper/items/{i}.png"), main);
            item_tex.insert(format!("spypaper_{i}"), json!({"textures": format!("textures/spypaper/items/{i}")}));
            b.insert(format!("items/{i}.json"), bytes(&item_json(c)));
        }
        if c.recipe().is_some() {
            b.insert(format!("recipes/{i}.json"), bytes(&recipe_json(c)));
        }
    }
    if !item_tex.is_empty() {
        let v = json!({"resource_pack_name": "spypaper", "texture_name": "atlas.items", "texture_data": item_tex});
        r.insert("textures/item_texture.json".into(), bytes(&v));
    }
    if !block_tex.is_empty() {
        let v = json!({"resource_pack_name": "spypaper", "texture_name": "atlas.terrain", "padding": 8, "num_mip_levels": 4, "texture_data": block_tex});
        r.insert("textures/terrain_texture.json".into(), bytes(&v));
    }
    let manifest = |text: &str, uuid: &str, module: &str, kind: &str| {
        json!({"format_version": 2,
            "header": {"name": "Spypaper", "description": text, "uuid": uuid, "version": ver, "min_engine_version": [1, 21, 60]},
            "modules": [{"type": kind, "uuid": id(module), "version": ver}]})
    };
    r.insert(
        "manifest.json".into(),
        bytes(&manifest("Spypaper content (resources)", &packs[1].uuid, "rp-mod", "resources")),
    );
    let mut m = manifest("Spypaper content", &packs[0].uuid, "bp-mod", "data");
    m["dependencies"] = json!([{"uuid": packs[1].uuid, "version": ver}]);
    b.insert("manifest.json".into(), bytes(&m));
    write_folder(&bp, &b)?;
    write_folder(&rp, &r)?;
    for p in &packs {
        bedrock_packs::set_enabled(server, p, true)?;
    }
    out.count = ok.len();
    Ok(out)
}

pub fn give_command(player: &str, v: &Value) -> String {
    format!("give {player} spypaper:{} 1", Item(v).text("id"))
}
