//! İçerik Editörü, Spypaper Modları ve sunucunun kaynak paketi.
use crate::call::{fail, run_commands, writable, Args, Res};
use crate::slot::Slot;
use crate::{locale_texts, Panel};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use spypaper_core::content::{self, Files};
use spypaper_core::error::Error;
use spypaper_core::image::Image;
use spypaper_core::packhost::{self, PACK};
use spypaper_core::switch::is_bukkit;
use spypaper_core::{
    bedrock, bedrock_addon, commands, itemtex, modrinth, net, newgrounds, playermsg, respack, sanctions, software,
    sound, spymods,
};
use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::sync::Arc;

/// Yüklenen ses dosyasının adına arayüzün eklediği uzantı: "<içerik kimliği>.spysound"
pub(crate) const SOUND: &str = ".spysound";
const MAX_SOUND: u64 = 60 * 1024 * 1024;

fn io(e: std::io::Error) -> Error {
    Error::new("İşlem başarısız: {e}").with("e", e)
}

fn mc(slot: &Slot) -> String {
    let p = slot.app.profile();
    software::installed(&p.path(), &p.text("jar_name")).version
}

fn items(slot: &Slot) -> Vec<Value> {
    slot.app.profile().get("content").as_array().cloned().unwrap_or_default()
}

fn store(slot: &Slot, all: Vec<Value>) -> Res<()> {
    Ok(slot.app.profile().set("content", all)?)
}

pub fn load(slot: &Slot) -> Value {
    let (p, mc) = (slot.app.profile(), mc(slot));
    let (path, be) = (p.path(), bedrock::is_bedrock(&p.path()));
    let format = content::Format::of(&mc);
    let share = p.get("content_share");
    json!({
        "bedrock": be,
        "mc": mc,
        "supported": be || format.supported(),
        "items": items(slot),
        "pack": fs::metadata(path.join(PACK)).ok().map(|m| m.len()),
        "share": {"enabled": share["enabled"] == true, "address": share["address"], "required": share["required"] == true,
            "port": share["port"].as_u64().unwrap_or(u64::from(packhost::PORT))},
        "addresses": net::local_addresses(),
        "hud": content::HUD,
        "effects": commands::list("effect"),
        "enchants": commands::list("enchant"),
        "combat": spypaper_core::guard::active(p, "combat"),
    })
}

pub(crate) fn data_url(kind: &str, data: &[u8]) -> String {
    format!("data:{kind};base64,{}", STANDARD.encode(data))
}

/// İçeriğin resimleri ve modeli; yoksa null.
pub fn files(slot: &Slot, a: &Args) -> Value {
    let (all, path) = (items(slot), slot.app.profile().path());
    let Some(c) = all.iter().find(|c| c["id"] == a.text("id")) else { return Value::Null };
    let read = |k: &str| fs::read(content::file(c, &path, k)?).ok().filter(|d| d.len() < 8 << 20);
    let png = |k: &str| read(k).map(|d| data_url("image/png", &d));
    let voxels: Option<Value> = read("voxels").and_then(|d| serde_json::from_slice(&d).ok());
    json!({"image": png("image"), "texture": png("texture"), "faces": png("faces"), "voxels": voxels})
}

/// Kaydeder. `old`: değiştirilen içeriğin kimliği (yeniyse boş). `files`: değişen resimler (PNG, base64) ve voksel modeli;
/// dosyalar içerikle birlikte yazılır, vazgeçilen düzenleme geride dosya bırakmaz.
pub fn save(slot: &Slot, a: &Args) -> Res {
    let p = slot.app.profile();
    writable(p)?;
    let (path, old, mut c) = (p.path(), a.text("old"), a.0["item"].clone());
    let (mut all, id) = (items(slot), c["id"].as_str().unwrap_or("").to_owned());
    let same = all.iter().position(|x| x["id"] == id.as_str());
    let at = all.iter().position(|x| !old.is_empty() && x["id"] == old);
    if same.is_some() && same != at {
        return Err(Error::new("'{id}' kimliği başka bir içerikte kullanılıyor.").with("id", id).into());
    }
    if !content::valid_id(&id) {
        content::validate(&c, "", false)?;
    }
    let sent = &a.0["files"];
    let mut write: Vec<(PathBuf, Vec<u8>)> = Vec::new();
    for (key, suffix) in [("image", ""), ("texture", "_item"), ("faces", "_faces")] {
        let Some(data) = sent[key].as_str() else { continue };
        let data = STANDARD.decode(data).unwrap_or_default();
        let Some(image) = Image::read(&data) else { return fail("Resim açılamadı.") };
        let suffix = if c["type"] == "hud" { "_hud" } else { suffix };
        let name = format!("{id}{suffix}.png");
        write.push((content::folder(&path).join(&name), image.png()));
        c[key] = name.into();
    }
    if sent["voxels"].is_object() {
        let name = format!("{id}_model.json");
        let data = json!({"size": 16, "voxels": sent["voxels"]});
        write.push((content::folder(&path).join(&name), data.to_string().into_bytes()));
        c["voxels"] = name.into();
    }
    content::validate(&c, &mc(slot), bedrock::is_bedrock(&path))?;
    fs::create_dir_all(content::folder(&path)).map_err(io)?;
    for (file, data) in write {
        fs::write(file, data).map_err(io)?;
    }
    match at {
        Some(i) => all[i] = c,
        None => all.push(c),
    }
    store(slot, all)?;
    Ok(load(slot))
}

pub fn delete(slot: &Slot, a: &Args) -> Res {
    writable(slot.app.profile())?;
    let mut all = items(slot);
    all.retain(|c| c["id"] != a.text("id"));
    store(slot, all)?;
    Ok(load(slot))
}

// ------------------------------------------------------------------ ses
/// Gönderilen ses dosyasını diskin sesine çevirir: `{"sound": dosya, "length": saniye}`
pub(crate) fn sound_upload(slot: &Slot, name: &str, body: &mut dyn Read) -> Res {
    writable(slot.app.profile())?;
    let id = name.strip_suffix(SOUND).unwrap_or("");
    if !content::valid_id(id) {
        return fail("Önce geçerli bir kimlik yaz (küçük harf, rakam, _).");
    }
    let mut data = Vec::new();
    body.take(MAX_SOUND + 1).read_to_end(&mut data).map_err(io)?;
    if data.len() as u64 > MAX_SOUND {
        return fail("Parça çok büyük.");
    }
    let file = format!("{id}.ogg");
    let length = sound::to_ogg(data, &content::folder(&slot.app.profile().path()).join(&file))?;
    Ok(json!({"sound": file, "length": length}))
}

pub fn song(p: &Panel, slot: &Arc<Slot>, a: &Args) -> Res {
    writable(slot.app.profile())?;
    let (id, song, slot) = (a.text("id").to_owned(), a.text("song").to_owned(), slot.clone());
    if !content::valid_id(&id) {
        return fail("Önce geçerli bir kimlik yaz (küçük harf, rakam, _).");
    }
    Ok(p.job(move |p, job| {
        let s = newgrounds::fetch(&p.net(), &song)?;
        job.stage(&p.lang().t("Ses dönüştürülüyor…"));
        let file = format!("{id}.ogg");
        let length = sound::to_ogg(s.data, &content::folder(&slot.app.profile().path()).join(&file))?;
        Ok(json!({"title": s.title, "artist": s.artist, "sound": file, "length": length}))
    }))
}

// ------------------------------------------------------------------ paketler
#[derive(Default)]
struct Built {
    /// Kaynak paketi var mı, paylaşılıyor mu?
    pack: bool,
    shared: bool,
    /// Eksik olduğu için pakete girmeyenler.
    skipped: Vec<String>,
}

/// İçerikleri ve Spypaper Modları'nı yeniden paketler; paylaşım açıksa yenisini yayınlar.
fn rebuild(p: &Panel, slot: &Slot) -> Res<Built> {
    let (s, mc) = (slot.app.profile(), mc(slot));
    let (ok, bad): (Vec<Value>, Vec<Value>) =
        items(slot).into_iter().partition(|c| content::validate(c, &mc, false).is_ok());
    let share = s.get("content_share")["enabled"] == true;
    let mut extra: Files = spymods::resource_files(&s.get("spymods_rp"));
    if !ok.is_empty() || !extra.is_empty() || share {
        // Spypaper'ın uyarıları oyuncunun kendi dilinde görünsün
        let codes: Vec<String> = crate::languages(p.base()).into_iter().map(|l| l.0).filter(|c| c != "tr").collect();
        extra.extend(playermsg::pack_files(&codes, &|c| locale_texts(p.base(), c)));
    }
    let level = slot.app.properties().level_name()?;
    let pack = content::build(&s.path(), &level, &mc, &ok, extra)?;
    let shared = packhost::share(s, &p.0.packs, true)?;
    if !pack {
        let props = slot.app.properties();
        if props.exists() && respack::current(&props).url.contains(&format!("/{}/", s.id())) {
            respack::clear(&props)?; // oyunculara artık olmayan paketin adresi gitmesin
        }
    }
    Ok(Built { pack, shared, skipped: bad.iter().filter_map(|c| c["name"].as_str().map(str::to_owned)).collect() })
}

/// Çevrimiçi oyunculara yeni paketi hemen gönderir (SpypaperMessages eklentisi varsa).
fn push_pack(slot: &Slot) -> bool {
    let server = &slot.app.server;
    if !server.can_send() || !playermsg::plugin_installed(&slot.app.profile().path()) {
        return false;
    }
    let c = respack::current(&slot.app.properties());
    server.send(&format!("spypaper-rp {} {} {}", c.url, c.sha1, c.required)).is_ok()
}

pub fn build(p: &Panel, slot: &Slot) -> Res {
    let s = slot.app.profile();
    writable(s)?;
    if bedrock::is_bedrock(&s.path()) {
        let b = bedrock_addon::build(&s.path(), &items(slot))?;
        return Ok(json!({"bedrock": true, "count": b.count, "skipped": b.skipped, "faces": b.faces}));
    }
    let mc = mc(slot);
    // hangi içerikte sorun olduğu söylensin
    for c in items(slot) {
        if let Err(e) = content::validate(&c, &mc, false) {
            return Ok(json!({"problem": {"name": c["name"], "text": p.lang().text(&e)}}));
        }
    }
    let b = rebuild(p, slot)?;
    let live = slot.app.server.can_send();
    if live {
        // veri paketi sunucu kapanmadan yüklenir
        // Bukkit'te /reload eklentileri yeniler; veri paketlerini yenileyen komut orada minecraft:reload
        let bukkit = is_bukkit(software::installed(&s.path(), &s.text("jar_name")).kind);
        slot.app.server.send(if bukkit { "minecraft:reload" } else { "reload" })?;
        slot.app.server.send("datapack enable \"file/spypaper_content\"")?;
    }
    let registry = items(slot).iter().any(|c| c["type"] == "painting" || c["type"] == "disc");
    Ok(
        json!({"pack": b.pack, "shared": b.shared, "live": live, "pushed": live && b.shared && push_pack(slot), "restart": registry}),
    )
}

pub fn share(p: &Panel, slot: &Slot, a: &Args) -> Res {
    let s = slot.app.profile();
    writable(s)?;
    let (on, address) = (a.flag("enabled"), a.text("address"));
    if on && (address.is_empty() || address.contains(|c: char| c.is_whitespace() || "/\\\"'".contains(c))) {
        return fail("Paylaşım adresi seç.");
    }
    if on && !s.path().join(PACK).is_file() {
        return fail(
            "Önce paketleri oluştur (kaynak paketi gerektiren bir içerik yok ya da paket henüz oluşturulmadı).",
        );
    }
    let port = a.int("port").clamp(1024, 65535);
    let v = json!({"enabled": on, "address": address, "port": port, "required": a.flag("required")});
    s.set("content_share", v)?;
    let shared = packhost::share(s, &p.0.packs, true)?;
    let props = slot.app.properties();
    if !on && props.exists() && respack::current(&props).url.contains(&format!("/{}/", s.id())) {
        respack::clear(&props)?;
    }
    Ok(
        json!({"url": shared.then(|| respack::current(&props).url), "pushed": shared && push_pack(slot), "state": load(slot)}),
    )
}

pub fn give(slot: &Slot, a: &Args) -> Res {
    let who = a.text("player");
    let who = if ["@a", "@p", "@r", "@s"].contains(&who) { who } else { sanctions::player_name(who)? };
    let all = items(slot);
    let Some(c) = all.iter().find(|c| c["id"] == a.text("id")) else { return fail("Önce içeriği kaydet.") };
    let command = if bedrock::is_bedrock(&slot.app.profile().path()) {
        bedrock_addon::give_command(who, c)
    } else {
        content::give_command(who, c, &mc(slot))
    };
    run_commands(slot, &[command], a.flag("confirmed"))
}

// ------------------------------------------------------------------ Oyundan Al
/// `jar` verilmezse kurulu istemciler, verilirse o istemcinin dokuları: `[[ad, base64], …]`
pub fn game(a: &Args) -> Res {
    let all = itemtex::clients();
    let Some(i) = a.0["jar"].as_u64() else {
        return Ok(all.iter().map(|c| &c.0).cloned().collect());
    };
    let Some((_, jar)) = all.get(i as usize) else { return fail("Dosya bulunamadı.") };
    let rows = itemtex::textures(jar, a.text("kind"))?;
    Ok(rows.into_iter().map(|(n, d)| json!([n, STANDARD.encode(d)])).collect())
}

// ------------------------------------------------------------------ Spypaper Modları
pub fn mods(slot: &Slot) -> Res {
    let (path, level) = (slot.app.profile().path(), slot.app.properties().level_name()?);
    let rp = slot.app.profile().get("spymods_rp");
    let row = |m: &spymods::Mod| {
        let on = if m.resource {
            rp.as_array().is_some_and(|a| a.iter().any(|x| x == m.id))
        } else {
            spymods::installed(&path, &level, m.id)
        };
        json!({"id": m.id, "name": m.name, "about": m.about, "warning": m.warning, "on": on})
    };
    Ok(spymods::MODS.iter().map(row).collect())
}

/// Yanıt: `{"list": …, "on": bool, "live": bool}`; kaynak paketi parçasında ayrıca `pack`, `shared` ve `skipped`.
pub fn mod_toggle(p: &Panel, slot: &Slot, a: &Args) -> Res {
    let s = slot.app.profile();
    writable(s)?;
    let m = spymods::find(a.text("id"))?;
    let live = slot.app.server.is_running();
    if m.resource {
        let old = s.get("spymods_rp");
        let mut ids: Vec<Value> = old.as_array().cloned().unwrap_or_default();
        let on = !ids.iter().any(|x| x == m.id);
        ids.retain(|x| x != m.id);
        if on {
            ids.push(m.id.into());
        }
        s.set("spymods_rp", ids)?;
        let b = match rebuild(p, slot) {
            Ok(b) => b,
            Err(e) => {
                s.set("spymods_rp", old)?; // paket üretilemedi
                return Err(e);
            }
        };
        return Ok(
            json!({"list": mods(slot)?, "on": on, "resource": true, "pack": b.pack, "shared": b.shared, "skipped": b.skipped}),
        );
    }
    let (path, level) = (s.path(), slot.app.properties().level_name()?);
    let on = !spymods::installed(&path, &level, m.id);
    if on {
        spymods::install(&path, &level, &mc(slot), m.id, &p.lang().get())?;
    } else {
        spymods::remove(&path, &level, m.id)?;
        if slot.app.server.can_send() {
            for c in m.cleanup {
                slot.app.server.send(c)?;
            }
        }
    }
    Ok(json!({"list": mods(slot)?, "on": on, "live": live}))
}

// ------------------------------------------------------------------ sunucunun kaynak paketi
pub fn pack(slot: &Slot) -> Value {
    json!(respack::current(&slot.app.properties()))
}

/// `url` boşsa kaynak paketi kaldırılır.
pub fn set_pack(slot: &Slot, a: &Args) -> Res {
    writable(slot.app.profile())?;
    let props = slot.app.properties();
    if a.text("url").is_empty() {
        respack::clear(&props)?;
    } else {
        respack::set(&props, a.text("url"), a.text("sha1"), a.flag("required"))?;
    }
    Ok(pack(slot))
}

pub fn pack_sha1(p: &Panel, a: &Args) -> Res {
    let url = a.text("url").to_owned();
    Ok(p.job(move |p, job| Ok(json!(respack::sha1_of(&p.net(), &url, &mut |a, b| job.progress(a, b))?))))
}

pub fn pack_versions(p: &Panel, a: &Args) -> Res {
    Ok(modrinth::resource_packs(&p.net(), a.text("id"), a.text("mc"))?.into())
}
