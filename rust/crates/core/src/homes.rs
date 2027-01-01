//! Evler: her oyuncu için en çok 10 kayıtlı konum. Sunucu profilinde durur (`homes`); oyuna komutla ışınlanır.
use crate::players::Place;
use crate::{Error, Result, ServerProfile};
use serde_json::{json, Map, Value};

pub const MAX: usize = 10;

#[derive(Debug, Clone, PartialEq)]
pub struct Home {
    pub name: String,
    pub place: Place,
}

/// "minecraft:overworld" biçiminde mi? Komuta olduğu gibi yazıldığı için başka karakter kabul edilmez.
fn is_dimension(d: &str) -> bool {
    let part = |s: &str, extra: &str| {
        !s.is_empty() && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || extra.contains(c))
    };
    d.split_once(':').is_some_and(|(a, b)| part(a, "_.-") && part(b, "_./-"))
}

fn all(p: &ServerProfile) -> Map<String, Value> {
    p.get("homes").as_object().cloned().unwrap_or_default()
}

pub fn list(p: &ServerProfile, uuid: &str) -> Vec<Home> {
    let of = |v: &Value| {
        let n = |k: &str| v[k].as_f64();
        let dimension = v["dim"].as_str().filter(|d| is_dimension(d))?.to_owned();
        Some(Home {
            name: v["name"].as_str()?.to_owned(),
            place: Place { dimension, x: n("x")?, y: n("y")?, z: n("z")? },
        })
    };
    all(p).get(uuid).and_then(Value::as_array).into_iter().flatten().filter_map(of).collect()
}

fn save(p: &ServerProfile, uuid: &str, homes: &[Home]) -> Result<()> {
    let mut m = all(p);
    if homes.is_empty() {
        m.remove(uuid);
    } else {
        let v = |h: &Home| json!({"name": h.name, "dim": h.place.dimension, "x": h.place.x, "y": h.place.y, "z": h.place.z});
        m.insert(uuid.to_owned(), homes.iter().map(v).collect());
    }
    p.set("homes", m)
}

/// Aynı adlı ev varsa yerini değiştirir.
pub fn add(p: &ServerProfile, uuid: &str, name: &str, mut at: Place) -> Result<()> {
    let name: String = name.trim().chars().take(32).collect();
    if name.is_empty() {
        return Err(Error::new("Evin adını yaz."));
    }
    if !is_dimension(&at.dimension) {
        return Err(Error::new("Geçersiz boyut."));
    }
    if ![at.x, at.y, at.z].iter().all(|n| n.is_finite()) {
        return Err(Error::new("Koordinatlar sayı olmalı."));
    }
    if at.x.abs() > 3e7 || at.z.abs() > 3e7 || at.y.abs() > 2048.0 {
        return Err(Error::new("Koordinatlar dünya sınırının dışında."));
    }
    for n in [&mut at.x, &mut at.y, &mut at.z] {
        *n = (*n * 10.0).round() / 10.0;
    }
    let mut homes = list(p, uuid);
    homes.retain(|h| h.name.to_lowercase() != name.to_lowercase());
    if homes.len() >= MAX {
        return Err(Error::new("Bir oyuncu en fazla {n} ev ekleyebilir.").with("n", MAX));
    }
    homes.push(Home { name, place: at });
    save(p, uuid, &homes)
}

pub fn remove(p: &ServerProfile, uuid: &str, name: &str) -> Result<()> {
    let mut homes = list(p, uuid);
    homes.retain(|h| h.name != name);
    save(p, uuid, &homes)
}
