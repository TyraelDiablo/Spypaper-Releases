//! Sunucu Ayarları sayfası: panel ayarları, server.properties, logo ve dünya sınırı.
use crate::call::{fail, icon, writable, Args, Res};
use crate::slot::Slot;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Map, Value};
use spypaper_core::error::Error;
use spypaper_core::worldborder::{self, Border, MAX_COORD, MAX_SIZE};
use spypaper_core::{detect, javaargs, ServerProfile};
use std::fs;

const TEXTS: [&str; 6] = ["java_path", "jar_name", "ram_min", "ram_max", "java_args", "bluemap_url"];

pub fn load(p: &ServerProfile, slot: &Slot) -> Value {
    let (path, props) = (p.path(), slot.app.properties());
    let mut out: Map<String, Value> = TEXTS.iter().map(|k| ((*k).to_owned(), p.text(k).into())).collect();
    let border = props.level_name().ok().and_then(|l| worldborder::saved(&path, &l));
    out.extend([
        ("jars".into(), json!(detect::jars(&path))),
        ("backup_keep".into(), json!(p.get("backup_keep").as_i64().unwrap_or(0))),
        ("auto_restart".into(), json!(p.get("auto_restart").as_bool().unwrap_or(false))),
        ("icon".into(), json!(icon(&path))),
        ("props".into(), json!(props.exists().then(|| props.load()))),
        ("border".into(), p.get("world_border")),
        ("border_now".into(), json!(border.map(|b| [b.x, b.z, b.size]))),
        ("border_max".into(), json!([MAX_COORD, MAX_SIZE])),
    ]);
    Value::Object(out)
}

/// "4G" ya da "4096M" -> MB
pub(crate) fn megabytes(v: &str) -> Option<u64> {
    let (n, unit) = v.split_at(v.len().checked_sub(1).filter(|i| v.is_char_boundary(*i))?);
    let n: u64 = n.parse().ok().filter(|n| *n > 0)?;
    match unit {
        "G" | "g" => n.checked_mul(1024),
        "M" | "m" => Some(n),
        _ => None,
    }
}

pub(crate) fn check_ram(min: &str, max: &str) -> Res<()> {
    match (megabytes(min), megabytes(max)) {
        (Some(a), Some(b)) if a > b => fail("En az RAM, en fazla RAM'den büyük olamaz."),
        (Some(_), Some(_)) => Ok(()),
        _ => fail("RAM değeri 4G ya da 4096M gibi yazılmalı."),
    }
}

/// Yalnızca gönderilen (değişen) alanlar yazılır; önce hepsi denetlenir.
pub fn save(p: &ServerProfile, slot: &Slot, a: &Args) -> Res {
    writable(p)?;
    let given = |k: &str| a.0[k].as_str().map(str::trim);
    if given("ram_min").is_some() || given("ram_max").is_some() {
        let ram = |k: &str| given(k).map_or_else(|| p.text(k), str::to_owned);
        check_ram(&ram("ram_min"), &ram("ram_max"))?;
    }
    javaargs::parse(given("java_args").unwrap_or(""))?;
    let props: Vec<(&str, &str)> =
        a.0["props"].as_object().into_iter().flatten().filter_map(|(k, v)| Some((k.as_str(), v.as_str()?))).collect();
    let known = slot.app.properties().load();
    if props.iter().any(|(k, _)| !known.iter().any(|(x, _)| x == k)) {
        return fail("Geçersiz değer.");
    }
    if !props.is_empty() {
        slot.app.properties().save(&props)?;
    }
    for k in TEXTS {
        if let Some(v) = given(k) {
            p.set(k, v)?;
        }
    }
    if let Some(n) = a.0["backup_keep"].as_i64() {
        p.set("backup_keep", n.clamp(0, 999))?;
    }
    if let Some(on) = a.0["auto_restart"].as_bool() {
        p.set("auto_restart", on)?;
    }
    Ok(Value::Null)
}

/// `png`: base64. Minecraft yalnızca 64×64 PNG gösterir; arayüz resmi bu boyuta getirip gönderir.
pub fn set_icon(p: &ServerProfile, a: &Args) -> Res<()> {
    writable(p)?;
    let data = STANDARD.decode(a.text("png")).unwrap_or_default();
    let size = |i: usize| data.get(i..i + 4).map(|b| u32::from_be_bytes(b.try_into().unwrap()));
    if !data.starts_with(b"\x89PNG\r\n\x1a\n") || (size(16), size(20)) != (Some(64), Some(64)) {
        return fail("Minecraft yalnızca 64×64 boyutundaki logoları gösterir.");
    }
    fs::write(p.path().join("server-icon.png"), data).map_err(|e| Error::new("Kaydedilemedi: {e}").with("e", e).into())
}

/// Sınırın komutları; güvenli moda uyması için arayüz konsol komutu gibi gönderir. `remove`: sınırı kaldır.
pub fn border(p: &ServerProfile, a: &Args) -> Res {
    writable(p)?;
    let dimension = a.text("dimension");
    if a.flag("remove") {
        return Ok(json!(worldborder::remove_commands(dimension)?));
    }
    let n = |k: &str| a.0[k].as_f64().unwrap_or(f64::NAN);
    let b = Border { x: n("x"), z: n("z"), size: n("size") };
    let seconds = a.int("seconds").clamp(0, 86400) as u32;
    let commands = b.commands(dimension, seconds)?;
    if a.0["form"].is_object() && a.0["form"].to_string().len() < 1000 {
        p.set("world_border", a.0["form"].clone())?;
    }
    Ok(json!(commands))
}
