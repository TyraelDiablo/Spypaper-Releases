//! 16×16×16 voksel modeller (core/voxel.py). Dosya: `{"size": 16, "voxels": {"x,y,z": "#rrggbb"}}`. Oyuna giderken
//! renkler 16×16'lık palete yazılır, bitişik aynı renkli küpler tek kutuda birleşir.
use crate::image::{color, Image};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};

type Key = (i32, i32, i32);

/// Dosyadaki sırayla; sınır dışı ya da bozuk kayıtlar atlanır.
pub fn read(text: &str) -> Vec<(Key, String)> {
    let v: Value = serde_json::from_str(text).unwrap_or_default();
    let one = |(k, c): (&String, &Value)| {
        let p: Vec<i32> = k.split(',').filter_map(|n| n.trim().parse().ok()).filter(|n| (0..16).contains(n)).collect();
        let c = c.as_str().filter(|c| color(c).is_some())?;
        (p.len() == 3).then(|| ((p[0], p[1], p[2]), c.to_owned()))
    };
    v["voxels"].as_object().into_iter().flatten().filter_map(one).collect()
}

fn boxes(all: &[(Key, String)]) -> Vec<(Key, Key, &str)> {
    let mut left: BTreeMap<Key, &str> = all.iter().map(|(k, c)| (*k, c.as_str())).collect();
    let mut keys: Vec<Key> = left.keys().copied().collect();
    keys.sort_by_key(|k| (k.1, k.2, k.0));
    let mut out = Vec::new();
    for (x0, y0, z0) in keys {
        let Some(&c) = left.get(&(x0, y0, z0)) else { continue };
        let same = |x, y, z| left.get(&(x, y, z)) == Some(&c);
        let (mut x1, mut y1, mut z1) = (x0 + 1, y0 + 1, z0 + 1);
        while same(x1, y0, z0) {
            x1 += 1;
        }
        while (x0..x1).all(|x| same(x, y0, z1)) {
            z1 += 1;
        }
        while (x0..x1).all(|x| (z0..z1).all(|z| same(x, y1, z))) {
            y1 += 1;
        }
        left.retain(|(x, y, z), _| !((x0..x1).contains(x) && (y0..y1).contains(y) && (z0..z1).contains(z)));
        out.push(((x0, y0, z0), (x1, y1, z1), c));
    }
    out
}

/// (eşya modeli, palet dokusu). `texture`: "spypaper:item/<kimlik>"
pub fn model(all: &[(Key, String)], texture: &str) -> (Value, Vec<u8>) {
    let mut colors: Vec<&str> = Vec::new();
    for (_, c) in all {
        if !colors.contains(&c.as_str()) && colors.len() < 256 {
            colors.push(c);
        }
    }
    let known: HashSet<&str> = colors.iter().copied().collect();
    let kept: Vec<(Key, String)> = all.iter().filter(|(_, c)| known.contains(c.as_str())).cloned().collect();
    let element = |(a, b, c): (Key, Key, &str)| {
        let i = colors.iter().position(|x| *x == c).unwrap_or(0);
        let (u, v) = ((i % 16) as f64, (i / 16) as f64);
        // pikselin ortası: kenardan komşu renk taşmasın
        let face = json!({"uv": [u + 0.25, v + 0.25, u + 0.75, v + 0.75], "texture": "#p"});
        let faces: serde_json::Map<_, _> =
            ["north", "south", "east", "west", "up", "down"].iter().map(|d| ((*d).to_owned(), face.clone())).collect();
        json!({"from": [a.0, a.1, a.2], "to": [b.0, b.1, b.2], "faces": faces})
    };
    let elements: Vec<Value> = boxes(&kept).into_iter().map(element).collect();
    let mut palette = Image::new(16, 16);
    for (i, c) in colors.iter().enumerate() {
        palette.set(i as u32 % 16, i as u32 / 16, color(c).unwrap_or_default());
    }
    let model = json!({"parent": "minecraft:block/block", "textures": {"p": texture, "particle": texture}, "elements": elements});
    (model, palette.png())
}
