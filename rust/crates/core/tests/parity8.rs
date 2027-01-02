//! Python sürümüyle karşılaştırma, sekizinci bölüm: Esplora (rust/tools/parity8.py).
use serde_json::{json, Value};
use spypaper_core::esplora::{self, access, chats, skills, Context};
use spypaper_core::{ingame_ai, Settings};
use std::fs;

fn golden() -> Value {
    let all: Value = serde_json::from_str(include_str!("parity.json")).unwrap();
    all["esplora"].clone()
}

fn s(v: &Value) -> String {
    v.as_str().unwrap_or("").to_owned()
}

fn list(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().map(s).collect()
}

fn rows(v: &Value) -> Vec<Value> {
    v.as_array().cloned().unwrap_or_default()
}

fn settings(d: &tempfile::TempDir, values: &Value) -> Settings {
    let out = Settings::open(d.path().join("config.json")).unwrap();
    for (k, v) in values.as_object().unwrap() {
        out.set(k, v.clone()).unwrap();
    }
    out
}

#[test]
fn the_prompt_matches() {
    let g = golden();
    let c = &g["ctx"];
    let leak = |v: &Value| -> &'static str { Box::leak(s(v).into_boxed_str()) };
    let mut ctx = Context {
        name: s(&c["name"]),
        software: s(&c["software"]),
        version: s(&c["version"]),
        state: s(&c["state"]),
        jar: s(&c["jar"]),
        java: s(&c["java"]),
        ram_limits: s(&c["ram_limits"]),
        safe_mode: 1,
        online: Some(list(&c["online"])),
        known: list(&c["known_players"]),
        plugins: list(&c["plugins"]),
        modded: false,
        properties: c["properties"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), s(v))).collect(),
        stats: s(&c["stats"]),
        owner: s(&c["owner"]),
        knowledge: rows(&c["kb"]).iter().map(|r| (leak(&r[0]), leak(&r[1]))).collect(),
        configs: rows(&c["configs"]).iter().map(|r| (s(&r[0]), s(&r[1]))).collect(),
        errors: list(&c["recent_errors"]),
        crash: Some((s(&c["crash"][0]), s(&c["crash"][1]), s(&c["crash"][2]))),
        log: list(&c["log"]),
    };
    assert_eq!(esplora::system(&ctx, "Türkçe", "ACCESS", false), s(&g["system"][0]));
    ctx.safe_mode = 3;
    assert_eq!(esplora::system(&ctx, "English", "", true), s(&g["system"][1]));
    let page = |n: &str| (n == "DashboardPage").then(|| "Panel".to_owned());
    assert_eq!(esplora::guide(&page), s(&g["guide"]));
    for r in rows(&g["redact"]) {
        assert_eq!(esplora::redact(&s(&r[0])), s(&r[1]));
    }
    let d = tempfile::tempdir().unwrap();
    for (p, t) in g["files"].as_object().unwrap() {
        fs::create_dir_all(d.path().join(p).parent().unwrap()).unwrap();
        fs::write(d.path().join(p), s(t)).unwrap();
    }
    for r in rows(&g["configs"]) {
        for (i, modded) in [false, true].into_iter().enumerate() {
            assert_eq!(json!(esplora::configs(d.path(), &s(&r[0]), modded)), r[1][i], "{} {modded}", r[0]);
        }
    }
    for r in rows(&g["knowledge"]) {
        let got: Vec<&str> = esplora::knowledge(&s(&r[0]), "Paper lag").into_iter().map(|k| k.0).collect();
        assert_eq!(json!(got), r[1], "{}", r[0]);
    }
}

#[test]
fn questions_follow_the_server() {
    for r in rows(&golden()["flags"]) {
        let flags = list(&r[0]);
        let flags: Vec<&str> = flags.iter().map(String::as_str).collect();
        assert_eq!(json!(esplora::presets(&flags)), r[1], "{flags:?}");
        assert_eq!(json!(esplora::quick(&flags)), r[2], "{flags:?}");
    }
}

#[test]
fn permissions_match() {
    let g = golden();
    for r in rows(&g["replies"]) {
        let reply = s(&r[0]);
        assert_eq!(json!(access::requests(&reply)), r[1]);
        assert_eq!(json!(access::changes(&reply)), r[2]);
        assert_eq!(access::strip(&reply), s(&r[3]));
    }
    let d = tempfile::tempdir().unwrap();
    let p = settings(&d, &json!({})).add_server(&d.path().to_string_lossy(), "S").unwrap();
    assert_eq!(access::section(&p), s(&g["access"][0]));
    p.set("esplora_access", g["low"]["esplora_access"].clone()).unwrap();
    assert_eq!(access::section(&p), s(&g["access"][1]));
    // yazma izni hiçbir zaman "onaysız" olamaz
    assert_eq!(access::level(&p, "commands.suggest"), access::Level::Ask);
    access::set_level(&p, "settings.write", access::Level::Allow).unwrap();
    assert_eq!(access::level(&p, "settings.write"), access::Level::Ask);
    assert!(access::set_level(&p, "yok", access::Level::Ask).is_err());
    use access::Got;
    let one = |k: &str, a: &str, g| (k.to_owned(), a.to_owned(), g);
    let all = [
        one("lists.read", "", Got::Data("x".repeat(7000))),
        one("players.values", "A", Got::Denied),
        one("a", "", Got::Off),
        one("b", "", Got::Failed("hata".into())),
    ];
    let want = s(&g["message"]);
    let body = |t: &str| t.rsplit_once('\n').unwrap().0.to_owned(); // son satır saattir
    assert_eq!(body(&access::message(&all)), body(&want));
}

#[test]
fn skills_and_style_match() {
    let g = golden();
    for r in rows(&g["skills"]) {
        let got = match skills::parse(&s(&r[0])) {
            Ok(k) => json!([k.name, k.description, k.scope, k.high, k.body, k.to_md()]),
            Err(e) => json!(e.template),
        };
        assert_eq!(got, r[1], "{}", r[0]);
    }
    for r in rows(&g["styles"]) {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(skills::style(&settings(&d, &r[0])), s(&r[1]));
    }
    for r in rows(&g["titles"]) {
        assert_eq!(chats::title(&rows(&r[0])), s(&r[1]));
    }
    for r in rows(&g["chat"]) {
        assert_eq!(ingame_ai::clean(&s(&r[0])), s(&r[1]));
        assert_eq!(ingame_ai::action(&s(&r[0])).unwrap_or(""), s(&r[2]));
    }
}
