//! Bedrock Bağlantısı (Geyser) ve Port Açmadan Bağlan (playit.gg) sayfaları.
use crate::call::{fail, pin_open, writable, Args, Res};
use crate::mods::stopped;
use crate::slot::Slot;
use crate::{Panel, Session};
use serde_json::{json, Value};
use spypaper_core::error::Error;
use spypaper_core::geyser::{self, Options};
use spypaper_core::software::{self, Kind};
use spypaper_core::tunnel::Game;
use spypaper_core::{detect, upnp, velocity, ServerProfile};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

const AUTH: [(&str, &str); 3] = [
    ("floodgate", "Floodgate (Xbox hesabıyla, Java hesabı gerekmez)"),
    ("online", "Java hesabı gerekli (Bedrock oyuncusu ayrıca Java hesabıyla giriş yapar)"),
    ("offline", "Doğrulama yok (yalnızca güvenli yerel ağlar için)"),
];

fn kind(slot: &Slot) -> software::Installed {
    let p = slot.app.profile();
    software::installed(&p.path(), &p.text("jar_name"))
}

fn geyser_platform(slot: &Slot) -> Res<geyser::Platform> {
    let none = || Error::new("Bu sunucu yazılımı Geyser'ı desteklemiyor.");
    Ok(geyser::platform(kind(slot).kind).ok_or_else(none)?)
}

pub fn geyser(slot: &Slot) -> Value {
    let kind = kind(slot).kind;
    let Some(p) = geyser::platform(kind) else { return json!({"supported": false}) };
    let mut out = json!(geyser::status(&slot.app.profile().path(), &p));
    out["supported"] = true.into();
    out["velocity"] = (kind == Kind::Velocity).into();
    out["auths"] = json!(AUTH);
    out
}

/// İşin sonucu: kurulan dosyalar (boşsa zaten güncel).
pub fn install(p: &Panel, slot: &Arc<Slot>) -> Res {
    writable(slot.app.profile())?;
    stopped(slot)?;
    geyser_platform(slot)?;
    let slot = slot.clone();
    Ok(p.job(move |p, job| {
        let now = kind(&slot);
        let path = slot.app.profile().path();
        Ok(json!(geyser::install(&p.net(), &path, now.kind, &now.version, &mut |a, b| job.progress(a, b))?))
    }))
}

pub fn remove(slot: &Slot) -> Res {
    writable(slot.app.profile())?;
    stopped(slot)?;
    geyser::uninstall(&slot.app.profile().path(), &geyser_platform(slot)?)?;
    Ok(geyser(slot))
}

fn port(a: &Args) -> Res<u16> {
    let p = u16::try_from(a.int("port")).ok().filter(|p| *p > 0 && *p < u16::MAX);
    Ok(p.ok_or_else(|| Error::new("Geçersiz port."))?)
}

/// Panel dili -> Geyser'ın dil kodu; bilinmiyorsa bilgisayarınki.
fn locale(lang: &str) -> String {
    let known = [
        ("tr", "tr_tr"),
        ("en", "en_us"),
        ("de", "de_de"),
        ("fr", "fr_fr"),
        ("es", "es_es"),
        ("pt_BR", "pt_br"),
        ("it", "it_it"),
        ("nl", "nl_nl"),
        ("pl", "pl_pl"),
        ("ru", "ru_ru"),
        ("uk", "uk_ua"),
        ("az", "az_az"),
        ("ja", "ja_jp"),
        ("ko", "ko_kr"),
        ("zh_CN", "zh_cn"),
        ("ar", "ar_sa"),
    ];
    known.iter().find(|(k, _)| *k == lang).map_or("system", |(_, v)| v).to_owned()
}

/// `{"changed": bool}`
pub fn save(slot: &Slot, a: &Args) -> Res {
    writable(slot.app.profile())?;
    if !AUTH.iter().any(|(k, _)| *k == a.text("auth")) {
        return fail("Geçersiz değer.");
    }
    let text = |k: &str, max: usize| a.0[k].as_str().unwrap_or("").chars().take(max).collect::<String>();
    let o = Options {
        port: port(a)?,
        auth: a.text("auth").to_owned(),
        motd1: text("motd1", 200),
        motd2: text("motd2", 200),
        prefix: text("prefix", 16),
        locale: locale(slot.app.lang().get().lang()),
    };
    let changed = geyser::save(&slot.app.profile().path(), &geyser_platform(slot)?, &o)?;
    Ok(json!({"changed": changed}))
}

/// Bedrock portunu ve NetherNet'in kullandığı bir üsttekini modemde açar. Sonuç: dış IP
pub fn open_port(p: &Panel, a: &Args) -> Res {
    let port = port(a)?;
    Ok(p.job(move |_, _| {
        let ip = upnp::open_port(port, "UDP")?;
        let _ = upnp::open_port(port + 1, "UDP");
        Ok(json!(ip))
    }))
}

/// Ağdaki arka sunuculardan Spypaper'a kayıtlı olanlara Floodgate anahtarını kopyalar; kaç sunucu
pub fn share_key(p: &Panel, session: &Mutex<Session>, slot: &Slot) -> Res {
    let proxy = slot.app.profile().path();
    let all = velocity::load(&proxy)?.servers;
    let local = |s: &ServerProfile| {
        let port = velocity::backend_port(&s.path());
        all.iter().any(|b| b.address == format!("127.0.0.1:{port}") || b.address == format!("localhost:{port}"))
    };
    let servers = p.settings().servers();
    let mine: Vec<&ServerProfile> = servers.iter().filter(|s| !detect::is_proxy(&s.path()) && local(s)).collect();
    if mine.is_empty() {
        return fail("Ağda Spypaper'a kayıtlı arka sunucu bulunamadı.");
    }
    for s in &mine {
        if !pin_open(session, s) {
            return Err(Error::new("'{name}' PIN ile korunuyor.").with("name", s.name()).into());
        }
        writable(s)?;
    }
    geyser::share_key(&proxy, &mine.iter().map(|s| s.path()).collect::<Vec<PathBuf>>())?;
    Ok(json!(mine.len()))
}

// ------------------------------------------------------------------ playit.gg
pub fn tunnel(p: &Panel, slot: &Slot) -> Value {
    let (t, profile) = (&p.0.tunnel, slot.app.profile());
    let s = t.state();
    let all = p.0.addresses.lock().unwrap().get(profile.id()).cloned();
    let address = |g: Game| all.iter().flatten().find(|(k, _)| *k == g).map(|(_, a)| a.clone());
    let (java, bedrock) = geyser::ports(&profile.path(), kind(slot).kind);
    json!({
        "supported": s.supported, "installed": s.installed, "linked": s.linked, "running": s.running,
        "service": s.service, "auto": profile.get("tunnel_auto") == true, "ready": all.is_some(),
        "java": address(Game::Java), "bedrock": address(Game::Bedrock),
        "has_java": java.is_some(), "has_bedrock": bedrock.is_some(), "log": t.log(),
    })
}

/// Sonuç: indirilen sürüm
pub fn tunnel_install(p: &Panel, profile: &ServerProfile) -> Res {
    writable(profile)?;
    Ok(p.job(|p, job| Ok(json!(p.0.tunnel.install(&p.net(), &mut |a, b| job.progress(a, b))?))))
}

/// Hesabı bağlar. İşin `log`u, kullanıcının açıp onaylayacağı adrestir.
pub fn tunnel_claim(p: &Panel, profile: &ServerProfile) -> Res {
    writable(profile)?;
    Ok(p.job(|p, job| {
        p.0.tunnel.claim(&p.net(), |url| job.log(url), || job.alive())?;
        Ok(Value::Null)
    }))
}

/// Tünelleri bulur ya da oluşturur, sonra programı başlatır.
pub fn tunnel_prepare(p: &Panel, slot: &Slot) -> Res {
    let profile = slot.app.profile().clone();
    writable(&profile)?;
    let (java, bedrock) = geyser::ports(&profile.path(), kind(slot).kind);
    let games: Vec<(Game, u16)> =
        [java.map(|x| (Game::Java, x)), bedrock.map(|x| (Game::Bedrock, x))].into_iter().flatten().collect();
    Ok(p.job(move |p, _| {
        let found = p.0.tunnel.prepare(&p.net(), &games)?;
        p.0.addresses.lock().unwrap().insert(profile.id().to_owned(), found);
        p.0.tunnel.start()?;
        Ok(Value::Null)
    }))
}

pub fn tunnel_run(p: &Panel, profile: &ServerProfile, a: &Args) -> Res {
    writable(profile)?;
    if a.flag("on") {
        p.0.tunnel.start()?;
    } else {
        p.0.tunnel.stop();
    }
    Ok(Value::Null)
}

pub fn tunnel_unlink(p: &Panel, profile: &ServerProfile) -> Res {
    writable(profile)?;
    p.0.tunnel.unlink();
    p.0.addresses.lock().unwrap().clear();
    Ok(Value::Null)
}

pub fn tunnel_auto(profile: &ServerProfile, a: &Args) -> Res {
    writable(profile)?;
    profile.set("tunnel_auto", a.flag("on"))?;
    Ok(Value::Null)
}
