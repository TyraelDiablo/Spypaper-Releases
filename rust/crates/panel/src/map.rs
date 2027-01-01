//! Canlı Harita sayfası: BlueMap (Java) ve Bedrock haritası.
use crate::call::{fail, writable, Args, Res};
use crate::mods::about;
use crate::slot::Slot;
use crate::Panel;
use serde_json::{json, Value};
use spypaper_core::error::Error;
use spypaper_core::java::JavaManager;
use spypaper_core::structures::GROUPS;
use spypaper_core::{bedrock, bedrock_map, bluemap, modrinth, ServerProfile};
use std::sync::Arc;

const DEFAULT_URL: &str = "http://localhost:8100";

fn own_url(p: &ServerProfile) -> Option<String> {
    let u = p.text("bluemap_url");
    let u = u.trim();
    (!u.is_empty() && u != DEFAULT_URL).then(|| u.to_owned())
}

pub fn load(slot: &Slot) -> Value {
    let (p, map) = (slot.app.profile(), &slot.app.map);
    let path = p.path();
    let on = map.groups();
    let chosen = p.get("map_structure_groups");
    let has = |g: &str| chosen.as_array().is_some_and(|a| a.iter().any(|x| x == g));
    let groups: Vec<Value> = GROUPS.iter().map(|(k, n, ..)| json!([k, n, has(k)])).collect();
    let mut out = json!({"busy": map.is_busy(), "structures": on.is_some(), "groups": groups, "own": own_url(p)});
    let port = if bedrock::is_bedrock(&path) {
        let s = bedrock_map::status(&path);
        out["bedrock"] = json!(s);
        out["bedrock"]["java"] = map.java().is_some().into();
        s.port
    } else {
        let s = bluemap::status(&path, about(slot).modded);
        out["java"] = json!(s);
        s.port
    };
    out["url"] = own_url(p).unwrap_or_else(|| format!("http://localhost:{port}")).into();
    out
}

pub fn set_url(p: &ServerProfile, a: &Args) -> Res {
    writable(p)?;
    let u = a.text("url");
    if !u.is_empty() && !u.starts_with("http://") && !u.starts_with("https://") {
        return fail("Adres http:// ya da https:// ile başlamalı.");
    }
    p.set("bluemap_url", if u.is_empty() { DEFAULT_URL } else { u })?;
    Ok(Value::Null)
}

/// Harita yanıt veriyor mu? Bedrock'ta gerekirse web sunucusu da başlatılır.
pub fn probe(p: &Panel, slot: &Slot) -> Res {
    let path = slot.app.profile().path();
    if bedrock::is_bedrock(&path) && bedrock_map::status(&path).drawn.is_some() {
        if let Some(java) = slot.app.map.java() {
            p.0.map_web.start(&path, &java)?;
        }
    }
    Ok(json!(bluemap::reachable(load(slot)["url"].as_str().unwrap_or(""))))
}

/// Java: `{"file": …}` ya da sürüm tam uymuyorsa `{"version": …, "games": […]}` (`any` ile yinelenir).
pub fn install(p: &Panel, slot: &Arc<Slot>, a: &Args) -> Res {
    writable(slot.app.profile())?;
    let (slot, any) = (slot.clone(), a.flag("any"));
    Ok(p.job(move |p, job| {
        let path = slot.app.profile().path();
        if bedrock::is_bedrock(&path) {
            let java = match slot.app.map.java() {
                Some(j) => j,
                None => {
                    JavaManager::new(&p.0.base).download(&p.net(), bedrock_map::JAVA, &mut |a, b| job.progress(a, b))?
                }
            };
            bedrock_map::install_tools(&p.net(), &path, &mut |a, b| job.progress(a, b))?;
            bedrock_map::prepare(&path, &java, false, &mut |l| job.log(l))?;
            return Ok(json!({"file": "Chunker, BlueMap CLI"}));
        }
        let b = about(&slot);
        if !["paper", "purpur", "spigot", "fabric", "forge", "neoforge"].iter().any(|l| b.loaders.contains(l)) {
            let text =
                "BlueMap bu sunucu yazılımında çalışmaz ({s}). Paper, Purpur, Fabric, Forge ya da NeoForge gerekir.";
            let name = spypaper_core::detect::software(&path).name;
            return Err(Error::new(text).with("s", name).into());
        }
        let loaders: Vec<String> = b.loaders.iter().map(|l| (*l).to_owned()).collect();
        let (v, exact) = bluemap::find(&p.net(), &loaders, &b.mc)?;
        if !exact && !any {
            let games = v.game_versions.len().saturating_sub(3);
            return Ok(json!({"version": v.number, "games": v.game_versions[games..]}));
        }
        let folder = bluemap::folder(&path, b.modded);
        let r = modrinth::install(&p.net(), &folder, &v, &loaders, &b.mc, &mut |a, b| job.progress(a, b))?;
        Ok(json!({"file": r.files.join(", ")}))
    }))
}

/// Kullanıcı, Minecraft dokularının Mojang'dan indirilmesini onayladı.
pub fn accept(p: &Panel, slot: &Arc<Slot>) -> Res {
    writable(slot.app.profile())?;
    let slot = slot.clone();
    Ok(p.job(move |_, job| {
        let path = slot.app.profile().path();
        if bedrock::is_bedrock(&path) {
            let java = slot.app.map.java().ok_or_else(|| Error::new("Harita için Java 21 veya üstü gerekiyor."))?;
            bedrock_map::prepare(&path, &java, true, &mut |l| job.log(l))?;
        } else {
            bluemap::accept_download(&path)?;
            slot.app.map.reload();
        }
        Ok(Value::Null)
    }))
}

pub fn structures(slot: &Slot, a: &Args) -> Res {
    let p = slot.app.profile();
    writable(p)?;
    let wanted: Vec<&str> = a.0["groups"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let groups: Vec<&str> = GROUPS.iter().map(|g| g.0).filter(|g| wanted.contains(g)).collect();
    p.set("map_structure_groups", json!(groups))?;
    p.set("map_structure_seen", json!(spypaper_core::structures::NEW_GROUPS))?;
    p.set("map_structures", a.flag("on"))?;
    Ok(Value::Null)
}

/// İşaretleri yeniler, Bedrock'ta haritayı yeniden çizer. Sonuç: işaretlenen yapı sayısı.
pub fn update(p: &Panel, slot: &Arc<Slot>) -> Res {
    writable(slot.app.profile())?;
    let slot = slot.clone();
    Ok(p.job(move |p, job| {
        let n = slot.app.map.update(&mut |l| job.log(l))?;
        let path = slot.app.profile().path();
        if let (true, Some(java)) = (bedrock::is_bedrock(&path), slot.app.map.java()) {
            p.0.map_web.start(&path, &java)?;
        }
        Ok(json!(n))
    }))
}
