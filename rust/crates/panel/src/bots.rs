//! Botlar sayfası.
use crate::call::{fail, run_commands, writable, Args, Res};
use crate::dashboard::event_text;
use crate::mods::{about, stopped};
use crate::people::place;
use crate::slot::Slot;
use crate::{message_plugin, Panel};
use serde_json::{json, Value};
use spypaper_core::bots::{self, Bot, Engine};
use spypaper_core::error::Error;
use spypaper_core::{playermsg, State};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

pub fn load(slot: &Slot) -> Value {
    let (app, path) = (&slot.app, slot.app.profile().path());
    let online: Vec<String> = app.online_players().iter().map(|n| n.to_lowercase()).collect();
    let engine = app.bots.engine();
    let list: Vec<Value> = app
        .bots
        .list()
        .iter()
        .map(|b| {
            let mut v = json!(b);
            v["online"] = online.contains(&b.name.to_lowercase()).into();
            v["clash"] = bots::known_player(&path, &b.name).is_some().into();
            v
        })
        .collect();
    let mut players: Vec<String> = app.players().list(None).into_iter().map(|p| p.name).collect();
    players.retain(|n| !app.bots.is_bot(n));
    players.sort_by_key(|n| n.to_lowercase());
    json!({"engine": engine, "installed": engine.is_some_and(|e| e.installed(&path)), "list": list, "players": players})
}

/// Sonuç: kurulan dosya; bu Minecraft sürümü için yoksa `null` (`any` ile en yenisi denenir).
pub fn install(p: &Panel, slot: &Arc<Slot>, a: &Args) -> Res {
    writable(slot.app.profile())?;
    stopped(slot)?;
    let none = || Error::new("Bu sunucu türünde bot desteklenmiyor (Paper, Purpur ya da Fabric gerekir).");
    let engine = slot.app.bots.engine().ok_or_else(none)?;
    let (slot, any) = (slot.clone(), a.flag("any"));
    Ok(p.job(move |p, job| {
        let path = slot.app.profile().path();
        if engine == Engine::Spypaper {
            message_plugin(&p.0.base, &path)?;
            return Ok(playermsg::JAR.into());
        }
        let b = about(&slot);
        let loaders: Vec<String> = b.loaders.iter().map(|l| (*l).to_owned()).collect();
        let mc = if any { "" } else { &b.mc };
        let found = spypaper_core::modrinth::versions(&p.net(), "carpet", &loaders, mc)?;
        let Some(v) = found.into_iter().next() else { return Ok(Value::Null) };
        let folder = path.join("mods");
        let r = spypaper_core::modrinth::install(&p.net(), &folder, &v, &loaders, mc, &mut |a, b| job.progress(a, b))?;
        Ok(r.files.join(", ").into())
    }))
}

/// Oyuncunun durduğu yer ve baktığı yön.
pub fn at(slot: &Slot, a: &Args) -> Res {
    let app = &slot.app;
    if app.server.state() == State::Running && app.server.send("save-all flush").is_ok() {
        thread::sleep(Duration::from_millis(1500));
    }
    let store = app.players();
    let p = store.list(None).into_iter().find(|p| p.name.eq_ignore_ascii_case(a.text("name")));
    let d = p.and_then(|p| store.details(&p, &app.game_lang()).ok());
    let unknown = || Error::new("{name} oyuncusunun konumu okunamadı.").with("name", a.text("name"));
    let d = d.ok_or_else(unknown)?;
    let mut out = place(d.pos.as_ref().ok_or_else(unknown)?);
    (out["yaw"], out["pitch"]) = (d.rot.0.into(), d.rot.1.into());
    Ok(out)
}

/// `{"saved": true}` ya da `{"ask": true}`: adda bir Minecraft hesabı var, kullanıcı onaylarsa `sure` ile yinelenir.
pub fn save(p: &Panel, slot: &Slot, a: &Args) -> Res {
    writable(slot.app.profile())?;
    let Ok(b) = serde_json::from_value::<Bot>(a.0["bot"].clone()) else { return fail("Geçersiz değer.") };
    let app = &slot.app;
    if app.bots.get(&b.name).is_none() && bots::valid_name(&b.name) {
        if let Some(file) = bots::known_player(&app.profile().path(), &b.name) {
            let text = "\"{name}\" bu sunucuya girmiş gerçek bir oyuncunun adı ({src}). Bota başka bir ad ver; ör. Bot_{name}.";
            return Err(Error::new(text).with("name", &b.name).with("src", file).into());
        }
        if !a.flag("sure") && bots::mojang_account(&p.net(), &b.name) == Some(true) {
            if app.bots.engine() == Some(Engine::Carpet) {
                let text = "\"{name}\" adında bir Minecraft hesabı var. Carpet, bu adla açılan botu o gerçek hesabın kimliği ve verisiyle (envanter, konum) sokar; bu yüzden eklenemez. Ör. Bot_{name} kullan.";
                return Err(Error::new(text).with("name", &b.name).into());
            }
            return Ok(json!({"ask": true}));
        }
    }
    app.bots.put(b)?;
    Ok(json!({"saved": true}))
}

/// `do`: spawn | act | remove | home | stop | run | chat
pub fn act(slot: &Slot, a: &Args) -> Res {
    let bots = &slot.app.bots;
    let Some(mut b) = bots.get(a.text("name")) else { return fail("Oyuncu bulunamadı.") };
    let text = a.text("text").trim_start_matches('/');
    let commands = match a.text("do") {
        "spawn" => bots.spawn(&b)?,
        "act" => bots.act(&b)?,
        "remove" => vec![bots.remove(&b.name)?],
        "home" => vec![bots.home(&b)],
        "stop" => {
            writable(slot.app.profile())?;
            b.action = "none".into();
            bots.put(b.clone())?;
            bots.act(&b)?
        }
        "run" if !text.is_empty() => vec![format!("execute as {} at @s run {text}", b.name)],
        "chat" if !text.is_empty() => {
            vec![format!("tellraw @a {}", json!({"text": format!("<{}> {text}", b.name)}))]
        }
        _ => return fail("Bilinmeyen istek."),
    };
    run_commands(slot, &commands, a.flag("confirmed"))
}

/// Listeden siler; sunucudaysa çıkarır.
pub fn delete(slot: &Slot, a: &Args) -> Res {
    writable(slot.app.profile())?;
    let bots = &slot.app.bots;
    if slot.app.server.state() == State::Running {
        if let Some(c) = bots.get(a.text("name")).and_then(|b| bots.remove(&b.name).ok()) {
            let _ = slot.app.server.send(&c);
        }
    }
    bots.delete(a.text("name"))?;
    Ok(load(slot))
}

/// `{"status": … ya da null, "events": [[saat, yazı]]}`
pub fn watch(p: &Panel, slot: &Slot, a: &Args) -> Res {
    let Some(b) = slot.app.bots.get(a.text("name")) else { return fail("Oyuncu bulunamadı.") };
    let status = if slot.app.server.state() == State::Running { slot.app.bots.watch(&b.name)? } else { None };
    let lang = slot.app.game_lang();
    let named = |(id, n): &(String, i64)| json!([lang.item_name(id), n]);
    let status = status.map(|s| {
        let mut v = json!(s);
        v["hand"] = s.hand.as_ref().map_or(Value::Null, named);
        v["items"] = s.items.iter().take(8).map(named).collect();
        v
    });
    let events = slot.app.logs.lock().unwrap().events.clone();
    let mine = events.iter().rev().filter(|e| e.player.eq_ignore_ascii_case(&b.name)).take(6);
    let mine: Vec<Value> =
        mine.map(|e| json!([e.time.format("%H:%M").to_string(), event_text(&p.0, &slot.app, e)])).collect();
    Ok(json!({"status": status, "events": mine}))
}
