//! Mod Dil Dosyaları sayfası ve Oyun Dosyaları penceresi.
use crate::call::{clean_path, fail, writable, Args, Res};
use crate::slot::Slot;
use crate::Panel;
use serde_json::{json, Value};
use spypaper_core::gamefiles::{self, Job};
use spypaper_core::modlang::{self, LangFile, Mod, Texts};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// Minecraft dil kodu (`tr_tr`): dosya adı olarak kullanılır.
fn code(a: &Args) -> Res<String> {
    let c = a.text("lang").to_lowercase();
    let ok = (2..=12).contains(&c.len()) && c.bytes().all(|b| b.is_ascii_lowercase() || b == b'_');
    if ok {
        Ok(c)
    } else {
        fail("Geçersiz değer.")
    }
}

/// Mod klasörü (ayardaki ya da sunucunun `mods`u) ve eklenti klasörü.
fn folders(slot: &Slot) -> [PathBuf; 2] {
    let p = slot.app.profile();
    let own = p.text("mods_folder");
    [if own.is_empty() { p.path().join("mods") } else { PathBuf::from(own) }, p.path().join("plugins")]
}

/// `folder` verilirse mod klasörü olarak kaydedilir (boş: varsayılan).
pub fn scan(slot: &Slot, a: &Args) -> Res {
    let (p, lang) = (slot.app.profile(), code(a)?);
    if let Some(f) = a.0["folder"].as_str().map(clean_path) {
        let own = Path::new(&f);
        let usual = f.is_empty() || [p.path().join("mods"), p.path().join("plugins")].iter().any(|d| d == own);
        if !usual && !(own.is_absolute() && own.is_dir()) {
            return fail("Klasör bulunamadı");
        }
        p.set("mods_folder", if usual { "" } else { f.as_str() })?;
    }
    let all = folders(slot);
    let row = |m: Mod| {
        json!({"path": m.path, "name": m.name, "jar": m.jar(), "error": m.error, "missing": m.missing,
            "files": m.files.iter().map(|f| &f.label).collect::<Vec<_>>()})
    };
    let found = all.iter().any(|d| d.is_dir());
    let list: Vec<Value> = modlang::scan(&all, &lang).into_iter().map(row).collect();
    Ok(json!({"folder": all[0], "found": found, "list": list}))
}

/// Yalnızca bu sunucunun klasörlerindeki jar'lara ulaşılır.
fn jar(slot: &Slot, a: &Args) -> Res<Mod> {
    let path = PathBuf::from(a.text("path"));
    let ours = folders(slot).iter().any(|d| path.parent() == Some(d)) && path.is_file();
    if !ours || !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("jar")) {
        return fail("Dosya bulunamadı.");
    }
    Ok(Mod::read(&path, &code(a)?))
}

fn file(slot: &Slot, a: &Args) -> Res<(Mod, LangFile)> {
    let m = jar(slot, a)?;
    match m.files.iter().find(|f| f.label == a.text("file")).cloned() {
        Some(f) => Ok((m, f)),
        None => fail("Dosya bulunamadı."),
    }
}

/// `{"en": {anahtar: metin}, "text": {…}}`
pub fn open(slot: &Slot, a: &Args) -> Res {
    let (m, f) = file(slot, a)?;
    let (en, have) = m.load(&f)?;
    Ok(json!({"en": en, "text": have}))
}

pub fn save(slot: &Slot, a: &Args) -> Res {
    writable(slot.app.profile())?;
    let (m, f) = file(slot, a)?;
    let new: Texts = a.0["texts"].as_object().cloned().unwrap_or_default();
    let n = m.save(&f, &new)?;
    Ok(json!({"n": n, "file": f.target.rsplit('/').next(), "copy": m.copy(&f)}))
}

pub fn restore(slot: &Slot, a: &Args) -> Res {
    writable(slot.app.profile())?;
    Ok(jar(slot, a)?.restore()?.into())
}

pub fn export(slot: &Slot, a: &Args) -> Res {
    let (m, f) = file(slot, a)?;
    let folder = PathBuf::from(clean_path(a.text("folder")));
    if !folder.is_dir() {
        return fail("Klasör bulunamadı");
    }
    Ok(json!(m.export(&f, &folder)?))
}

pub fn read(a: &Args) -> Res {
    Ok(Value::Object(modlang::read_file(a.text("name"), a.0["text"].as_str().unwrap_or(""))?))
}

// ------------------------------------------------------------------ Oyun Dosyaları
pub fn files(p: &Panel, a: &Args) -> Value {
    let local: Vec<String> = gamefiles::local().into_iter().map(|v| v.0).collect();
    let server = p.settings().server(a.text("server"));
    let mc = server.map(|s| spypaper_core::software::installed(&s.path(), &s.text("jar_name")).version);
    json!({"have": gamefiles::status(p.base()), "local": local, "mc": mc.unwrap_or_default()})
}

/// `langs`: panel | all | Minecraft dil kodu. `version`: kurulu sürüm ya da (`remote`) indirilecek sürüm.
pub fn make(p: &Panel, a: &Args) -> Res {
    static BUSY: AtomicBool = AtomicBool::new(false);
    struct Free;
    impl Drop for Free {
        fn drop(&mut self) {
            BUSY.store(false, Ordering::SeqCst);
        }
    }
    let langs = match a.text("langs") {
        "panel" => Some(gamefiles::PANEL_LANGS.map(str::to_owned).into()),
        "all" => None,
        one => Some([code(&Args(&json!({"lang": one})))?, "en_us".to_owned()].into()),
    };
    if BUSY.swap(true, Ordering::SeqCst) {
        return fail("Oyun dosyaları zaten hazırlanıyor.");
    }
    let free = Free;
    let (remote, icons, version) = (a.flag("remote"), a.flag("icons"), a.text("version").to_owned());
    Ok(p.job(move |p, job| {
        let _free = free;
        let mut work = Job {
            base: p.base(),
            langs,
            icons,
            progress: &mut |a, b| job.progress(a, b),
            step: &mut |a, b| {
                job.step(a as usize, b as usize);
                job.alive()
            },
            stage: &|s| job.stage(s),
        };
        let r = if remote {
            gamefiles::download(&p.net(), &mut work, &version)
        } else {
            gamefiles::extract(&mut work, &version)
        };
        p.0.load_game_lang();
        Ok(r?)
    }))
}
