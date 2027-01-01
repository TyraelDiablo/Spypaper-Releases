//! Bedrock sunucusunun sayfaları: Sunucu Ayarları, Oyuncular ve Add-on'lar.
use crate::call::{blocked, fail, run_commands, writable, Args, Res};
use crate::mods::save_zip;
use crate::people::{data, lang_state};
use crate::slot::Slot;
use crate::Panel;
use serde_json::{json, Value};
use spypaper_core::backup::SavePause;
use spypaper_core::bedrock_packs as packs;
use spypaper_core::bedrock_players::{self as players, Abilities, Player, ABILITIES, LEVELS};
use spypaper_core::error::Error;
use spypaper_core::{bedrock_props, curseforge};
use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::sync::Arc;

const TEXTURES: &str = "texturepack-required";

fn path(slot: &Slot) -> PathBuf {
    slot.app.profile().path()
}

// ------------------------------------------------------------------ ayarlar
pub fn settings(slot: &Slot) -> Value {
    json!(bedrock_props::load(&path(slot)))
}

/// Yalnızca değişen ayarlar gelir. Sonuç: çalışan sunucuda komutla hemen uygulananlar.
pub fn settings_save(slot: &Slot, a: &Args) -> Res {
    writable(slot.app.profile())?;
    let known = bedrock_props::load(&path(slot));
    let mut values: Vec<(&str, String)> = Vec::new();
    for (k, v) in a.0["values"].as_object().into_iter().flatten() {
        let (Some(v), true) = (v.as_str(), known.iter().any(|e| e.key == *k)) else { return fail("Geçersiz değer.") };
        // ad ve benzerlerinde noktalı virgül sunucunun kendi biçimini bozar
        values.push((k, v.replace(';', "").trim().to_owned()));
    }
    let pairs: Vec<(&str, &str)> = values.iter().map(|(k, v)| (*k, v.as_str())).collect();
    slot.app.properties().save(&pairs)?;
    let mut live = Vec::new();
    if slot.app.server.can_send() {
        for (k, v) in pairs {
            let command = match k {
                "difficulty" => format!("difficulty {v}"),
                "max-players" => format!("setmaxplayers {v}"),
                "allow-list" => format!("allowlist {}", if v == "true" { "on" } else { "off" }),
                _ => continue,
            };
            if slot.app.server.send(&command).is_ok() {
                live.push(k);
            }
        }
    }
    Ok(json!(live))
}

// ------------------------------------------------------------------ oyuncular
/// `fresh`: çalışan sunucuya önce kaydettirilir.
pub fn player_list(slot: &Slot, a: &Args) -> Res {
    let app = &slot.app;
    let _pause = (a.flag("fresh") && app.server.can_send()).then(|| SavePause::begin(&app.server));
    let online: Vec<String> = app.online_players().iter().map(|n| n.to_lowercase()).collect();
    let mut out: Vec<Value> = Vec::new();
    for p in players::list(&path(slot))? {
        let on = online.contains(&p.name.to_lowercase());
        out.push(json!({"key": key(&p), "name": p.name, "xuid": p.xuid, "allowed": p.allowed, "online": on, "data": !p.record.is_empty()}));
    }
    out.sort_by_key(|p| p["online"] != true);
    Ok(out.into())
}

/// Oyuncunun arayüzdeki kimliği: dünyadaki kaydı, yoksa adı.
fn key(p: &Player) -> String {
    if p.record.is_empty() {
        format!("name:{}", p.name)
    } else {
        p.record.clone()
    }
}

fn find(slot: &Slot, a: &Args) -> Res<Player> {
    let all = players::list(&path(slot))?;
    Ok(all.into_iter().find(|p| key(p) == a.text("key")).ok_or_else(|| Error::new("Oyuncu bulunamadı."))?)
}

pub fn player(slot: &Slot, a: &Args) -> Res {
    let (p, lang) = (find(slot, a)?, slot.app.game_lang());
    let f = players::details(&path(slot), &p, &lang)?;
    let can: Vec<Value> = ABILITIES.iter().map(|(k, member)| json!([k, f.abilities[*k], member])).collect();
    Ok(
        json!({"key": key(&p), "data": f.data.map(|d| data(&d, &lang)), "level": f.level, "abilities": can, "lang": lang_state(&lang)}),
    )
}

/// Adında boşluk olan oyuncu tırnakla yazılır; bazı komutlar gereksiz tırnağı tanımıyor.
fn quoted(name: &str) -> String {
    let name = name.replace(['"', '\r', '\n'], "");
    if name.contains(' ') {
        format!("\"{name}\"")
    } else {
        name
    }
}

pub fn act(slot: &Slot, a: &Args) -> Res {
    let p = quoted(&find(slot, a)?.name);
    let command = match a.text("action") {
        "heal" => format!("effect {p} instant_health 1 255 true"),
        "feed" => format!("effect {p} saturation 1 255 true"),
        "starve" => format!("effect {p} hunger 30 255 true"),
        "kill" => format!("kill {p}"),
        "random" => format!("spreadplayers 0 0 0 5000 {p}"),
        "to" => {
            let online = slot.app.online_players();
            let Some(to) = online.iter().find(|n| *n == a.text("target")) else { return fail("Oyuncu bulunamadı.") };
            format!("tp {p} {}", quoted(to))
        }
        "mode" => match a.text("mode") {
            m @ ("survival" | "creative" | "adventure" | "spectator" | "default") => format!("gamemode {m} {p}"),
            _ => return fail("Geçersiz değer."),
        },
        "give" => {
            let (id, count) = (a.text("item"), a.int("amount").clamp(1, 6400));
            if id.is_empty() || !id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_:".contains(&b))
            {
                return fail("Geçersiz değer.");
            }
            format!("give {p} {id} {count}")
        }
        _ => return fail("Bilinmeyen istek."),
    };
    run_commands(slot, &[command], a.flag("confirmed"))
}

/// Sunucu kapalıyken yetki dünyaya da yazılır; açıkken dosyaya yazılıp komutla uygulanır ("Özel" dışında).
/// `{"sent": true, "waiting": ilk girişten sonra uygulanacak}`
pub fn permission(slot: &Slot, a: &Args) -> Res {
    writable(slot.app.profile())?;
    let (p, server) = (find(slot, a)?, &slot.app.server);
    let Some(level) = LEVELS.into_iter().find(|l| *l == a.text("level")) else { return fail("Geçersiz değer.") };
    if p.xuid.is_empty() {
        return fail("Oyuncunun Xbox kimliği bilinmiyor. Sunucuya bir kez girince yetki verilebilir.");
    }
    if !server.is_running() {
        let custom: Abilities = serde_json::from_value(a.0["abilities"].clone()).unwrap_or_default();
        let waiting = players::apply(server, &p.xuid, level, &custom)?;
        return Ok(json!({"sent": true, "waiting": waiting}));
    }
    if level == "custom" {
        return fail("Özel yetki dünyaya yazılır; bunun için önce sunucuyu durdur.");
    }
    // op/deop yalnızca oyundaki oyuncuda çalışır; değilse dosya yeter, oyuncu girince uygulanır
    let here = slot.app.online_players().iter().any(|n| n.eq_ignore_ascii_case(&p.name));
    let verb = if level == "operator" { "op" } else { "deop" };
    let mut commands: Vec<String> = here.then(|| format!("{verb} {}", quoted(&p.name))).into_iter().collect();
    commands.push("permission reload".into());
    if let Some(stop) = blocked(slot, &commands, a.flag("confirmed")) {
        return Ok(stop);
    }
    players::set_permission(&path(slot), &p.xuid, level)?;
    run_commands(slot, &commands, true)
}

/// İzin listesi. `name` verilirse listede olmayan bir oyuncu eklenir.
pub fn allow(slot: &Slot, a: &Args) -> Res {
    let (name, on) = (a.text("name"), a.flag("on"));
    let p = if name.is_empty() {
        find(slot, a)?
    } else if name.len() <= 32 && name.bytes().all(|b| b.is_ascii_alphanumeric() || b" _".contains(&b)) {
        Player { name: name.to_owned(), ..Player::default() }
    } else {
        return fail("Geçersiz oyuncu etiketi.");
    };
    if slot.app.server.is_running() {
        let verb = if on { "add" } else { "remove" };
        return run_commands(slot, &[format!("allowlist {verb} {}", quoted(&p.name))], a.flag("confirmed"));
    }
    writable(slot.app.profile())?;
    players::set_allowed(&path(slot), &p, on)?;
    Ok(json!({"sent": true}))
}

// ------------------------------------------------------------------ add-on'lar
pub fn addons(p: &Panel, slot: &Slot) -> Res {
    let textures = slot.app.properties().get(TEXTURES).as_deref() == Some("true");
    let key = !curseforge::key(p.settings()).is_empty();
    Ok(json!({"packs": packs::list(&path(slot))?, "textures": textures, "key": key}))
}

/// `do`: on | off | up | down | remove | textures (`on`)
pub fn addon_act(p: &Panel, slot: &Slot, a: &Args) -> Res {
    writable(slot.app.profile())?;
    let sp = path(slot);
    if a.text("do") == "textures" {
        slot.app.properties().save(&[(TEXTURES, if a.flag("on") { "true" } else { "false" })])?;
        return addons(p, slot);
    }
    let pack = packs::find(&sp, a.text("id"))?;
    match a.text("do") {
        "on" => packs::set_enabled(&sp, &pack, true)?,
        "off" => packs::set_enabled(&sp, &pack, false)?,
        "up" => packs::shift(&sp, &pack, -1)?,
        "down" => packs::shift(&sp, &pack, 1)?,
        "remove" => {
            slot.app.server.check_idle()?;
            packs::remove(&sp, &pack)?;
        }
        _ => return fail("Bilinmeyen istek."),
    }
    addons(p, slot)
}

/// Arayüzden gönderilen paket. Sonuç: kurulanların adları.
pub(crate) fn upload(slot: &Slot, body: &mut dyn Read) -> Res {
    let folder = path(slot).join(".spypaper");
    fs::create_dir_all(&folder).map_err(|e| Error::new("İşlem başarısız: {e}").with("e", e))?;
    let file = folder.join(format!("upload-{}.part", u32::from_le_bytes(spypaper_core::random_bytes())));
    let done = save_zip(&file, body, "Bu bir Bedrock paketi değil (.mcpack / .mcaddon olmalı).")
        .and_then(|()| Ok(packs::install(&path(slot), &file)?));
    let _ = fs::remove_file(&file);
    Ok(json!(done?))
}

pub fn cf_key(p: &Panel, a: &Args) -> Res {
    curseforge::set_key(p.settings(), a.text("key"))?;
    Ok(Value::Null)
}

/// `{"game": …, "items": […]}`
pub fn cf_search(p: &Panel, a: &Args) -> Res {
    let (text, game) = (a.text("q").to_owned(), a.0["game"].as_u64());
    Ok(p.job(move |p, _| {
        let (game, items) = curseforge::search(&p.net(), &curseforge::key(p.settings()), game, &text)?;
        Ok(json!({"game": game, "items": items}))
    }))
}

/// Sonuç: kurulanların adları; yazar izin vermiyorsa `null` (sayfası açılmalı).
pub fn cf_install(p: &Panel, slot: &Arc<Slot>, a: &Args) -> Res {
    writable(slot.app.profile())?;
    let (id, file, server) = (a.int("id").unsigned_abs(), a.int("file").unsigned_abs(), path(slot));
    Ok(p.job(move |p, job| {
        let folder = server.join(".spypaper");
        fs::create_dir_all(&folder).map_err(|e| Error::new("İşlem başarısız: {e}").with("e", e))?;
        let key = curseforge::key(p.settings());
        let found = curseforge::download(&p.net(), &key, id, file, &folder, &mut |a, b| job.progress(a, b))?;
        let Some(f) = found else { return Ok(Value::Null) };
        let done = packs::install(&server, &f);
        let _ = fs::remove_file(&f);
        Ok(json!(done?))
    }))
}
