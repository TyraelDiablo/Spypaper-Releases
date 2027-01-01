//! Oyuncular ve Whitelist & Ban sayfaları.
use crate::call::{fail, run_commands, writable, Args, Res};
use crate::slot::Slot;
use crate::Panel;
use base64::{engine::general_purpose::STANDARD, Engine};
use chrono::{Local, NaiveDateTime, TimeDelta};
use serde_json::{json, Map, Value};
use spypaper_core::error::Error;
use spypaper_core::gamelang::{GameLang, Status};
use spypaper_core::players::{self, account_type, max_durability, offline_uuid, Account, Item, Place, Player};
use spypaper_core::plugins::read_name_list;
use spypaper_core::sanctions::{self, Kind};
use spypaper_core::skins::Skins;
use spypaper_core::{commands, homes, ServerProfile};
use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, UNIX_EPOCH};

/// `save-all flush` sonrası dosyaların yazılması için beklenen süre.
const FLUSH: Duration = Duration::from_millis(1500);
const HISTORY_DAYS: u32 = 30;
const LOG_ROWS: usize = 300;

fn account(uuid: &str) -> &'static str {
    match account_type(uuid) {
        Account::Premium => "premium",
        Account::Offline => "offline",
        Account::Unknown => "",
    }
}

fn all(slot: &Slot) -> Vec<Player> {
    let app = &slot.app;
    let online = if app.server.is_running() { app.online_players() } else { Vec::new() };
    let mut list = app.players().list(Some(&online));
    // Spypaper'ın kendi botları (bot adı + çevrimdışı UUID) oyuncu sayılmaz
    let bots = app.profile().get("bots");
    let bots: Vec<String> =
        bots.as_array().into_iter().flatten().filter_map(|b| b["name"].as_str()).map(str::to_lowercase).collect();
    list.retain(|p| !(bots.contains(&p.name.to_lowercase()) && p.uuid == offline_uuid(&p.name)));
    list
}

fn find(slot: &Slot, a: &Args) -> Res<Player> {
    match all(slot).into_iter().find(|p| p.uuid == a.text("uuid")) {
        Some(p) => Ok(p),
        None => fail("Oyuncu bulunamadı."),
    }
}

/// Çalışan sunucu oyuncu dosyalarını seyrek yazar: güncel veri için önce kaydettirilir.
fn flush(slot: &Slot) {
    if slot.app.server.is_running() && slot.app.server.send("save-all flush").is_ok() {
        thread::sleep(FLUSH);
    }
}

/// `fresh`: sunucuya önce kaydettir.
pub fn list(slot: &Slot, a: &Args) -> Value {
    if a.flag("fresh") {
        flush(slot);
    }
    let row = |p: &Player| {
        json!({"uuid": p.uuid, "name": p.name, "online": p.online, "account": account(&p.uuid),
            "bedrock": p.uuid.starts_with("00000000-0000-0000-")})
    };
    all(slot).iter().map(row).collect()
}

pub(crate) fn place(p: &Place) -> Value {
    json!({"dim": p.dimension, "x": p.x, "y": p.y, "z": p.z})
}

fn item(i: &Item, lang: &GameLang) -> Value {
    let names = |v: &[(String, i64)]| v.iter().map(|(e, l)| lang.enchant_name(e, *l)).collect::<Vec<_>>();
    json!({
        "id": i.id, "name": i.name, "count": i.count, "custom": i.custom_name, "enchants": names(&i.enchants),
        "stored": names(&i.stored), "trim": i.trim.as_ref().map(|(p, m)| lang.trim_text(p, m)), "damage": i.damage,
        "max": max_durability(&i.id), "color": i.color.map(|c| format!("#{:06X}", c & 0xFF_FFFF)),
        "unbreakable": i.unbreakable,
    })
}

pub(crate) fn lang_state(lang: &GameLang) -> Value {
    let status = match lang.status {
        Status::Ok => "ok",
        Status::English => "english",
        Status::Missing => "missing",
    };
    json!({"status": status, "code": lang.code})
}

/// Can, açlık, envanter ve konum; arayüz Java ve Bedrock oyuncusunu aynı bileşenlerle gösterir.
pub(crate) fn data(d: &players::Details, lang: &GameLang) -> Value {
    let slots = |v: &[(players::Slot, Item)]| -> Vec<Value> {
        v.iter()
            .map(|(s, i)| {
                json!([if let players::Slot::Number(n) = s { json!(n) } else { json!(s.label()) }, item(i, lang)])
            })
            .collect()
    };
    let worn = [players::Slot::Helmet, players::Slot::Chestplate, players::Slot::Leggings, players::Slot::Boots];
    let armor = worn.iter().zip(&d.armor).map(|(s, i)| json!([s.label(), i.as_ref().map(|i| item(i, lang))]));
    json!({
        "health": d.health, "absorption": d.absorption, "food": d.food, "armor_points": d.armor_points,
        "level": d.xp_level, "progress": d.xp_progress, "gamemode": d.gamemode, "inventory": slots(&d.inventory),
        "armor": armor.collect::<Vec<_>>(), "ender": slots(&d.ender),
        "offhand": d.offhand.iter().map(|i| json!([players::Slot::Offhand.label(), item(i, lang)])).collect::<Vec<_>>(),
        "pos": d.pos.as_ref().map(place), "death": d.last_death.as_ref().map(place),
    })
}

pub fn details(slot: &Slot, a: &Args) -> Res {
    let (app, p) = (&slot.app, find(slot, a)?);
    let lang = app.game_lang();
    let store = app.players();
    let data = store.details(&p, &lang).ok().map(|d| data(&d, &lang));
    let stats = store.stats(&p).map(|s| {
        let seen = s.last_seen.and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs());
        json!({"time": s.play_time_sec, "deaths": s.deaths, "mobs": s.mob_kills, "players": s.player_kills, "jumps": s.jumps,
            "walk": s.walk_cm / 100, "seen": seen})
    });
    Ok(json!({
        "uuid": p.uuid, "name": p.name, "online": p.online, "data": data, "stats": stats,
        "homes": home_list(app.profile(), &p.uuid), "max_homes": homes::MAX,
        "lang": lang_state(&lang),
    }))
}

/// Oturum geçmişi (günlük arşivlerinden, son 30 gün). Arşivleri okumak sürdüğü için ayrı istektir.
pub fn history(slot: &Slot, a: &Args) -> Res {
    let p = find(slot, a)?;
    let now = Local::now().naive_local();
    let h = slot.app.logs.lock().unwrap().player_history(&p.name, HISTORY_DAYS, now);
    let mut top: Vec<usize> = (0..24).filter(|i| h.hours[*i] > 0.0).collect();
    top.sort_by(|a, b| h.hours[*b].total_cmp(&h.hours[*a]));
    top.truncate(3);
    top.sort_unstable();
    let clock = |t: NaiveDateTime| t.format("%H:%M").to_string();
    let row = |(from, to): &(NaiveDateTime, Option<NaiveDateTime>)| {
        let secs = (to.unwrap_or(now) - *from).max(TimeDelta::zero()).num_seconds();
        json!([from.format("%d.%m.%Y").to_string(), clock(*from), to.map(clock), secs])
    };
    Ok(json!({
        "week": h.week, "month": h.period, "count": h.sessions.len(), "hours": top,
        "sessions": h.sessions.iter().take(15).map(row).collect::<Vec<_>>(),
        "locale": slot.app.player_locales.lock().unwrap().get(&p.name.to_lowercase()),
    }))
}

fn home_list(p: &ServerProfile, uuid: &str) -> Vec<Value> {
    homes::list(p, uuid)
        .iter()
        .map(|h| {
            let mut v = place(&h.place);
            v["name"] = h.name.clone().into();
            v
        })
        .collect()
}

pub fn home_add(slot: &Slot, a: &Args) -> Res {
    let (p, n) = (find(slot, a)?, |k: &str| a.0[k].as_f64().unwrap_or(f64::NAN));
    let at = Place { dimension: a.text("dim").into(), x: n("x"), y: n("y"), z: n("z") };
    homes::add(slot.app.profile(), &p.uuid, a.text("name"), at)?;
    Ok(json!(home_list(slot.app.profile(), &p.uuid)))
}

pub fn home_remove(slot: &Slot, a: &Args) -> Res {
    let p = find(slot, a)?;
    homes::remove(slot.app.profile(), &p.uuid, a.text("name"))?;
    Ok(json!(home_list(slot.app.profile(), &p.uuid)))
}

/// ±10.000 blok içinde rastgele noktalar.
fn points<const N: usize>() -> [(i32, i32); N] {
    let n = || i32::from_le_bytes(spypaper_core::random_bytes()).rem_euclid(20_001) - 10_000;
    std::array::from_fn(|_| (n(), n()))
}

pub fn act(slot: &Slot, a: &Args) -> Res {
    let p = find(slot, a)?;
    let n = p.name.as_str();
    let commands = match a.text("action") {
        "heal" => vec![players::heal(n)],
        "feed" => vec![players::feed(n)],
        "starve" => vec![players::starve(n)],
        "kill" => vec![players::kill(n)],
        "spawn" => vec![players::to_spawn(n)],
        "random" => players::random_teleport(n, &points::<4>()),
        "death" => {
            flush(slot);
            match slot.app.players().details(&p, &slot.app.game_lang()).ok().and_then(|d| d.last_death) {
                Some(at) => vec![players::teleport(n, &at)],
                None => return fail("Son ölüm noktası verisi bulunamadı."),
            }
        }
        "to" => {
            let target = a.text("target");
            if target.is_empty() || target.len() > 40 || target.starts_with('@') {
                return fail("Oyuncu bulunamadı.");
            }
            vec![players::teleport_to(n, target)]
        }
        "give" => {
            let (id, count) = (a.text("item"), a.int("amount").clamp(1, 6400) as u32);
            if id.is_empty() || !id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_') {
                return fail("Geçersiz değer.");
            }
            vec![players::give(n, id, count)]
        }
        "home" => match homes::list(slot.app.profile(), &p.uuid).iter().find(|h| h.name == a.text("name")) {
            Some(h) => vec![players::teleport(n, &h.place)],
            None => return fail("Ev bulunamadı."),
        },
        _ => return fail("Bilinmeyen istek."),
    };
    run_commands(slot, &commands, a.flag("confirmed"))
}

pub fn delete(slot: &Slot, a: &Args) -> Res {
    writable(slot.app.profile())?;
    let p = find(slot, a)?;
    if p.online {
        let text = "{name} şu an sunucuda. Önce oyundan çıkmasını bekle ya da at.";
        return Err(Error::new(text).with("name", p.name).into());
    }
    Ok(json!(slot.app.players().delete(&p)?))
}

pub fn items(slot: &Slot, a: &Args) -> Value {
    json!(slot.app.game_lang().search_items(a.text("q"), 100))
}

/// Konsolda yazılan komut için öneriler.
pub fn suggest(p: &Panel, slot: &Slot, a: &Args) -> Value {
    let bedrock = spypaper_core::bedrock::is_bedrock(&slot.app.profile().path());
    let mut players = slot.app.online_players();
    let known = if bedrock {
        let all = spypaper_core::bedrock_players::list(&slot.app.profile().path()).unwrap_or_default();
        all.into_iter().map(|x| x.name).collect()
    } else {
        all(slot).into_iter().map(|x| x.name).collect::<Vec<_>>()
    };
    for n in known {
        // adı bilinmeyen oyuncu ("Bilinmeyen (…)") komutta kullanılamaz
        if !n.contains(' ') && !players.contains(&n) {
            players.push(n);
        }
    }
    let lang = slot.app.game_lang();
    let items = |q: &str| {
        let q = q.strip_prefix("minecraft:").unwrap_or(q);
        lang.search_items(q, 300).into_iter().map(|(id, _)| format!("minecraft:{id}")).collect()
    };
    let text = a.0["text"].as_str().unwrap_or("");
    json!(commands::suggest(text, &commands::Context { bedrock, players, items: &items }, &p.lang().get()))
}

// ------------------------------------------------------------------ resimler
fn png(data: Vec<u8>) -> String {
    format!("data:image/png;base64,{}", STANDARD.encode(data))
}

/// Oyuncunun skin'i. `fetch` verilmezse ağa çıkılmaz ve `ask` ile indirilmesi gerekip gerekmediği söylenir.
pub fn skin(p: &Panel, s: &ServerProfile, a: &Args) -> Value {
    let (uuid, skins) = (a.text("uuid"), Skins::new(&p.0.base));
    let custom = s.get("skin_overrides")[uuid.replace('-', "")].as_str().map(str::to_owned);
    let allowed = p.settings().get("player_heads").as_bool().unwrap_or(true);
    if a.flag("fetch") && allowed {
        return json!({"png": skins.fetch(&p.net(), uuid, a.text("name"), custom.as_deref()).map(png), "ask": false});
    }
    let (old, ask) = skins.cached(uuid, custom.as_deref());
    json!({"png": old.map(png), "ask": ask && allowed})
}

/// Eşya ikonunun aranacağı adlar; bloklarda yan ya da üst yüz de olur.
fn icon_files(id: &str) -> Vec<PathBuf> {
    let mut v = vec![Path::new("items").join(id), Path::new("item").join(id), Path::new("block").join(id)];
    let block = |n: String| Path::new("block").join(n);
    v.extend(["_side", "_front", "_top", "_0", "_bottom"].map(|s| block(format!("{id}{s}"))));
    let parts = ["_stairs", "_slab", "_wall", "_fence_gate", "_fence", "_button", "_pressure_plate"];
    if let Some(b) = parts.iter().find_map(|s| id.strip_suffix(s)) {
        v.extend([b.to_owned(), format!("{b}s"), format!("{b}_planks"), b.replace("brick", "bricks")].map(block));
    }
    if let Some(b) = id.strip_suffix("_wood") {
        v.push(block(format!("{b}_log")));
    }
    v
}

/// Kullanıcının kendi oyunundan hazırlattığı ikonlar (Icons/); yoksa o eşya sonuçta bulunmaz.
pub fn icons(p: &Panel, slot: &Slot, a: &Args) -> Value {
    let (base, server) = (&p.0.base, slot.app.profile().path());
    let dirs = [Some(base.as_path()), base.parent(), Some(server.as_path())];
    let dirs: Vec<PathBuf> = dirs.into_iter().flatten().map(|d| d.join("Icons")).filter(|d| d.is_dir()).collect();
    let safe =
        |id: &&str| !id.is_empty() && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    let mut out = Map::new();
    for id in a.0["ids"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(safe).take(300) {
        let files = if a.flag("hud") { vec![Path::new("hud").join(id)] } else { icon_files(id) };
        let all = dirs.iter().flat_map(|d| files.iter().map(|f| d.join(f).with_extension("png")));
        let found = all.into_iter().filter_map(|f| fs::read(f).ok()).find(|d| d.len() < 200_000);
        out.extend(found.map(|d| (id.to_owned(), png(d).into())));
    }
    Value::Object(out)
}

// ------------------------------------------------------------------ Whitelist & Ban
pub fn admin(slot: &Slot) -> Value {
    let path = slot.app.profile().path();
    let names = |f: &str| read_name_list(&path, f);
    let log: Vec<Value> = slot.app.sanctions.entries().into_iter().rev().take(LOG_ROWS).collect();
    json!({"whitelist": names("whitelist.json"), "banned": names("banned-players.json"), "ops": names("ops.json"), "log": log})
}

/// Uyarı, atma ve ban: komut gönderilir, sicile yazılır. `{"warnings": n}`
pub fn punish(slot: &Slot, a: &Args) -> Res {
    let (player, reason, seconds) = (sanctions::player_name(a.text("name"))?, a.text("reason"), a.int("seconds"));
    let Some(mut kind) = Kind::from_key(a.text("kind")) else { return fail("Geçersiz değer.") };
    if kind == Kind::Ban && seconds > 0 {
        kind = Kind::TempBan;
    }
    if kind == Kind::Warn && reason.is_empty() {
        return fail("Uyarı için bir neden yaz.");
    }
    let command = sanctions::command(kind, player, reason, slot.app.lang())?;
    let r = run_commands(slot, &[command], a.flag("confirmed"))?;
    if r.get("sent").is_none() {
        return Ok(r);
    }
    let log = &slot.app.sanctions;
    log.record(kind, player, reason, seconds.clamp(0, 10 * 365 * 86400), Local::now().naive_local())?;
    Ok(json!({"sent": true, "warnings": log.warnings(player)}))
}

pub fn access(slot: &Slot, a: &Args) -> Res {
    let n = sanctions::player_name(a.text("name"))?;
    let verb = match a.text("what") {
        v @ ("whitelist add" | "whitelist remove" | "op" | "deop") => v,
        _ => return fail("Geçersiz değer."),
    };
    run_commands(slot, &[format!("{verb} {n}")], a.flag("confirmed"))
}
