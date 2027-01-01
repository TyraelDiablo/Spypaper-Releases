//! Yeni Sunucu Oluştur penceresi.
use crate::call::{clean_path, fail, Args, Res};
use crate::{maps, Panel};
use serde_json::{json, Value};
use spypaper_core::creator::{self, Created, Options};
use spypaper_core::java::{self, JavaManager};
use spypaper_core::software::{self, Kind};
use std::path::{Path, PathBuf};

const RAM: [&str; 7] = ["2G", "3G", "4G", "6G", "8G", "12G", "16G"];

/// Sunucuların konacağı klasör: Belgeler (yoksa kullanıcı klasörü) altında.
fn parent() -> PathBuf {
    let home = std::env::home_dir().unwrap_or_default();
    let docs = ["Documents", "Belgeler"].map(|d| home.join(d)).into_iter().find(|d| d.is_dir());
    docs.unwrap_or(home).join("Minecraft Sunucuları")
}

pub fn form(p: &Panel) -> Value {
    let kinds = Kind::ALL.iter().map(|k| {
        json!({"key": k.key(), "name": k.name(), "proxy": *k == Kind::Velocity, "bedrock": k.is_bedrock(),
            "preview": *k == Kind::BedrockPreview})
    });
    // başka sunucunun kapısı önerilmesin: ikisi birlikte açılamaz
    let used: Vec<String> = p
        .settings()
        .servers()
        .iter()
        .filter_map(|s| spypaper_core::properties::Properties::new(&s.path()).get("server-port"))
        .collect();
    json!({
        "kinds": kinds.collect::<Vec<_>>(),
        "parent": parent(),
        "sep": std::path::MAIN_SEPARATOR_STR,
        "ram": RAM,
        "level_types": creator::LEVEL_TYPES,
        "used_ports": used,
    })
}

fn kind(a: &Args) -> Res<Kind> {
    match Kind::from_key(a.text("kind")) {
        Some(k) => Ok(k),
        None => fail("Geçersiz değer."),
    }
}

pub(crate) fn required_java(k: Kind, version: &str) -> Option<u32> {
    match k {
        Kind::Velocity => Some(21),
        k if k.is_bedrock() => None,
        _ => java::required(version),
    }
}

/// `[[sürüm, gereken Java], …]`, en yeni önce.
pub fn versions(p: &Panel, a: &Args) -> Res {
    let k = kind(a)?;
    let all = software::versions(&p.net(), k)?;
    if all.is_empty() {
        return fail("Bu yazılım için sürüm bulunamadı.");
    }
    Ok(all.iter().map(|v| json!([v, required_java(k, v)])).collect())
}

/// İşin sonucu: `{"server": özet}` ya da yalnızca deneysel sürüm varsa `{"experimental": açıklama}`.
pub fn start(p: &Panel, a: &Args) -> Res {
    let (k, path, name) = (kind(a)?, clean_path(a.text("path")), a.text("name").to_owned());
    if name.is_empty() || path.is_empty() {
        return fail("Sunucu adı ve klasör gerekli.");
    }
    if k != Kind::Velocity && !a.flag("eula") {
        return fail("Sunucuyu çalıştırabilmek için Minecraft EULA'sını kabul etmen gerekiyor.");
    }
    let Some(ram) = RAM.into_iter().find(|r| *r == a.text("ram")) else { return fail("Geçersiz değer.") };
    let map = match &a.0["map"] {
        Value::Null => None,
        m => Some((maps::source(p, m, a.text("version"))?, p.lang().get().lang().to_owned())),
    };
    let o = Options {
        kind: k,
        version: a.text("version").into(),
        experimental: a.flag("experimental"),
        motd: Some(a.text("motd")).filter(|m| !m.is_empty()).unwrap_or("A Minecraft Server").into(),
        port: u16::try_from(a.int("port")).unwrap_or(0),
        max_players: u32::try_from(a.int("max_players")).unwrap_or(0),
        gamemode: a.text("gamemode").into(),
        difficulty: a.text("difficulty").into(),
        online_mode: a.flag("online_mode"),
        whitelist: a.flag("whitelist"),
        eula: a.flag("eula"),
        seed: a.text("seed").into(),
        level_type: a.text("level_type").into(),
        structures: a.flag("structures"),
        map,
    };
    Ok(p.job(move |p, job| {
        // seçilen sürüme uyan Java: hem Forge kurulumu hem sunucunun ilk açılışı için
        let java = required_java(k, &o.version).and_then(|n| JavaManager::new(&p.0.base).best(Some(n)));
        let java = java.map_or("java".to_owned(), |j| j.path.to_string_lossy().into_owned());
        let out = creator::create(&p.net(), Path::new(&path), &o, &java, &mut |a, b| job.progress(a, b), &mut |l| {
            job.log(l)
        })?;
        let jar = match out {
            Created::Start(jar) => jar,
            Created::OnlyExperimental(e) => return Ok(json!({"experimental": p.lang().text(&e)})),
        };
        let s = p.settings().add_server(&path, &name)?;
        for (key, v) in [
            ("jar_name", jar.as_str()),
            ("java_path", &java),
            ("ram_max", ram),
            ("ram_min", if ram == "2G" { "1G" } else { "2G" }),
        ] {
            s.set(key, v)?;
        }
        p.slot(&s);
        p.servers_changed();
        Ok(json!({"server": p.summary(&s)}))
    }))
}
