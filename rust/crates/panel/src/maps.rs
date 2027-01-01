//! Hazır haritalar: liste, görseller, kendi haritanı içe ve dışa aktarma. Kurulum `create` ve `danger`dadır.
use crate::call::{clean_path, fail, Args, Res};
use crate::slot::Slot;
use crate::{content, mods, Panel};
use serde_json::{json, Value};
use spypaper_core::error::Error;
use spypaper_core::maps::{self, Source};
use spypaper_core::random_bytes;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Arayüzün, gönderdiği harita zip'inin adına eklediği uzantı.
pub(crate) const EXT: &str = ".spymap";

/// `[{"id", "category", "mc", "name", "desc", "size"}, …]`; adlar panel dilinde.
pub fn list(p: &Panel) -> Res {
    let all = maps::list(&p.net())?;
    let lang = p.lang().get();
    let row = |m: &Value| {
        json!({"id": m["id"], "category": m["category"], "mc": m["mc"], "size": m["size"],
            "name": maps::text(&m["name"], lang.lang()), "desc": maps::text(&m["desc"], lang.lang())})
    };
    let out = all.iter().map(row).collect();
    *p.0.maps.lock().unwrap() = all;
    Ok(out)
}

fn find(p: &Panel, id: &str) -> Option<Value> {
    p.0.maps.lock().unwrap().iter().find(|m| m["id"] == id).cloned()
}

pub fn image(p: &Panel, a: &Args) -> Value {
    let Some(m) = find(p, a.text("id")) else { return Value::Null };
    let got = maps::image(&p.net(), &p.base().join("cache").join("maps"), &m);
    got.map_or(Value::Null, |(kind, d)| content::data_url(kind, &d).into())
}

/// Panelin çalıştığı bilgisayardaki zip ya da dünya klasörü: `{"name", "mc"}`
pub fn own(a: &Args) -> Res {
    Ok(maps::about(Path::new(&clean_path(a.text("path"))))?)
}

fn stored(p: &Panel, id: &str) -> Res<PathBuf> {
    if id.len() != 16 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return fail("Dosya bulunamadı.");
    }
    Ok(p.base().join("cache").join("maps").join(format!("{id}.zip")))
}

/// Gönderilen zip bir kenara konur: `{"upload", "name", "mc"}`
pub(crate) fn upload(p: &Panel, name: &str, body: &mut dyn Read) -> Res {
    let id: String = random_bytes::<8>().iter().map(|b| format!("{b:02x}")).collect();
    let file = stored(p, &id)?;
    let folder = file.parent().unwrap_or(p.base());
    let old = fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path());
    old.filter(|f| f.extension().is_some_and(|e| e == "zip")).for_each(|f| drop(fs::remove_file(f))); // kurulmadan bırakılmış
    fs::create_dir_all(folder).map_err(|e| Error::new("İşlem başarısız: {e}").with("e", e))?;
    let read =
        mods::save_zip(&file, body, "Zip dosyası ya da dünya klasörü seç.").and_then(|()| Ok(maps::about(&file)?));
    if read.is_err() {
        let _ = fs::remove_file(&file);
    }
    let mut r = read?;
    if r["name"] == id {
        r["name"] = name[..name.len() - EXT.len()].into(); // level.dat'ta ad yok: dosyanın adı
    }
    r["upload"] = id.into();
    Ok(r)
}

/// İstekteki harita: `{"id"}` | `{"upload"}` | `{"path"}`. Sürümü sunucunun sürümüne uymalıdır.
pub(crate) fn source(p: &Panel, m: &Value, server_mc: &str) -> Res<Source> {
    let a = Args(m);
    let (source, mc) = if !a.text("id").is_empty() {
        let Some(m) = find(p, a.text("id")) else { return fail("Bir harita seç.") };
        let mc = m["mc"].as_str().unwrap_or("").to_owned();
        (Source::Online(m), mc)
    } else {
        let upload = a.text("upload");
        let path = if upload.is_empty() { PathBuf::from(clean_path(a.text("path"))) } else { stored(p, upload)? };
        let mc = maps::about(&path)?["mc"].as_str().unwrap_or("").to_owned();
        (Source::Own(path), mc)
    };
    if !maps::compatible(&mc, server_mc) {
        let e =
            Error::new("Bu harita Minecraft {v} ile yapıldı; seçili sürümde açılmaz. Sürümü {v} ya da daha yeni yap.");
        return Err(e.with("v", mc).into());
    }
    Ok(source)
}

/// Dünyayı `folder` içine paylaşılabilir zip olarak yazar: `{"file", "entry": maps.json kaydı}`
pub fn export(p: &Panel, slot: &Arc<Slot>, a: &Args) -> Res {
    if slot.app.server.is_running() {
        return fail("Dışa aktarmadan önce sunucuyu durdur (dünya yarım kaydedilmiş olabilir).");
    }
    let folder = PathBuf::from(clean_path(a.text("folder")));
    if !folder.is_dir() {
        return fail("Klasör bulunamadı");
    }
    let name = slot.app.profile().name();
    let safe: String = name.chars().filter(|c| !c.is_control() && !"<>:\"/\\|?*".contains(*c)).collect();
    let safe = format!("{}-harita", safe.trim().trim_end_matches('.'));
    let names = (1..).map(|n| if n == 1 { format!("{safe}.zip") } else { format!("{safe} ({n}).zip") });
    let file = names.into_iter().map(|n| folder.join(n)).find(|f| !f.exists()).unwrap_or_default();
    let slot = slot.clone();
    Ok(p.job(move |_, job| {
        let m = maps::export(&slot.app.profile().path(), &file, &mut |a, b| job.progress(a, b))?;
        let keep = |c: char| if c.is_ascii_alphanumeric() || c == '-' { c.to_ascii_lowercase() } else { '-' };
        let id: String = m["name"].as_str().unwrap_or("").chars().map(keep).take(40).collect();
        let entry = json!({"id": if id.is_empty() { "harita" } else { &id }, "category": "custom", "mc": m["mc"],
            "name": {"tr": m["name"], "en": m["name"]}, "desc": {"tr": "", "en": ""}, "zip": m["zip"], "sha256": m["sha256"], "size": m["size"]});
        Ok(json!({"file": file, "size": m["size"], "entry": entry}))
    }))
}
