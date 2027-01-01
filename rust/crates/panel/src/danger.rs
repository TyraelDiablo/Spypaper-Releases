//! Tehlikeli Bölge: PIN'le (yoksa sunucunun adı yazılarak) açılır, 5 dakika işlem yapılmazsa ya da sayfadan çıkılınca
//! kilitlenir. Her işlem ayrıca sunucunun adı yazılarak onaylanır. Kilit ve onay arayüze bırakılmaz, burada denetlenir.
use crate::call::{fail, writable, Args, Res};
use crate::slot::Slot;
use crate::upkeep::{backups, file_name};
use crate::{maps, Panel, Session};
use serde_json::{json, Value};
use spypaper_core::danger::{Area, Deleted, Dimension, Parts, Seed};
use spypaper_core::error::Error;
use spypaper_core::maps::Source;
use spypaper_core::{bedrock, safemode, ServerProfile};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const OPEN_FOR: Duration = Duration::from_secs(5 * 60);

fn pin(p: &ServerProfile) -> String {
    let pin = p.text("pin_hash");
    if pin.is_empty() {
        p.text("danger_pin_hash")
    } else {
        pin
    }
}

/// Kilit açıksa süresini yeniler.
fn is_open(session: &Mutex<Session>, p: &ServerProfile) -> bool {
    let mut s = session.lock().unwrap();
    let open = s.danger.get(p.id()).is_some_and(|t| t.elapsed() < OPEN_FOR);
    if open {
        s.danger.insert(p.id().to_owned(), Instant::now());
    } else {
        s.danger.remove(p.id());
    }
    open
}

pub fn lock(session: &Mutex<Session>, p: &ServerProfile) -> Res {
    session.lock().unwrap().danger.remove(p.id());
    Ok(Value::Null)
}

pub fn unlock(panel: &Panel, session: &Mutex<Session>, p: &ServerProfile, a: &Args) -> Res {
    let stored = pin(p);
    if stored.is_empty() {
        if a.text("answer") != p.name().trim() {
            return fail("Sunucu adı eşleşmiyor.");
        }
    } else {
        let typed = a.text("answer").to_owned();
        panel.guess(|| {
            let ok = safemode::verify_pin(&typed, &stored);
            ok.then_some(()).ok_or_else(|| Error::new("PIN yanlış."))
        })?;
    }
    session.lock().unwrap().danger.insert(p.id().to_owned(), Instant::now());
    Ok(Value::Null)
}

/// Kilitliyse yalnızca ne sorulacağı döner.
pub fn load(session: &Mutex<Session>, p: &ServerProfile, slot: &Slot) -> Value {
    let pin = !pin(p).is_empty();
    if !is_open(session, p) {
        return json!({"open": false, "pin": pin});
    }
    json!({
        "open": true,
        "pin": pin,
        "bedrock": bedrock::is_bedrock(&p.path()),
        "backups": backups(slot),
        "recycle": cfg!(windows),
    })
}

fn opened(session: &Mutex<Session>, p: &ServerProfile) -> Res<()> {
    if !is_open(session, p) {
        return fail("Tehlikeli Bölge kilitli. Kilidi yeniden aç.");
    }
    Ok(())
}

/// Yedekte verisi bulunan oyuncular: `[[uuid, ad], …]`
pub fn players(session: &Mutex<Session>, p: &ServerProfile, slot: &Slot, a: &Args) -> Res {
    opened(session, p)?;
    let names = slot.app.players().names();
    let all = slot.app.danger().backup_players(a.text("file"))?;
    let row = |u: String| {
        let short = || format!("{}…", u.chars().take(8).collect::<String>());
        let name = names.get(&spypaper_core::players::hyphenate(&u)).cloned().unwrap_or_else(short);
        json!([u, name])
    };
    Ok(all.into_iter().map(row).collect())
}

fn dimension(s: &str) -> Res<Dimension> {
    Ok(match s {
        "overworld" => Dimension::Overworld,
        "nether" => Dimension::Nether,
        "end" => Dimension::End,
        _ => return fail("Geçersiz değer."),
    })
}

fn dimensions(a: &Args) -> Res<Vec<Dimension>> {
    a.0["dims"].as_array().into_iter().flatten().map(|d| dimension(d.as_str().unwrap_or(""))).collect()
}

enum Op {
    Reset(Vec<Dimension>, Seed),
    Restore(String),
    RestoreParts(String, Parts),
    Players,
    Map(Source),
    TrimPreview(u32, u32),
    Trim(u32, u32),
    Delete,
}

fn mc(slot: &Slot) -> String {
    let p = slot.app.profile();
    spypaper_core::software::installed(&p.path(), &p.text("jar_name")).version
}

fn parse(panel: &Panel, slot: &Slot, a: &Args) -> Res<Op> {
    let trim = || (a.int("minutes").clamp(1, 600) as u32, a.int("radius").clamp(0, 100_000) as u32);
    let file = a.text("file").to_owned();
    Ok(match a.text("op") {
        "reset" => {
            let dims = dimensions(a)?;
            if dims.is_empty() {
                return fail("En az bir boyut seç.");
            }
            let seed = match a.text("seed_mode") {
                "random" => Seed::Random,
                "keep" => Seed::Keep,
                "custom" if a.text("seed").is_empty() => return fail("Seed yaz ya da Rastgele seed seç."),
                "custom" => Seed::Custom(a.text("seed").to_owned()),
                _ => return fail("Geçersiz değer."),
            };
            Op::Reset(dims, seed)
        }
        "restore" => match a.text("mode") {
            "all" => Op::Restore(file),
            "parts" => {
                // boş liste bütün oyuncular demektir
                let players = a.flag("players").then(|| match a.text("player") {
                    "" => Vec::new(),
                    u => vec![u.to_owned()],
                });
                let parts = Parts { dimensions: dimensions(a)?, players, area: None };
                if parts.dimensions.is_empty() && parts.players.is_none() {
                    return fail("En az bir parça seç.");
                }
                Op::RestoreParts(file, parts)
            }
            "area" => {
                let at = |k: &str| a.int(k).clamp(-30_000_000, 30_000_000);
                let dimension = dimension(a.text("dim"))?;
                let area = Area { dimension, x: at("x"), z: at("z"), radius: a.int("radius").clamp(16, 20_000) };
                Op::RestoreParts(file, Parts { area: Some(area), ..Parts::default() })
            }
            _ => return fail("Geçersiz değer."),
        },
        "players" => Op::Players,
        "map" => Op::Map(maps::source(panel, &a.0["map"], &mc(slot))?),
        "trim_preview" => {
            let (m, r) = trim();
            Op::TrimPreview(m, r)
        }
        "trim" => {
            let (m, r) = trim();
            Op::Trim(m, r)
        }
        "delete" => Op::Delete,
        _ => return fail("Bilinmeyen istek."),
    })
}

/// İşlemi başlatır. `name`: kullanıcının onay için yazdığı sunucu adı (önizlemede istenmez).
pub fn act(session: &Mutex<Session>, panel: &Panel, p: &ServerProfile, slot: &Arc<Slot>, a: &Args) -> Res {
    opened(session, p)?;
    writable(p)?;
    let op = parse(panel, slot, a)?;
    if !matches!(op, Op::TrimPreview(..)) && a.text("name") != p.name().trim() {
        return fail("Yazdığın ad sunucunun adıyla aynı değil. İşlem yapılmadı.");
    }
    if slot.app.server.is_running() {
        return fail("Önce sunucuyu durdur.");
    }
    let (slot, p, backup) = (slot.clone(), p.clone(), a.flag("backup"));
    Ok(panel.job(move |panel, job| {
        let (d, step) = (slot.app.danger(), |i: usize, n: usize| job.step(i, n));
        let saved = |b: Option<std::path::PathBuf>| b.map(|b| file_name(&b));
        Ok(match op {
            Op::Reset(dims, seed) => {
                let (gone, bk) = d.reset_world(&dims, seed, backup)?;
                json!({"n": gone.len(), "backup": saved(bk)})
            }
            Op::Restore(file) => {
                let (dirs, bk) = d.restore(&file, backup, step)?;
                json!({"dirs": dirs, "backup": saved(bk)})
            }
            Op::RestoreParts(file, parts) => {
                let (n, bk) = d.restore_partial(&file, &parts, backup, step)?;
                json!({"n": n, "backup": saved(bk)})
            }
            Op::Map(map) => {
                let (net, lang) = (panel.net(), panel.lang().get());
                let lang = lang.lang();
                let r = d.replace_world(&net, &map, lang, &mut |a, b| job.progress(a, b))?;
                json!({"moved": r.moved, "settings": r.settings})
            }
            Op::Players => json!({"n": d.reset_players()?.len()}),
            Op::TrimPreview(minutes, radius) => {
                let r = d.trim_preview(minutes, radius, step)?;
                json!({"n": r.chunks, "total": r.total, "free": r.free})
            }
            Op::Trim(minutes, radius) => {
                let (n, free, bk) = d.trim(minutes, radius, backup, step)?;
                json!({"n": n, "free": free, "backup": saved(bk)})
            }
            Op::Delete => {
                let how = d.delete_server(panel.base())?;
                panel.forget(&p)?;
                json!({"recycled": how == Deleted::Recycled})
            }
        })
    }))
}
