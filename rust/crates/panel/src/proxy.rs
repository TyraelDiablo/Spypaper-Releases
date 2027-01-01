//! Velocity Ağı sayfası: proxy'nin ayarları, bağlı sunucular ve ağın durumu.
use crate::call::{fail, pin_open, writable, Args, Res};
use crate::{Panel, Session};
use serde_json::{json, Map, Value};
use spypaper_core::error::Error;
use spypaper_core::velocity::{self, Config};
use spypaper_core::{detect, ServerProfile};
use std::collections::HashMap;
use std::sync::Mutex;

/// `network`: velocity.toml'daki her sunucunun Spypaper'daki karşılığı (`[ad, sunucu kimliği ya da null]`).
pub fn load(p: &Panel, profile: &ServerProfile) -> Value {
    let (path, lang) = (profile.path(), p.lang());
    // oluştururken seçilen port ve MOTD, Velocity dosyasını yazdıktan sonra uygulanır
    let running = p.slot(profile).app.server.is_running();
    let applied = !running && velocity::apply_pending(&path).unwrap_or(false);
    let c = match velocity::load(&path) {
        Ok(c) => c,
        Err(e) => return json!({"error": lang.text(&e), "network": []}),
    };
    let by_port: HashMap<u16, ServerProfile> = p
        .settings()
        .servers()
        .into_iter()
        .filter(|s| s.id() != profile.id() && !detect::is_proxy(&s.path()))
        .map(|s| (velocity::backend_port(&s.path()), s))
        .collect();
    let find = |address: &str| {
        let (host, port) = address.rsplit_once(':')?;
        let local = ["127.0.0.1", "localhost", "0.0.0.0"].contains(&host);
        by_port.get(&port.parse().ok()?).filter(|_| local).map(|s| s.id().to_owned())
    };
    let network: Vec<Value> = c.servers.iter().map(|s| json!([s.name, find(&s.address)])).collect();
    json!({"config": c, "applied": applied, "network": network})
}

pub fn save(profile: &ServerProfile, a: &Args) -> Res {
    writable(profile)?;
    let Ok(c) = serde_json::from_value::<Config>(a.0["config"].clone()) else { return fail("Geçersiz değer.") };
    if !["modern", "legacy", "bungeeguard", "none"].contains(&c.forwarding.as_str()) {
        return fail("Geçersiz değer.");
    }
    velocity::save(&profile.path(), &c)?;
    Ok(Value::Null)
}

/// Spypaper'daki bir Paper sunucusunu proxy'ye bağlar: `{"name": …, "address": …}`; listeye arayüz ekler.
pub fn link(p: &Panel, session: &Mutex<Session>, profile: &ServerProfile, a: &Args) -> Res {
    writable(profile)?;
    let target = p.settings().server(a.text("target")).ok_or_else(|| Error::new("Sunucu bulunamadı."))?;
    if !pin_open(session, &target) {
        return Err(Error::new("'{name}' PIN ile korunuyor.").with("name", target.name()).into());
    }
    writable(&target)?;
    velocity::link(&profile.path(), &target.path())?;
    let taken: Vec<String> = serde_json::from_value(a.0["taken"].clone()).unwrap_or_default();
    let address = format!("127.0.0.1:{}", velocity::backend_port(&target.path()));
    Ok(json!({"name": velocity::unique_name(&target.name(), &taken), "address": address}))
}

/// Açık sunuculardaki oyuncular: `{kimlik: [adlar]}`. PIN'i girilmemiş sunucununki verilmez.
pub fn players(p: &Panel, session: &Mutex<Session>, a: &Args) -> Value {
    let ids: Vec<String> = serde_json::from_value(a.0["ids"].clone()).unwrap_or_default();
    let open = ids.iter().filter_map(|id| p.settings().server(id)).filter(|s| pin_open(session, s));
    let all: Map<String, Value> = open.map(|s| (s.id().to_owned(), json!(p.slot(&s).app.online_players()))).collect();
    Value::Object(all)
}
