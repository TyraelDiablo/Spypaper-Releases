//! Spypaper Remote: panelin ev ağından (ya da Tailscale ile dışarıdan) telefondan açılması. Aynı arayüz sunulur; cihazın
//! ne yapabileceği eşlenirken seçilir. 3.0'daki modemde port açma ve tünel bilerek yoktur: bağlantı şifresizdir.
use crate::call::{fail, Args, Res};
use crate::role::Role;
use crate::web::{devices, save_devices, Device, Web};
use crate::Panel;
use serde_json::{json, Map, Value};
use spypaper_core::error::Error;
use spypaper_core::net;
use std::sync::Arc;
use std::thread;
use std::time::Duration;
use tiny_http::Server;

const PORT: u16 = 8765;

/// Çalışan paylaşım.
pub(crate) struct Running {
    server: Arc<Server>,
    web: Arc<Web>,
    port: u16,
}

fn saved(p: &Panel) -> Map<String, Value> {
    p.settings().get("remote").as_object().cloned().unwrap_or_default()
}

fn port_of(p: &Panel) -> u16 {
    saved(p).get("port").and_then(Value::as_u64).and_then(|n| u16::try_from(n).ok()).filter(|n| *n > 0).unwrap_or(PORT)
}

fn open(p: &Panel) -> Result<(), Error> {
    let mut now = p.0.remote.lock().unwrap();
    if now.is_some() {
        return Ok(());
    }
    let port = port_of(p);
    // yeniden açılırken önceki dinleyicinin kapanması birkaç ms sürer
    let mut tries = 0..20;
    let server = loop {
        match Server::http(("0.0.0.0", port)) {
            Ok(s) => break s,
            Err(_) if tries.next().is_some() => thread::sleep(Duration::from_millis(50)),
            Err(e) => {
                let text = Error::new("Başlatılamadı (port {port} kullanımda olabilir): {e}");
                return Err(text.with("port", port).with("e", e));
            }
        }
    };
    let (server, web) = (Arc::new(server), Web::remote(p.clone()));
    let (s, w) = (server.clone(), web.clone());
    thread::spawn(move || w.run(&s));
    *now = Some(Running { server, web, port });
    Ok(())
}

pub(crate) fn close(p: &Panel) {
    if let Some(r) = p.0.remote.lock().unwrap().take() {
        r.web.stop();
        r.server.unblock();
    }
}

/// Spypaper açılırken: kullanıcı açık bıraktıysa başlatılır.
pub(crate) fn resume(p: &Panel) {
    if saved(p).get("enabled") == Some(&Value::Bool(true)) {
        if let Err(e) = open(p) {
            eprintln!("[remote] {e}");
        }
    }
}

pub fn load(p: &Panel) -> Value {
    let now = p.0.remote.lock().unwrap();
    let port = now.as_ref().map_or_else(|| port_of(p), |r| r.port);
    let list: Vec<String> = net::local_addresses().iter().map(|ip| format!("http://{ip}:{port}")).collect();
    let device =
        |d: &Device| json!({"id": d.id, "name": d.name, "role": d.role.key(), "since": d.since, "seen": d.seen});
    let code = now.as_ref().and_then(|r| r.web.current_code());
    json!({
        "on": now.is_some(), "port": port, "addresses": list, "code": code.map(|(text, left)| json!({"text": text, "left": left})),
        "devices": devices(p).iter().map(device).collect::<Vec<_>>(),
    })
}

pub fn set(p: &Panel, a: &Args) -> Res {
    let mut all = saved(p);
    if let Some(n) = a.0["port"].as_u64() {
        let Some(n) = u16::try_from(n).ok().filter(|n| *n >= 1024) else {
            return fail("Port 1024-65535 arasında olmalı.");
        };
        all.insert("port".into(), n.into());
    }
    let on = a.0["on"].as_bool().unwrap_or_else(|| p.0.remote.lock().unwrap().is_some());
    all.insert("enabled".into(), on.into());
    p.settings().set("remote", Value::Object(all))?;
    close(p);
    if on {
        if let Err(e) = open(p) {
            let mut all = saved(p);
            all.insert("enabled".into(), false.into());
            p.settings().set("remote", Value::Object(all))?;
            return Err(e.into());
        }
    }
    Ok(load(p))
}

/// Yeni eşleşme kodu ve seçilen adresin QR'ı.
pub fn code(p: &Panel, a: &Args) -> Res {
    let role = Role::from_key(a.text("role")).ok_or_else(|| Error::new("Geçersiz değer."))?;
    let now = p.0.remote.lock().unwrap();
    let Some(r) = now.as_ref() else {
        return fail("Kapalı. Açınca telefon bu bilgisayardaki Spypaper'a bağlanabilir.");
    };
    let ips = net::local_addresses();
    let at = a.text("address");
    let list: Vec<String> = ips.iter().map(|ip| format!("http://{ip}:{}", r.port)).collect();
    let Some(base) = list.iter().find(|x| *x == at).or(list.first()) else {
        return fail("Bu bilgisayarın ağ adresi bulunamadı.");
    };
    let text = r.web.new_code(role);
    let url = format!("{base}/#k={text}");
    let (_, left) = r.web.current_code().unwrap_or_default();
    Ok(json!({"text": text, "url": url, "qr": crate::system::qr(&url), "left": left}))
}

/// Cihazın yetkisini değiştirir, adını değiştirir ya da eşleşmesini kaldırır.
pub fn device(p: &Panel, a: &Args) -> Res {
    let (id, mut all) = (a.text("id"), devices(p));
    let Some(i) = all.iter().position(|d| d.id == id) else { return fail("Cihaz bulunamadı.") };
    if a.flag("remove") {
        all.remove(i);
    } else {
        if let Some(r) = Role::from_key(a.text("role")) {
            all[i].role = r;
        }
        let name: String = a.text("name").chars().take(40).collect();
        if !name.is_empty() {
            all[i].name = name;
        }
    }
    save_devices(p, &all);
    if let Some(r) = p.0.remote.lock().unwrap().as_ref().filter(|_| a.flag("remove")) {
        r.web.forget(id);
    }
    Ok(load(p))
}
