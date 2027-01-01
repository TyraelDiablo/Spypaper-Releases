//! Arayüz isteklerinin kuralları: kilit, PIN, ayar süzgeci, sunucu ekleme/düzenleme. Ekran görünümü burada denenmez.
use regex::Regex;
use serde_json::{json, Value};
use spypaper_core::auth::{totp, PanelAuth};
use spypaper_core::Settings;
use spypaper_panel::{Panel, Session};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

struct Env {
    dir: tempfile::TempDir,
    panel: Panel,
    me: Mutex<Session>,
}

fn env() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let panel = Panel::new(Settings::open(dir.path().join("config.json")).unwrap());
    Env { dir, panel, me: Mutex::default() }
}

impl Env {
    fn call(&self, method: &str, params: Value) -> Value {
        self.panel.call(&self.me, method, &params)
    }

    fn ok(&self, method: &str, params: Value) -> Value {
        let r = self.call(method, params);
        assert!(r.get("ok").is_some(), "{method}: {r}");
        r["ok"].clone()
    }

    fn code(&self, method: &str, params: Value) -> String {
        self.call(method, params)["code"].as_str().unwrap_or("ok").to_owned()
    }

    fn folder(&self, name: &str) -> String {
        let p = self.dir.path().join(name);
        fs::create_dir_all(&p).unwrap();
        fs::write(p.join("server.jar"), "").unwrap();
        p.to_str().unwrap().to_owned()
    }
}

#[test]
fn a_locked_panel_gives_nothing_away() {
    let e = env();
    let id = e.ok("add", json!({"path": e.folder("a"), "name": "Gizli Sunucu"}))["id"].clone();
    let auth = PanelAuth::new(e.panel.settings());
    auth.set_password("sifre123").unwrap();
    auth.set_totp("JBSWY3DPEHPK3PXP", &[]).unwrap();
    let boot = e.ok("boot", json!({}));
    assert_eq!(boot["locked"], true);
    assert_eq!(boot["lock"], json!({"password": true, "totp": true, "question": null}));
    assert!(boot.get("settings").is_none());
    let rx = e.panel.subscribe();
    for (m, p) in
        [("servers", json!({})), ("browse", json!({"path": "/"})), ("set", json!({"key": "theme", "value": "mor"}))]
    {
        assert_eq!(e.code(m, p), "locked", "{m}");
    }
    assert_eq!(e.code("server.console", json!({"server": id})), "locked");
    assert_eq!(e.code("unlock", json!({"password": "sifre123", "code": "000000"})), "error");
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let code = totp("JBSWY3DPEHPK3PXP", now).unwrap();
    assert!(!e.panel.is_open(&e.me));
    e.ok("unlock", json!({"password": "sifre123", "code": code}));
    assert_eq!(e.ok("servers", json!({}))[0]["name"], "Gizli Sunucu");
    // başka oturum hâlâ kilitli ve olay almaz
    let other = Mutex::new(Session::default());
    assert_eq!(e.panel.call(&other, "servers", &json!({}))["code"], "locked");
    e.ok("set", json!({"key": "theme", "value": "mor"}));
    let event = rx.recv_timeout(Duration::from_secs(3)).unwrap();
    assert!(e.panel.may_see(&e.me, &event) && !e.panel.may_see(&other, &event));
    // masaüstünde "açılırken sor" kapalıysa kilitsiz başlar
    assert!(e.panel.is_open(&Mutex::new(e.panel.desktop_session())));
    auth.set_when(true, true).unwrap();
    assert!(!e.panel.is_open(&Mutex::new(e.panel.desktop_session())));
}

#[test]
fn server_pin_is_enforced_per_session() {
    let e = env();
    let s = e.ok("add", json!({"path": e.folder("a"), "name": "A", "pin_on": true, "pin": "1234"}));
    assert_eq!((s["pin"] == true, s.get("pin_hash")), (true, None));
    let p = |extra: Value| {
        let mut v = json!({"server": s["id"]});
        v.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        v
    };
    for m in ["open", "start", "stop", "send", "console", "dashboard", "notes", "edit", "remove", "safe_mode"] {
        assert_eq!(e.code(&format!("server.{m}"), p(json!({}))), "pin", "{m}");
    }
    assert_eq!(e.code("server.unlock", p(json!({"pin": "0000"}))), "error");
    e.ok("server.unlock", p(json!({"pin": "1234"})));
    e.ok("server.open", p(json!({})));
    assert_eq!(e.panel.call(&Mutex::default(), "server.open", &p(json!({})))["code"], "pin");
    // güvenli modu yükseltmek serbest, düşürmek PIN ister
    e.ok("server.safe_mode", p(json!({"level": 3})));
    assert_eq!(e.code("server.safe_mode", p(json!({"level": 0}))), "error");
    assert_eq!(e.code("server.perf_enabled", p(json!({"on": false}))), "error");
    e.ok("server.safe_mode", p(json!({"level": 2, "pin": "1234"})));
    assert!(e.ok("server.send", p(json!({"cmd": "/minecraft:stop"})))["block"].is_string());
    assert_eq!(e.ok("server.send", p(json!({"cmd": "say x"})))["confirm"], "");
    // art arda yanlış PIN bekletir; doğrusu da o sırada geçmez
    (0..5).for_each(|_| drop(e.call("server.unlock", p(json!({"pin": "9999"})))));
    assert_eq!(e.code("server.unlock", p(json!({"pin": "1234"}))), "error");
}

#[test]
fn only_ui_settings_can_be_changed() {
    let e = env();
    e.ok("set", json!({"key": "font_scale", "value": 1.2}));
    for (k, v) in [
        ("servers", json!([])),
        ("panel_auth", json!({})),
        ("web_sessions", json!([])),
        ("ai", json!({})),
        ("theme", json!(3)),
        ("nav_width", json!("geniş")),
        ("page_names", json!(null)),
    ] {
        assert_eq!(e.code("set", json!({"key": k, "value": v})), "error", "{k}");
    }
    e.panel.settings().set("ai", json!({"key": "gizli-anahtar"})).unwrap();
    assert!(!e.ok("boot", json!({})).to_string().contains("gizli-anahtar"));
    e.ok("set", json!({"key": "language", "value": "en"}));
    assert_eq!(e.ok("strings", json!({}))["Sunucular"], "Servers");
    assert_eq!(e.call("yok", json!({}))["err"], "Unknown request.");
}

#[test]
fn servers_are_added_edited_and_removed() {
    let e = env();
    let (a, b) = (e.folder("a"), e.folder("b"));
    let id = e.ok("add", json!({"path": format!(" \"{a}/\" "), "name": "A", "ram_max": "6G"}))["id"].clone();
    assert_eq!(e.ok("servers", json!({}))[0]["ram_max"], "6G");
    for bad in [&a, "goreli/yol", "", "/yok/boyle/klasor"] {
        assert_eq!(e.code("add", json!({"path": bad, "name": "x"})), "error", "{bad}");
    }
    assert_eq!(e.code("add", json!({"path": b, "pin_on": true, "pin": "12a4"})), "error");
    assert_eq!(e.ok("servers", json!({})).as_array().unwrap().len(), 1);
    let s = e.ok("server.edit", json!({"server": id, "path": b, "name": "Yeni", "pin_on": true, "pin": "4321"}));
    assert_eq!((s["name"].as_str(), s["path"].as_str()), (Some("Yeni"), Some(b.as_str())));
    e.ok("server.notes", json!({"server": id})); // PIN'i koyan oturum dışarıda kalmaz
                                                 // boş PIN: eskisi kalır; kapatılınca kalkar
    assert_eq!(e.ok("server.edit", json!({"server": id, "path": b, "pin_on": true, "pin": ""}))["pin"], true);
    assert_eq!(e.ok("server.edit", json!({"server": id, "path": b, "pin_on": false}))["pin"], false);
    assert_eq!(e.ok("server.start", json!({"server": id}))["need"], "eula");
    assert!(!Path::new(&b).join("eula.txt").exists());
    e.ok("server.remove", json!({"server": id}));
    assert!(Path::new(&b).join("server.jar").exists() && e.ok("servers", json!({})) == json!([]));
}

/// Arayüzdeki her metnin çevirisi olmalı (yeniler: src/tools/translations/99_ui.tsv).
#[test]
fn every_ui_text_is_translated() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let en: Value = serde_json::from_str(spypaper_panel::assets::locale("en").unwrap()).unwrap();
    let s = r#"(?:'((?:[^'\\]|\\.)*)'|"((?:[^"\\]|\\.)*)")"#;
    let calls = Regex::new(&format!(r"\bt\({s}|\btoggle\('\w+', {s}, {s}")).unwrap();
    let rust = Regex::new(r#"(?:Error::new|fail)\(\s*"((?:[^"\\]|\\.)*)""#).unwrap();
    let data = Regex::new(s).unwrap();
    let mut all = BTreeSet::new();
    let mut take = |re: &Regex, text: &str, keep: &dyn Fn(&str) -> bool| {
        for c in re.captures_iter(text) {
            let found = c.iter().skip(1).flatten().map(|m| m.as_str());
            all.extend(
                found.filter(|t| keep(t)).map(|t| t.replace("\\n", "\n").replace("\\'", "'").replace("\\\"", "\"")),
            );
        }
    };
    for d in ["../../ui", "../../ui/pages"] {
        for f in fs::read_dir(root.join(d))
            .unwrap()
            .flatten()
            .map(|f| f.path())
            .filter(|f| f.extension().is_some_and(|x| x == "js"))
        {
            take(&calls, &fs::read_to_string(f).unwrap(), &|_| true);
        }
    }
    // listelerde duran başlık ve açıklamalar
    let sentence = |t: &str| t.chars().next().is_some_and(char::is_uppercase) && !t.ends_with("Page") && t != "Java";
    for f in ["nav.js", "theme.js", "serverform.js", "pages/dashboard.js"] {
        take(&data, &fs::read_to_string(root.join("../../ui").join(f)).unwrap(), &sentence);
    }
    for f in ["call.rs", "lib.rs", "dashboard.rs"] {
        take(&rust, &fs::read_to_string(root.join("src").join(f)).unwrap(), &|_| true);
    }
    // özel adlar, kısaltmalar ve MODDED listesi çevrilmez
    let fixed = [
        "Java", "TPS", "MSPT", "RAM", "CPU", "Discord", "Esplora", "Fabric", "Quilt", "Forge", "NeoForge", "Vanilla",
        "Enter", "Escape",
    ];
    let missing: Vec<_> = all.iter().filter(|t| en.get(t).is_none() && !fixed.contains(&t.as_str())).collect();
    assert!(all.len() > 200, "{}", all.len());
    assert!(missing.is_empty(), "çevirisi yok: {missing:#?}");
}
