//! Sunucunun kopyası (klon) ve sunucu şablonu.
use crate::call::{clean_path, fail, writable, Args, Res};
use crate::slot::Slot;
use crate::Panel;
use serde_json::json;
use spypaper_core::error::Error;
use spypaper_core::template::{self, Template};
use spypaper_core::{clone, detect, random_bytes};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Önerilen klasör ve dünyanın boyutu.
pub fn clone_info(slot: &Slot) -> Res {
    let path = slot.app.profile().path();
    let base = path.to_string_lossy().trim_end_matches(['/', '\\']).to_owned();
    let free = (1..).map(|n| if n == 1 { format!("{base}-kopya") } else { format!("{base}-kopya{n}") });
    let dest = free.into_iter().find(|p| !Path::new(p).exists());
    Ok(json!({"dest": dest, "world": clone::world_size(&path, &slot.app.properties().level_name()?)}))
}

/// İşin sonucu: yeni sunucunun özeti.
pub fn clone_server(p: &Panel, slot: &Arc<Slot>, a: &Args) -> Res {
    let (name, dest) = (a.text("name").to_owned(), clean_path(a.text("path")));
    if name.is_empty() || dest.is_empty() {
        return fail("Ad ve klasör boş olamaz.");
    }
    let (slot, world) = (slot.clone(), a.flag("world"));
    Ok(p.job(move |p, job| {
        let old = slot.app.profile();
        let others: Vec<PathBuf> = p.settings().servers().iter().map(|s| s.path()).collect();
        let level = slot.app.properties().level_name()?;
        // açık sunucunun dünyası yarım kopyalanmasın
        let _pause = spypaper_core::backup::SavePause::begin(&slot.app.server);
        clone::clone(&old.path(), Path::new(&dest), &level, world, &others, &mut |a, b| job.progress(a, b))?;
        let new = p.settings().add_server(&dest, &name)?;
        for (k, v) in clone::settings(&old.all()) {
            new.set(&k, v)?;
        }
        p.slot(&new);
        p.servers_changed();
        Ok(json!({"server": p.summary(&new)}))
    }))
}

// ------------------------------------------------------------------ şablon
fn about(slot: &Slot) -> (String, String, bool) {
    let path = slot.app.profile().path();
    let sw = detect::software(&path);
    (sw.name, sw.version, detect::is_modded(&path))
}

/// Seçilen klasöre yazar. İşin sonucu: `{"file": yol, "plugins": n, "known": n, "files": n}`
pub fn template_save(p: &Panel, slot: &Arc<Slot>, a: &Args) -> Res {
    let name = slot.app.profile().name();
    let safe: String = name.chars().filter(|c| c.is_alphanumeric() || " -_".contains(*c)).collect();
    let safe = if safe.trim().is_empty() { "server" } else { safe.trim() };
    let folder = PathBuf::from(clean_path(a.text("folder")));
    if !folder.is_dir() {
        return fail("Klasör bulunamadı");
    }
    let names = (1..).map(|n| if n == 1 { safe.to_owned() } else { format!("{safe} ({n})") });
    let dest = names.into_iter().map(|n| folder.join(n + template::EXT)).find(|p| !p.exists()).unwrap_or_default();
    let slot = slot.clone();
    Ok(p.job(move |p, _| {
        let (software, mc, modded) = about(&slot);
        let b = template::About { software: &software, mc: &mc, modded };
        let r = template::export(&p.net(), slot.app.profile(), &b, &dest)?;
        Ok(json!({"file": dest, "plugins": r.plugins, "known": r.known, "files": r.files}))
    }))
}

fn stored(p: &Panel, id: &str) -> Res<PathBuf> {
    if id.len() != 16 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return fail("Dosya bulunamadı.");
    }
    Ok(p.base().join("cache").join("uploads").join(format!("{id}{}", template::EXT)))
}

/// Gönderilen şablon bir kenara konur ve özeti döner; `template_apply` onu uygular.
pub(crate) fn template_upload(p: &Panel, slot: &Slot, body: &mut dyn Read) -> Res {
    let id: String = random_bytes::<8>().iter().map(|b| format!("{b:02x}")).collect();
    let file = stored(p, &id)?;
    let folder = file.parent().unwrap_or(p.base());
    let _ = fs::remove_dir_all(folder); // uygulanmadan bırakılmış eskiler
    fs::create_dir_all(folder).map_err(|e| Error::new("İşlem başarısız: {e}").with("e", e))?;
    let wrong = "Bu dosya bir Spypaper sunucu şablonu değil.";
    let read = crate::mods::save_zip(&file, body, wrong).and_then(|()| Ok(Template::open(&file)?.summary()));
    if read.is_err() {
        let _ = fs::remove_file(&file);
    }
    let (software, mc, _) = about(slot);
    Ok(json!({"id": id, "about": read?, "here": [software, mc]}))
}

pub fn template_apply(p: &Panel, slot: &Arc<Slot>, a: &Args) -> Res {
    writable(slot.app.profile())?;
    if slot.app.server.is_running() {
        return fail("Şablonu uygulamadan önce sunucuyu durdur.");
    }
    let (file, slot) = (stored(p, a.text("id"))?, slot.clone());
    Ok(p.job(move |p, job| {
        let (_, _, modded) = about(&slot);
        let r = Template::open(&file)?.apply(&p.net(), slot.app.profile(), modded, &mut |i, n| {
            job.step(i, n);
            job.alive()
        })?;
        let _ = fs::remove_file(&file);
        p.servers_changed();
        Ok(json!({"props": r.props, "files": r.files, "installed": r.installed.len(), "missing": r.missing}))
    }))
}
