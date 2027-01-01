//! İçerik Editörü → Geyser (core/bedrock_content.py): Java kaynak paketi Bedrock istemcisine gitmez. Geyser kuruluysa
//! dokular ve sesler ayrı bir .mcpack olarak, eşya eşlemesi `custom_mappings/spypaper.json` olarak yazılır.
//! Tablolar ve HUD Bedrock'a taşınamaz. Geyser bunları sunucu yeniden başlayınca okur.
use crate::content::{base_item, bytes, fail, read_file, zipped, Files, Item};
use crate::error::Result;
use crate::packhost::uuid5;
use crate::util::write_atomic;
use serde_json::{json, Map, Value};
use std::fs;
use std::path::Path;

const DIRS: [&str; 5] = [
    "plugins/Geyser-Spigot",
    "plugins/geyser",
    "plugins/Geyser-Velocity",
    "config/Geyser-Fabric",
    "config/Geyser-NeoForge",
];

/// İstemci önbelleğini yenileten sürüm. Bedrock sürüm parçaları 16 bittir; dakika sayısı ikiye bölünür.
pub(crate) fn version() -> [u64; 3] {
    let minutes = chrono::Utc::now().timestamp().max(0) as u64 / 60;
    [1, minutes / 10000 % 65536, minutes % 10000]
}

fn mapping(items: &[Item]) -> Value {
    let mut out: Map<String, Value> = Map::new();
    // eşleme Java'daki item_model'e bakar; dokusuz eşyada o yoktur
    for c in items.iter().filter(|c| !c.text("texture").is_empty()) {
        let own = format!("spypaper:{}", c.text("id"));
        let entry = json!({"type": "definition", "model": own, "bedrock_identifier": own, "display_name": c.text("name"),
            "bedrock_options": {"icon": format!("spypaper_{}", c.text("id")), "allow_offhand": true, "display_handheld": c.text("type") == "tool"}});
        let all = out.entry(base_item(*c)).or_insert_with(|| json!([]));
        all.as_array_mut().expect("dizi").push(entry);
    }
    json!({"format_version": 2, "items": out})
}

fn pack(server: &Path, items: &[Item]) -> Result<Option<Vec<u8>>> {
    let (mut files, mut textures, mut sounds) = (Files::new(), Map::new(), Map::new());
    for &c in items {
        let id = c.text("id");
        if !c.text("texture").is_empty() {
            files.insert(format!("textures/spypaper/{id}.png"), read_file(c, server, "texture")?);
            textures.insert(format!("spypaper_{id}"), json!({"textures": format!("textures/spypaper/{id}")}));
        }
        if c.text("type") == "disc" && !c.text("sound").is_empty() {
            files.insert(format!("sounds/spypaper/{id}.ogg"), read_file(c, server, "sound")?);
            let d = json!({"category": "record", "sounds": [{"name": format!("sounds/spypaper/{id}"), "stream": true, "volume": 1.0}]});
            // Geyser Java'daki adı olduğu gibi de, ad alanı olmadan da gönderebilir
            for name in ["spypaper:music_disc.", "music_disc.", "spypaper.music_disc."] {
                sounds.insert(format!("{name}{id}"), d.clone());
            }
        }
    }
    if files.is_empty() {
        return Ok(None);
    }
    let (ver, id) = (version(), |k: &str| uuid5(&format!("spypaper:{}:{k}", server.display())));
    files.insert("manifest.json".into(), bytes(&json!({"format_version": 2,
        "header": {"name": "Spypaper", "description": "Spypaper content", "uuid": id("header"), "version": ver, "min_engine_version": [1, 21, 0]},
        "modules": [{"type": "resources", "uuid": id("module"), "version": ver}]})));
    if !textures.is_empty() {
        let v = json!({"resource_pack_name": "spypaper", "texture_name": "atlas.items", "texture_data": textures});
        files.insert("textures/item_texture.json".into(), bytes(&v));
    }
    if !sounds.is_empty() {
        let v = json!({"format_version": "1.14.0", "sound_definitions": sounds});
        files.insert("sounds/sound_definitions.json".into(), bytes(&v));
    }
    zipped(&files).map(Some)
}

/// Geyser varsa yazar; içerik kalmadıysa eskilerini siler. `textures`: sunucu eşya dokusunu destekliyor mu (1.21.4+)?
pub(crate) fn build(server: &Path, items: &[Item], textures: bool) -> Result<()> {
    let dirs: Vec<_> = DIRS.iter().map(|d| server.join(d)).filter(|d| d.join("config.yml").is_file()).collect();
    if dirs.is_empty() {
        return Ok(());
    }
    let mine =
        |c: &&Item| matches!(c.text("type"), "tool" | "food" | "disc") && (textures || c.text("texture").is_empty());
    let items: Vec<Item> = items.iter().filter(mine).copied().collect();
    let (data, map) = (pack(server, &items)?, mapping(&items));
    let map = map["items"].as_object().is_some_and(|m| !m.is_empty()).then(|| bytes(&map));
    for d in dirs {
        for (file, data) in
            [(d.join("packs/spypaper_content.mcpack"), &data), (d.join("custom_mappings/spypaper.json"), &map)]
        {
            match data {
                Some(data) => {
                    fs::create_dir_all(file.parent().unwrap_or(&d)).map_err(fail)?;
                    write_atomic(&file, data).map_err(fail)?;
                }
                None if file.exists() => fs::remove_file(file).map_err(fail)?,
                None => {}
            }
        }
    }
    Ok(())
}
