//! Küçük kartlar: Yapı Yüksekliği, Lisanssız oyuncular, oyuncu iletisi eklentisi, Skin Değiştir, Kasma Analizi (spark).
use crate::call::{fail, run_commands, writable, Args, Res};
use crate::mods::about;
use crate::props::megabytes;
use crate::slot::Slot;
use crate::{message_plugin, Panel};
use serde_json::{json, Value};
use spypaper_core::error::{Error, Text};
use spypaper_core::height::{self, Lava};
use spypaper_core::login::{online_mode, Login};
use spypaper_core::software::{self, Installed};
use spypaper_core::{modrinth, playermsg, sanctions, spark};
use std::fs;
use std::sync::Arc;

const PRESETS: [(&str, i64, i64); 5] = [
    ("Varsayılan", -64, 320),
    ("Yüksek", -64, 640),
    ("Çok yüksek", -64, 1024),
    ("Derin ve yüksek", -512, 1024),
    ("En büyük", -height::LIMIT, height::LIMIT),
];

fn now(slot: &Slot) -> Installed {
    let p = slot.app.profile();
    software::installed(&p.path(), &p.text("jar_name"))
}

/// Sunucu Ayarları sayfasının sonradan gelen kartları.
pub fn cards(slot: &Slot) -> Res {
    let (path, now, b) = (slot.app.profile().path(), now(slot), about(slot));
    let level = slot.app.properties().level_name()?;
    let java = !now.kind.is_bedrock() && now.kind != software::Kind::Velocity;
    let h = height::current(&path, &level);
    let lava = Lava::of(now.kind.name(), &now.version);
    let login = Login::of(now.kind);
    Ok(json!({
        "height": java.then(|| json!({
            "lo": h.lo, "hi": h.hi, "deep": h.deep || !h.changed, "changed": h.changed, "limit": height::LIMIT,
            "lava": lava.map(|l| l.installed(&path)), "presets": PRESETS,
            "ram": megabytes(&slot.app.profile().text("ram_max")).map(|m| m / 1024),
            "world": path.join(&level).join("region").is_dir() || path.join(&level).join("dimensions").is_dir(),
        })),
        "login": login.map(|l| json!({"name": l.name, "installed": l.installed(&path), "online": online_mode(&path)})),
        "messages": java.then(|| json!({
            "plugin": b.loaders.contains(&"paper").then(|| playermsg::plugin_installed(&path)),
            "pack": slot.app.profile().get("content_share")["enabled"] == true,
        })),
    }))
}

/// Yapı yüksekliği. Riskler onaylanmadıysa `{"ask": [metin, …]}` döner.
pub fn set_height(p: &Panel, slot: &Slot, a: &Args) -> Res {
    let s = slot.app.profile();
    writable(s)?;
    if slot.app.server.is_running() {
        return fail("Yapı yüksekliğini değiştirmeden önce sunucuyu durdur.");
    }
    let (lo, hi) = (a.int("lo"), a.int("hi"));
    height::validate(lo, hi)?;
    let (path, now) = (s.path(), now(slot));
    let level = slot.app.properties().level_name()?;
    if !a.flag("sure") {
        let (old, mut ask): (_, Vec<Text>) = (height::current(&path, &level), Vec::new());
        let need = height::recommended_ram(lo, hi);
        if hi - lo > old.hi - old.lo && megabytes(&s.text("ram_max")).is_some_and(|m| m < u64::from(need) * 1024) {
            let t = Text::new("Bu sunucunun en fazla RAM'i {have} — bu yükseklik için en az {rec} GB önerilir. Uygulamadan önce RAM'i artır.");
            ask.push(t.with("rec", need).with("have", s.text("ram_max")));
        }
        if a.flag("world") {
            ask.extend(height::risks((old.lo, old.hi), (lo, hi)).into_iter().map(Text::new));
        }
        if !ask.is_empty() {
            return Ok(json!({"ask": ask.iter().map(|t| p.lang().text(t)).collect::<Vec<_>>()}));
        }
    }
    slot.app.server.check_idle()?;
    height::apply(&path, &level, &now.version, lo, hi, a.flag("deep"))?;
    if let Some(l) = Lava::of(now.kind.name(), &now.version) {
        let on = a.flag("nolava") && lo < height::DEFAULT.0;
        l.set(&path, on).map_err(|e| Error::new("İşlem başarısız: {e}").with("e", e))?;
    }
    cards(slot)
}

/// Lisanssız oyuncular: aç (giriş sistemini kurar) ya da kapat.
pub fn set_login(p: &Panel, slot: &Arc<Slot>, a: &Args) -> Res {
    writable(slot.app.profile())?;
    let now = now(slot);
    let Some(l) = Login::of(now.kind) else { return fail("Bu sunucu yazılımı için giriş sistemi yok.") };
    let path = slot.app.profile().path();
    if !a.flag("on") {
        l.disable(&path)?;
        return cards(slot);
    }
    Ok(p.job(move |p, job| Ok(json!(l.enable(&p.net(), &path, &now.version, &mut |a, b| job.progress(a, b))?))))
}

/// Oyuncunun kayıtlı giriş şifresini siler; oyuncu yeniden /register yapar.
pub fn reset_password(slot: &Slot, a: &Args) -> Res {
    let Some(l) = Login::of(now(slot).kind).filter(|l| l.installed(&slot.app.profile().path())) else {
        return fail("Giriş sistemi kurulu değil. Sunucu Ayarları > Lisanssız oyuncular bölümünden kurabilirsin.");
    };
    let name = sanctions::player_name(a.text("name"))?;
    run_commands(slot, &[l.reset_command(name)], a.flag("confirmed"))
}

pub fn messages(p: &Panel, slot: &Slot, a: &Args) -> Res {
    writable(slot.app.profile())?;
    let path = slot.app.profile().path();
    if a.flag("on") {
        message_plugin(&p.0.base, &path)?;
    } else {
        playermsg::remove_plugin(&path).map_err(|e| Error::new("İşlem başarısız: {e}").with("e", e))?;
    }
    cards(slot)
}

// ------------------------------------------------------------------ Skin Değiştir
const SKINS: &str = "skinsrestorer";

fn skins_file(slot: &Slot) -> Option<(String, bool)> {
    let all = slot.app.plugins.list().into_iter().filter(|f| f.name.to_lowercase().contains(SKINS));
    all.max_by_key(|f| f.enabled).map(|f| (f.name, f.enabled))
}

pub fn skin_state(slot: &Slot, a: &Args) -> Value {
    let (now, p) = (now(slot), slot.app.profile());
    let on = !matches!(now.kind, software::Kind::Forge | software::Kind::Vanilla) && !now.kind.is_bedrock();
    json!({"supported": on, "software": now.kind.name(), "file": skins_file(slot), "value": p.get("skin_overrides")[a.text("uuid").replace('-', "")]})
}

pub fn skin_install(p: &Panel, slot: &Arc<Slot>) -> Res {
    writable(slot.app.profile())?;
    let (slot, b) = (slot.clone(), about(slot));
    Ok(p.job(move |p, job| {
        let (net, loaders) = (p.net(), b.loaders.iter().map(|l| (*l).to_owned()).collect::<Vec<_>>());
        let Some(v) = modrinth::versions(&net, SKINS, &loaders, &b.mc)?.into_iter().next() else {
            let e = Error::new("Bu sunucu için uyumlu bir SkinsRestorer sürümü bulunamadı ({v}).");
            return Err(e.with("v", if b.mc.is_empty() { "?" } else { &b.mc }).into());
        };
        let folder = slot.app.plugins.folder();
        let r = modrinth::install(&net, &folder, &v, &loaders, &b.mc, &mut |a, b| job.progress(a, b))?;
        Ok(json!(r.files.join(", ")))
    }))
}

/// `value`: oyuncu adı ya da PNG adresi; boşsa skin sıfırlanır.
pub fn skin_set(slot: &Slot, a: &Args) -> Res {
    let p = slot.app.profile();
    writable(p)?;
    let (player, value) = (sanctions::player_name(a.text("name"))?, a.text("value"));
    let link = ["http://", "https://"].iter().any(|s| value.to_lowercase().starts_with(s));
    let command = if value.is_empty() {
        format!("skin clear {player}")
    } else if link
        && value.len() < 500
        && !value.contains(|c: char| c.is_whitespace() || c.is_control() || "\"'".contains(c))
    {
        let arm = Some(a.text("arm")).filter(|v| ["classic", "slim"].contains(v));
        format!("skin set {value} {player}{}", arm.map(|v| format!(" {v}")).unwrap_or_default())
    } else if value.len() <= 16 && value.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        format!("skin set {value} {player}")
    } else {
        return fail("Bir oyuncu adı (ör. Notch) ya da http(s) ile başlayan bir skin bağlantısı yaz.");
    };
    let r = run_commands(slot, &[command], a.flag("confirmed"))?;
    if r["sent"] == true {
        let mut all = p.get("skin_overrides").as_object().cloned().unwrap_or_default();
        let key = a.text("uuid").replace('-', "").to_lowercase();
        if value.is_empty() {
            all.remove(&key);
        } else {
            all.insert(key, value.into());
        }
        p.set("skin_overrides", Value::Object(all))?;
    }
    Ok(r)
}

// ------------------------------------------------------------------ Kasma Analizi
pub fn spark_state(slot: &Slot) -> Value {
    let now = now(slot);
    json!({
        "supported": spark::supported(now.kind),
        "installed": spark::installed(&slot.app.profile().path(), &now),
        "seconds": spark::SECONDS,
        "report": slot.app.spark.get(),
    })
}

pub fn spark_run(slot: &Slot) -> Res {
    slot.app.spark.start(&slot.app.server)?;
    Ok(spark_state(slot))
}

pub fn spark_install(p: &Panel, slot: &Arc<Slot>) -> Res {
    writable(slot.app.profile())?;
    let (slot, now) = (slot.clone(), now(slot));
    if !spark::supported(now.kind) {
        return fail("spark bu sunucu yazılımında yok (Paper, Purpur, Folia, Fabric, NeoForge ya da Forge gerekir).");
    }
    Ok(p.job(move |p, job| {
        let loaders: Vec<String> = about(&slot).loaders.iter().map(|l| (*l).to_owned()).collect();
        let net = p.net();
        let Some(v) = modrinth::versions(&net, spark::PROJECT, &loaders, &now.version)?.into_iter().next() else {
            let e = Error::new("{name} için {mc} sürümüne uygun bir sürüm bulunamadı.");
            return Err(e.with("name", "spark").with("mc", &now.version).into());
        };
        let folder = slot.app.plugins.folder();
        let _ = fs::create_dir_all(&folder);
        let r = modrinth::install(&net, &folder, &v, &loaders, &now.version, &mut |a, b| job.progress(a, b))?;
        Ok(json!(r.files.join(", ")))
    }))
}
