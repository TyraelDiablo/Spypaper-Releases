//! Dünya sınırı: her zaman kare ve bir merkeze göre. İki köşe verilirse alanı kapsayan en küçük kare kullanılır.
use crate::nbt::{self, Tag};
use crate::{Error, Result};
use std::path::Path;

/// Minecraft'ın en büyük sınırı, yani "sınır yok".
pub const MAX_SIZE: f64 = 59_999_968.0;
pub const MAX_COORD: f64 = 29_999_984.0;
pub const DIMENSIONS: [&str; 3] = ["minecraft:overworld", "minecraft:the_nether", "minecraft:the_end"];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Border {
    pub x: f64,
    pub z: f64,
    pub size: f64,
}

/// Her zaman ondalıklı: Minecraft tam sayı merkezi blok ortasına kaydırır ("0" -> 0.5), "0.0" yazınca kaydırmaz.
fn num(v: f64) -> String {
    let v = (v * 10.0).round() / 10.0;
    format!("{:.1}", if v == 0.0 { 0.0 } else { v })
}

fn prefix(dimension: &str) -> Result<String> {
    match DIMENSIONS.iter().position(|d| *d == dimension) {
        Some(0) => Ok(String::new()),
        Some(_) => Ok(format!("execute in {dimension} run ")),
        None => Err(Error::new("Bilinmeyen boyut.")),
    }
}

impl Border {
    pub fn commands(&self, dimension: &str, seconds: u32) -> Result<[String; 2]> {
        if !(1.0..=MAX_SIZE).contains(&self.size) {
            return Err(Error::new("Sınır en az 1, en fazla {max} blok olabilir.").with("max", MAX_SIZE));
        }
        if !(self.x.abs() <= MAX_COORD && self.z.abs() <= MAX_COORD) {
            return Err(Error::new("Merkez koordinatı ±{max} içinde olmalı.").with("max", MAX_COORD));
        }
        let pre = prefix(dimension)?;
        let time = if seconds > 0 { format!(" {seconds}") } else { String::new() };
        Ok([
            format!("{pre}worldborder center {} {}", num(self.x), num(self.z)),
            format!("{pre}worldborder set {}{time}", num(self.size)),
        ])
    }
}

pub fn remove_commands(dimension: &str) -> Result<[String; 2]> {
    Border { x: 0.0, z: 0.0, size: MAX_SIZE }.commands(dimension, 0)
}

/// Son kaydedilen Overworld sınırı: 26.x'te ayrı dosyada, öncekilerde level.dat'ta.
pub fn saved(server_path: &Path, level: &str) -> Option<Border> {
    let world = server_path.join(level);
    let own = world.join("dimensions/minecraft/overworld/data/minecraft/world_border.dat");
    let file = if own.is_file() { own } else { world.join("level.dat") };
    let root = nbt::read_file(&file).ok()?;
    let data = root.get("Data")?; // yeni dosyada "data"; harf farkı gözetilmez
    let n = |t: &Tag, k: &str| t.get(k).and_then(Tag::number);
    if let Some(size) = n(data, "BorderSize") {
        let at = |k| n(data, k).unwrap_or(0.0);
        return Some(Border { x: at("BorderCenterX"), z: at("BorderCenterZ"), size });
    }
    let wb = data.get("world_border").or_else(|| data.get("WorldBorder")).unwrap_or(data);
    let at = |new, old| n(wb, new).or_else(|| n(wb, old));
    Some(Border {
        x: at("center_x", "CenterX").unwrap_or(0.0),
        z: at("center_z", "CenterZ").unwrap_or(0.0),
        size: n(wb, "size")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_are_exact_and_validated() {
        let b = Border { x: -0.5, z: 12.0, size: 1000.0 };
        assert_eq!(b.commands(DIMENSIONS[0], 0).unwrap(), ["worldborder center -0.5 12.0", "worldborder set 1000.0"]);
        assert_eq!(
            b.commands(DIMENSIONS[1], 30).unwrap(),
            [
                "execute in minecraft:the_nether run worldborder center -0.5 12.0",
                "execute in minecraft:the_nether run worldborder set 1000.0 30"
            ]
        );
        assert_eq!(
            remove_commands(DIMENSIONS[0]).unwrap(),
            ["worldborder center 0.0 0.0", "worldborder set 59999968.0"]
        );
        for (b, d) in [
            (Border { size: 0.5, ..b }, DIMENSIONS[0]),
            (Border { size: f64::NAN, ..b }, DIMENSIONS[0]),
            (Border { x: 3e7, ..b }, DIMENSIONS[0]),
            (b, "x run op Ali"),
        ] {
            assert!(b.commands(d, 0).is_err());
        }
    }
}
