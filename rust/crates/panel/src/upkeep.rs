//! Bakım & Yedek sayfası: bakım modu ve planı, dünya yedekleri, Chunky ile ön yükleme.
use crate::call::{fail, run_commands, writable, Args, Res};
use crate::mods::about;
use crate::slot::Slot;
use crate::Panel;
use chrono::{DateTime, Local, NaiveDateTime};
use serde_json::{json, Value};
use spypaper_core::backup::{BackupFile, SavePause};
use spypaper_core::error::Error;
use spypaper_core::gdrive::Upload;
use spypaper_core::maintenance::Plan;
use spypaper_core::pregen::{self, Stage};
use spypaper_core::scheduler::local_now;
use spypaper_core::worldborder::{self, MAX_COORD};
use spypaper_core::{bedrock, modrinth};
use std::path::Path;
use std::sync::Arc;

/// Dünya sınırı hiç değiştirilmemişse 60 milyon bloktur; bundan büyüğü ön yükleme için anlamsız.
const BIG_BORDER: f64 = 1_000_000.0;

pub(crate) fn file_name(p: &Path) -> String {
    p.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

pub(crate) fn backups(slot: &Slot) -> Vec<Value> {
    let row = |b: BackupFile| {
        let at: DateTime<Local> = b.modified.into();
        json!({"name": b.name, "size": b.size, "date": at.format("%d.%m.%Y %H:%M").to_string()})
    };
    slot.app.backups().list().into_iter().map(row).collect()
}

fn short(t: NaiveDateTime) -> String {
    t.format("%d.%m %H:%M").to_string()
}

pub fn load(slot: &Slot) -> Value {
    let (m, now, path) = (&slot.app.maintenance, local_now(), slot.app.profile().path());
    let next = m.next_start(now);
    let border = slot.app.properties().level_name().ok().and_then(|l| worldborder::saved(&path, &l));
    let p = slot.app.pregen.get();
    json!({
        "active": m.active(),
        "until": m.until().map(short),
        "next": next.map(short),
        "left": next.map(|t| (t - now).num_seconds()),
        "plan": m.plan().to_value(),
        "bedrock": bedrock::is_bedrock(&path),
        "folder": slot.app.backups().folder(),
        "backups": backups(slot),
        "border": border.filter(|b| b.size <= BIG_BORDER).map(|b| [b.x, b.z, b.size / 2.0]),
        "pregen": {
            "has": pregen::installed(&slot.app.plugins.folder()),
            "stage": p.stage.as_str(),
            "percent": p.percent,
            "eta": p.eta,
            "rate": p.rate,
            "auto": p.auto_pause,
            "waiting": p.waiting,
        },
    })
}

pub fn maintenance(slot: &Slot, a: &Args) -> Res {
    writable(slot.app.profile())?;
    let m = &slot.app.maintenance;
    if a.flag("on") {
        m.enable_now()?;
        m.backup_in_background();
    } else {
        m.disable()?;
    }
    Ok(load(slot))
}

pub fn save_plan(slot: &Slot, a: &Args) -> Res {
    writable(slot.app.profile())?;
    let plan = Plan::from_value(&a.0["plan"]);
    if plan.enabled && plan.days.is_empty() {
        return fail("En az bir gün seç.");
    }
    slot.app.maintenance.set_plan(&plan)?;
    Ok(load(slot))
}

/// Yedek alır. İşin sonucu: `{"file": ad, "skipped": okunamayan dosya sayısı, "pruned": silinen eski yedek sayısı}`
pub fn backup(p: &Panel, slot: &Arc<Slot>) -> Res {
    let slot = slot.clone();
    Ok(p.job(move |_, job| {
        let app = &slot.app;
        let keep = app.profile().get("backup_keep").as_i64().unwrap_or(0).max(0) as usize;
        let _pause = SavePause::begin(&app.server);
        let r = app.backups().create("world_backup", keep, |i, n| job.step(i, n))?;
        Ok(json!({"file": file_name(&r.path), "skipped": r.skipped.len(), "pruned": r.pruned.len()}))
    }))
}

/// `do`: start | pause | resume | cancel | auto. Komutlar güvenli moddan geçer.
pub fn pregen(slot: &Slot, a: &Args) -> Res {
    let g = &slot.app.pregen;
    let commands: Vec<String> = match a.text("do") {
        "auto" => {
            g.set_auto_pause(a.flag("on"));
            return Ok(json!({"sent": true}));
        }
        "start" => {
            let level = slot.app.properties().level_name()?;
            let software = spypaper_core::detect::software(&slot.app.profile().path()).name;
            let Some(world) = pregen::world_name(&software, &level, a.text("dim")) else {
                return fail("Geçersiz değer.");
            };
            let [x, z] = ["x", "z"].map(|k| a.int(k).clamp(-(MAX_COORD as i64), MAX_COORD as i64));
            pregen::start_commands(&world, x, z, a.int("radius").clamp(100, 100_000))
        }
        "pause" => vec!["chunky pause".into()],
        "resume" => vec!["chunky continue".into()],
        "cancel" => vec!["chunky cancel".into(), "chunky confirm".into()],
        _ => return fail("Bilinmeyen istek."),
    };
    let r = run_commands(slot, &commands, a.flag("confirmed"))?;
    if r["sent"] == true {
        g.set(match a.text("do") {
            "pause" => Stage::Paused,
            "cancel" => Stage::Idle,
            _ => Stage::Running,
        });
    }
    Ok(r)
}

/// Sunucuya uygun Chunky'yi kurar. İşin sonucu dosya adıdır.
pub fn pregen_install(p: &Panel, slot: &Arc<Slot>) -> Res {
    writable(slot.app.profile())?;
    let b = about(slot);
    if b.mc.is_empty() {
        return fail("Önce sunucuyu bir kez başlat (sürüm bilgisi gerekiyor).");
    }
    let slot = slot.clone();
    Ok(p.job(move |p, job| {
        let (net, loaders) = (p.net(), b.loaders.iter().map(|l| (*l).to_owned()).collect::<Vec<_>>());
        let find = |mc: &str| modrinth::versions(&net, pregen::PROJECT, &loaders, mc);
        let mut all = find(&b.mc)?;
        if all.is_empty() {
            all = find("")?; // yeni Minecraft sürümü henüz listede yoksa en son Chunky
        }
        let Some(v) = all.iter().find(|v| v.kind == "release").or(all.first()) else {
            let e = Error::new("Bu sunucu için uygun Chunky sürümü bulunamadı ({soft} {mc}).");
            return Err(e.with("soft", b.loaders.join("/")).with("mc", &b.mc).into());
        };
        let folder = slot.app.plugins.folder();
        modrinth::install(&net, &folder, v, &loaders, &b.mc, &mut |a, b| job.progress(a, b))?;
        Ok(json!(v.file))
    }))
}

// ------------------------------------------------------------------ Google Drive
pub fn cloud(p: &Panel, slot: &Slot) -> Value {
    let (d, lang, s) = (&p.0.drive, p.lang(), slot.app.profile());
    let account = d.account();
    let last = d.upload_of(s.id()).map(|u| match u {
        Upload::Running { file, sent, total } => {
            json!({"state": "uploading", "text": file, "sent": sent, "total": total})
        }
        Upload::Done(file) => json!({"state": "ok", "text": file}),
        Upload::Failed(e) => json!({"state": "error", "text": lang.text(&e)}),
    });
    json!({
        "configured": d.configured(),
        "on": s.get("cloud_backup") == true && account.is_some(),
        "account": account,
        "waiting": d.waiting(),
        "error": d.error().map(|e| lang.text(&e)),
        "last": last,
    })
}

/// `do`: on (`on`) | link → `{"url"}` | paste (`address`) | cancel | unlink
pub fn cloud_set(p: &Panel, slot: &Slot, a: &Args) -> Res {
    let (d, s) = (&p.0.drive, slot.app.profile());
    match a.text("do") {
        "on" => {
            writable(s)?;
            if a.flag("on") && d.account().is_none() {
                return fail("Google Drive bağlı değil.");
            }
            s.set("cloud_backup", a.flag("on"))?;
        }
        "link" => {
            let texts = ["Spypaper bağlandı. Bu sekmeyi kapatabilirsin.", "Bağlantı iptal edildi."];
            let server = s.clone();
            let url = d.link(&p.net(), texts.map(|t| p.lang().t(t)), move || {
                let _ = server.set("cloud_backup", true);
            })?;
            return Ok(json!({"url": url}));
        }
        "paste" => d.paste(&p.net(), a.text("address"))?,
        "cancel" => d.cancel(),
        "unlink" => {
            d.unlink(&p.net());
            s.set("cloud_backup", false)?;
        }
        _ => return fail("Geçersiz değer."),
    }
    Ok(cloud(p, slot))
}
