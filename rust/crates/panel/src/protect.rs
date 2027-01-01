//! Hile Koruması sayfası.
use crate::call::{fail, writable, Args, Res};
use crate::mods::{about, stopped};
use crate::slot::Slot;
use crate::Panel;
use serde_json::{json, Value};
use spypaper_core::error::Error;
use spypaper_core::guard::{self, Settings};
use spypaper_core::packhost::{share, PACK};
use spypaper_core::{detect, ServerProfile};
use std::path::PathBuf;
use std::sync::Arc;

/// Anti-hile eklentisi yalnızca eklentili (modsuz) sunucularda.
fn plugins(slot: &Slot) -> Option<PathBuf> {
    (!detect::is_modded(&slot.app.profile().path())).then(|| slot.app.plugins.folder())
}

/// Kaynak paketi Spypaper tarafından paylaşılıyor mu?
fn shared(p: &ServerProfile) -> bool {
    p.get("content_share")["enabled"] == true && p.path().join(PACK).is_file()
}

pub fn load(slot: &Slot) -> Value {
    let p = slot.app.profile();
    let (s, x) = (Settings::of(p), guard::xray_state(&p.path()));
    let ac = plugins(slot).map(|f| guard::anticheat(&f));
    json!({
        "allow": s.on("allow_cheats"),
        "xray": {"on": s.on("xray"), "engine": s.number("xray_engine"), "file": x.map(|x| json!([x.on, x.engine, x.weak]))},
        "op": s.on("op"),
        "allowed": s.allowed(),
        "modded": ac.is_none(),
        "anticheat": ac.flatten(),
        "captcha": {"on": s.on("captcha"), "ready": shared(p), "grace": s.number("captcha_grace"), "skip_bedrock": s.on("captcha_skip_bedrock")},
        "verified": slot.app.guard.verified(),
        "events": slot.app.guard.events(),
    })
}

/// "Bu sunucuda hilelere izin ver": dosyada yapılan değişiklikler de geri alınır, kapatılınca yeniden uygulanır.
pub fn allow(slot: &Slot, a: &Args) -> Res {
    let p = slot.app.profile();
    writable(p)?;
    let (s, on) = (Settings::of(p), a.flag("on"));
    let folder = plugins(slot).filter(|f| s.on("combat") && guard::anticheat(f).is_some());
    if let Some(f) = &folder {
        stopped(slot)?;
        guard::set_anticheat(f, !on)?;
    }
    if s.on("xray") && guard::xray_state(&p.path()).is_some() {
        let undo = guard::set_xray(&p.path(), !on, s.number("xray_engine"), s.value("xray_undo"))?;
        guard::set(p, &[("xray_undo", undo)])?;
    }
    guard::set(p, &[("allow_cheats", on.into())])?;
    Ok(load(slot))
}

pub fn xray(slot: &Slot, a: &Args) -> Res {
    let p = slot.app.profile();
    writable(p)?;
    let (on, engine) = (a.flag("on"), if a.int("engine") == 2 { 2 } else { 1 });
    let undo = guard::set_xray(&p.path(), on, engine, Settings::of(p).value("xray_undo"))?;
    guard::set(p, &[("xray", on.into()), ("xray_engine", engine.into()), ("xray_undo", undo)])?;
    Ok(load(slot))
}

/// Açılırken şu anki OP'lar izinli sayılır.
pub fn op(slot: &Slot, a: &Args) -> Res {
    writable(slot.app.profile())?;
    if a.flag("on") {
        slot.app.guard.allow_current()?;
    }
    guard::set(slot.app.profile(), &[("op", a.flag("on").into())])?;
    Ok(load(slot))
}

/// İzinli OP listesi. `do`: add | remove | current
pub fn ops(slot: &Slot, a: &Args) -> Res {
    let p = slot.app.profile();
    writable(p)?;
    let (name, mut list) = (a.text("name"), Settings::of(p).allowed());
    if a.text("do") == "current" {
        slot.app.guard.allow_current()?;
        return Ok(load(slot));
    }
    list.retain(|n| !n.eq_ignore_ascii_case(name));
    if a.text("do") == "add" {
        if !guard::valid_name(name) {
            return Err(Error::new("Geçersiz oyuncu adı: {name}").with("name", name).into());
        }
        list.push(name.to_owned());
    }
    guard::set(p, &[("op_allowed", json!(list))])?;
    Ok(load(slot))
}

/// GrimAC'ı Modrinth'ten kurar. Sonuç: `{"files": […], "missing": […]}`
pub fn install(p: &Panel, slot: &Arc<Slot>) -> Res {
    writable(slot.app.profile())?;
    stopped(slot)?;
    if plugins(slot).is_none() {
        return fail("Modlu sunucularda kullanılamaz (yalnızca Paper, Purpur ve Spigot).");
    }
    let slot = slot.clone();
    Ok(p.job(move |p, job| {
        let b = about(&slot);
        let loaders: Vec<String> = b.loaders.iter().map(|l| (*l).to_owned()).collect();
        let folder = slot.app.plugins.folder();
        let r = guard::install_anticheat(&p.net(), &folder, &loaders, &b.mc, &mut |a, b| job.progress(a, b))?;
        guard::set(slot.app.profile(), &[("combat", true.into())])?;
        Ok(json!({"files": r.files, "missing": r.missing}))
    }))
}

pub fn toggle(slot: &Slot) -> Res {
    writable(slot.app.profile())?;
    stopped(slot)?;
    let folder = plugins(slot);
    let Some((f, (_, on))) = folder.and_then(|f| guard::anticheat(&f).map(|a| (f, a))) else {
        return fail("Kurulu değil.");
    };
    guard::set_anticheat(&f, !on)?;
    guard::set(slot.app.profile(), &[("combat", (!on).into())])?;
    Ok(load(slot))
}

pub fn captcha(panel: &Panel, slot: &Slot, a: &Args) -> Res {
    let p = slot.app.profile();
    writable(p)?;
    let on = a.flag("on");
    if on {
        if !shared(p) {
            return fail("Önce İçerik Editörü'nde paketleri oluştur ve Paylaşım'ı aç.");
        }
        guard::stamp_pack(&p.path().join(PACK))?; // herkes paketi bir kez yeniden indirsin
    }
    guard::set(p, &[("captcha", on.into())])?;
    share(p, &panel.0.packs, true)?;
    Ok(load(slot))
}

pub fn options(slot: &Slot, a: &Args) -> Res {
    writable(slot.app.profile())?;
    let grace = a.int("grace").clamp(5, 120);
    let skip = a.flag("skip_bedrock");
    guard::set(slot.app.profile(), &[("captcha_grace", grace.into()), ("captcha_skip_bedrock", skip.into())])?;
    Ok(load(slot))
}

/// Oyuncuyu elle doğrular ya da (`on: false`) doğrulamasını kaldırır.
pub fn verify(slot: &Slot, a: &Args) -> Res {
    writable(slot.app.profile())?;
    if a.flag("on") {
        slot.app.guard.verify(a.text("name"))?;
    } else {
        slot.app.guard.unverify(a.text("name"))?;
    }
    Ok(load(slot))
}
