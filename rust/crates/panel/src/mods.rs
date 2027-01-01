//! Eklentiler / Modlar sayfası: yüklü dosyalar ve Modrinth.
use crate::bds;
use crate::call::{fail, writable, Args, Fail, Res};
use crate::content::{self, SOUND};
use crate::copies;
use crate::slot::Slot;
use crate::{maps, Panel, Session};
use serde_json::{json, Value};
use spypaper_core::error::Error;
use spypaper_core::modcompat::auto_disabled;
use spypaper_core::modrinth::{self, Query, MOD_LOADERS, PLUGIN_LOADERS, SORTS};
use spypaper_core::template::EXT;
use spypaper_core::{bedrock, detect, software};
use std::fs;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};

/// Arayüzden yüklenebilen en büyük dosya.
const MAX_UPLOAD: u64 = 512 * 1024 * 1024;

pub(crate) struct About {
    pub modded: bool,
    pub mc: String,
    kind: &'static str,
    pub loaders: Vec<&'static str>,
}

pub(crate) fn about(slot: &Slot) -> About {
    let p = slot.app.profile();
    let modded = detect::is_modded(&p.path());
    let sw = detect::software(&p.path());
    let now = software::installed(&p.path(), &p.text("jar_name"));
    let name = if sw.name.is_empty() { now.kind.name().to_owned() } else { sw.name };
    let (kind, loaders) = modrinth::context(&name, modded);
    // Velocity'nin sürümü Minecraft sürümü değildir
    let mc = if kind == "plugin" && loaders == ["velocity"] { String::new() } else { now.version };
    About { modded, mc, kind, loaders }
}

pub(crate) fn stopped(slot: &Slot) -> Res<()> {
    if slot.app.server.is_running() {
        return Err(if detect::is_modded(&slot.app.profile().path()) {
            Error::new("Sunucu çalışırken modlar değiştirilemez.")
        } else {
            Error::new("Sunucu çalışırken eklentiler değiştirilemez.")
        }
        .into());
    }
    Ok(())
}

pub fn list(slot: &Slot) -> Value {
    let (b, store) = (about(slot), &slot.app.plugins);
    let auto = auto_disabled(&store.folder());
    let rows = store.list().into_iter().map(|f| {
        let jar = f.name.strip_suffix(".disabled").unwrap_or(&f.name).to_owned();
        let why = auto.get(&jar).filter(|_| !f.enabled).cloned();
        json!({"file": f.name, "name": jar, "size": f.size, "on": f.enabled, "auto": why})
    });
    json!({
        "modded": b.modded, "mc": b.mc, "type": b.kind, "loaders": b.loaders, "items": rows.collect::<Vec<_>>(),
        "all_loaders": if b.kind == "mod" { &MOD_LOADERS[..] } else { &PLUGIN_LOADERS[..] }, "sorts": SORTS,
    })
}

pub fn toggle(slot: &Slot, a: &Args) -> Res {
    writable(slot.app.profile())?;
    stopped(slot)?;
    slot.app.plugins.toggle(a.text("file"))?;
    Ok(list(slot))
}

pub fn remove(slot: &Slot, a: &Args) -> Res {
    writable(slot.app.profile())?;
    stopped(slot)?;
    // yalnızca listedeki dosyalar silinir
    if !slot.app.plugins.list().iter().any(|f| f.name == a.text("file")) {
        return fail("Dosya bulunamadı.");
    }
    slot.app.plugins.remove(a.text("file"))?;
    Ok(list(slot))
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_owned)).collect()
}

/// Süzgeçten gelen yükleyiciler; bilinmeyenler atılır.
fn loaders(a: &Args) -> Vec<String> {
    let known = |l: &String| MOD_LOADERS.contains(&l.as_str()) || PLUGIN_LOADERS.contains(&l.as_str());
    strings(&a.0["loaders"]).into_iter().filter(known).collect()
}

pub fn search(p: &Panel, a: &Args) -> Res {
    let q = Query {
        text: a.text("q").into(),
        kind: match a.text("type") {
            k @ ("mod" | "resourcepack") => k,
            _ => "plugin",
        }
        .into(),
        version: a.text("mc").into(),
        loaders: loaders(a),
        sort: a.text("sort").into(),
        offset: a.int("offset").max(0) as u64,
    };
    let (hits, total) = modrinth::search(&p.net(), &q)?;
    Ok(json!({"hits": hits, "total": total}))
}

pub fn versions(p: &Panel, slot: &Slot, a: &Args) -> Res {
    let all = modrinth::versions(&p.net(), a.text("id"), &loaders(a), a.text("mc"))?;
    let have: Vec<String> =
        slot.app.plugins.list().iter().map(|f| f.name.to_lowercase().replace(".disabled", "")).collect();
    let row = |v: &modrinth::Version| {
        json!({"id": v.id, "number": v.number, "kind": v.kind, "mc": v.game_versions, "date": v.date, "file": v.file,
            "size": v.size, "deps": v.deps.len(), "installed": have.contains(&v.file.to_lowercase())})
    };
    Ok(all.iter().take(200).map(row).collect())
}

/// Seçilen sürümü ve bağımlılıklarını kurar. İşin sonucu: `{"files": […], "missing": […]}`
pub fn install(p: &Panel, slot: &Arc<Slot>, a: &Args) -> Res {
    writable(slot.app.profile())?;
    stopped(slot)?;
    let (id, version, mc, loaders) =
        (a.text("id").to_owned(), a.text("version").to_owned(), a.text("mc").to_owned(), loaders(a));
    let slot = slot.clone();
    Ok(p.job(move |p, job| {
        let net = p.net();
        let all = modrinth::versions(&net, &id, &loaders, &mc)?;
        let Some(v) = all.iter().find(|v| v.id == version) else { return fail("Modrinth'te bulunamadı.") };
        let r = modrinth::install(&net, &slot.app.plugins.folder(), v, &loaders, &mc, &mut |a, b| job.progress(a, b))?;
        Ok(json!({"files": r.files, "missing": r.missing}))
    }))
}

/// Uyumlu daha yeni sürümü olanlar; `apply` ile hepsi kurulur: `{"done": n, "failed": ["ad: neden"]}`
pub fn updates(p: &Panel, slot: &Arc<Slot>, a: &Args) -> Res {
    let apply = a.flag("apply");
    if apply {
        writable(slot.app.profile())?;
        stopped(slot)?;
    }
    let slot = slot.clone();
    Ok(p.job(move |p, job| {
        let (net, folder, b) = (p.net(), slot.app.plugins.folder(), about(&slot));
        let loaders: Vec<String> = b.loaders.iter().map(|l| (*l).to_owned()).collect();
        let all = modrinth::updates(&net, &folder, &loaders, &b.mc)?;
        if !apply {
            return Ok(all.iter().map(|u| json!([u.name, u.current, u.latest()])).collect());
        }
        let (mut done, mut failed) = (0, Vec::new());
        for u in &all {
            job.log(&u.name);
            match modrinth::update(&net, &folder, u, &mut |a, b| job.progress(a, b)) {
                Ok(()) => done += 1,
                Err(e) => failed.push(format!("{}: {}", u.name, p.lang().text(&e))),
            }
        }
        Ok(json!({"done": done, "failed": failed}))
    }))
}

/// "%C4%B1" -> "ı"
pub fn decode(s: &str) -> String {
    let (b, mut out, mut i) = (s.as_bytes(), Vec::new(), 0);
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| s.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

impl Panel {
    /// Arayüzden gönderilen eklenti/mod dosyası. Yanıt `call` ile aynı biçimdedir.
    pub fn upload(&self, session: &Mutex<Session>, server: &str, name: &str, body: &mut dyn Read) -> Value {
        if name.to_lowercase().ends_with(maps::EXT) {
            // harita, henüz olmayan bir sunucu için de gönderilebilir; kilit yine denetlenir
            let ready = self.call(session, "map_upload", &json!({}));
            return if ready.get("ok").is_some() { self.answer(maps::upload(self, name, body)) } else { ready };
        }
        // kilit, PIN ve güvenli mod denetimi öteki isteklerle aynı yoldan geçsin
        let ready = self.call(session, "server.upload_check", &json!({"server": server, "name": name}));
        if ready.get("ok").is_none() {
            return ready;
        }
        let Some(p) = self.settings().server(server) else { return ready };
        let slot = self.slot(&p);
        self.answer(if name.to_lowercase().ends_with(EXT) {
            copies::template_upload(self, &slot, body)
        } else if name.ends_with(SOUND) {
            content::sound_upload(&slot, name, body)
        } else {
            save_upload(&slot, name, body)
        })
    }
}

/// `{"exists": true}`: aynı adlı dosya var, üzerine yazılacak.
pub fn upload_check(slot: &Slot, a: &Args) -> Res {
    writable(slot.app.profile())?;
    let (name, lower) = (a.text("name"), a.text("name").to_lowercase());
    if lower.ends_with(EXT) || lower.ends_with(SOUND) {
        return Ok(json!({"exists": false}));
    }
    let bedrock = bedrock::is_bedrock(&slot.app.profile().path());
    let types: &[&str] = if bedrock { &[".mcpack", ".mcaddon", ".zip"] } else { &[".jar"] };
    if name.contains(['/', '\\', ':']) || name.starts_with('.') || !types.iter().any(|t| lower.ends_with(t)) {
        return Err(Error::new("Geçersiz dosya adı: {name}").with("name", name).into());
    }
    let exists = !bedrock && slot.app.plugins.folder().join(name).exists();
    if exists {
        stopped(slot)?;
    }
    Ok(json!({"exists": exists}))
}

/// Gelen dosyayı yazar; zip değilse `wrong` hatası.
pub(crate) fn save_zip(to: &Path, body: &mut dyn Read, wrong: &'static str) -> Res<()> {
    let io = |e: std::io::Error| Fail::from(Error::new("İşlem başarısız: {e}").with("e", e));
    let mut f = fs::File::create(to).map_err(io)?;
    let mut head = [0; 2];
    if body.read_exact(&mut head).is_err() || &head != b"PK" {
        return fail(wrong);
    }
    f.write_all(&head).map_err(io)?;
    let n = std::io::copy(&mut body.take(MAX_UPLOAD), &mut f).map_err(io)?;
    if n >= MAX_UPLOAD {
        return fail("Dosya çok büyük.");
    }
    f.sync_all().map_err(io)
}

fn save_upload(slot: &Slot, name: &str, body: &mut dyn Read) -> Res {
    if bedrock::is_bedrock(&slot.app.profile().path()) {
        return bds::upload(slot, body);
    }
    let folder = slot.app.plugins.folder();
    let io = |e: std::io::Error| Fail::from(Error::new("İşlem başarısız: {e}").with("e", e));
    fs::create_dir_all(&folder).map_err(io)?;
    let part = folder.join(format!("{name}.part"));
    let done = save_zip(&part, body, "Bu dosya bir eklenti ya da mod (.jar) değil.")
        .and_then(|()| fs::rename(&part, folder.join(name)).map_err(io));
    if done.is_err() {
        let _ = fs::remove_file(&part);
    }
    done?;
    Ok(list(slot))
}
