//! Arayüz isteklerinin kuralları: kilit, PIN, ayar süzgeci, sunucu ekleme/düzenleme. Ekran görünümü burada denenmez.
use regex::Regex;
use serde_json::{json, Value};
use spypaper_core::auth::{totp, PanelAuth};
use spypaper_core::Settings;
use spypaper_panel::{Panel, Session};
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

#[path = "../../core/tests/common/mod.rs"]
mod common;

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
    assert_eq!(boot["lock"], json!({"sleep": false, "password": true, "totp": true, "question": null}));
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
fn a_sleeping_panel_needs_its_pin() {
    let e = env();
    e.ok("add", json!({"path": e.folder("a"), "name": "A"}));
    assert_eq!(e.ok("sleep", json!({}))["need"], "pin");
    assert_eq!(e.code("sleep", json!({"pin": "12"})), "error");
    assert_eq!(e.code("asleep", json!({})), "error"); // uyanıkken yok
    e.ok("sleep", json!({"pin": "1234"}));
    assert_eq!(e.ok("boot", json!({}))["lock"], json!({"sleep": true, "pin": true}));
    assert_eq!(e.ok("asleep", json!({})), json!([["A", false, 0, null]]));
    for m in ["servers", "sleep", "strings2"] {
        assert_eq!(e.code(m, json!({"pin": "1234"})), "locked");
    }
    // panel kilidini açan istek uykudan çıkarmaz
    e.call("unlock", json!({}));
    assert_eq!(e.code("servers", json!({})), "locked");
    assert_eq!(e.code("wake", json!({"pin": "4321"})), "error");
    e.ok("wake", json!({"pin": "1234"}));
    assert_eq!(e.ok("sleep", json!({})), json!({})); // PIN artık var
    e.ok("wake", json!({"pin": "1234"}));
    // panel doğrulaması kuruluysa PIN'in yerine geçer
    PanelAuth::new(e.panel.settings()).set_password("sifre123").unwrap();
    e.ok("unlock", json!({"password": "sifre123"}));
    e.ok("sleep", json!({}));
    assert_eq!(e.code("wake", json!({"pin": "1234"})), "error");
    e.ok("wake", json!({"password": "sifre123"}));
    assert_eq!(e.ok("servers", json!({})).as_array().unwrap().len(), 1);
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

/// İş bitene kadar sorar; sonuç ya da hata.
fn finish(e: &Env, id: &Value) -> Value {
    for _ in 0..200 {
        let r = e.call("job", json!({"id": id}));
        if r["ok"].get("got").is_none() {
            return r;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    panic!("iş bitmedi");
}

fn site(builds: &str) -> common::Web {
    let api = "https://fill.papermc.io/v3/projects/paper";
    let page = |s: String| common::Page::from(s.into_bytes());
    common::serve(HashMap::from([
        (api.into(), page(r#"{"versions": {"1.21": ["1.21.4", "1.21.4-rc1", "1.21"], "1.8": ["1.8.8"]}}"#.into())),
        (format!("{api}/versions/1.21.4/builds"), page(builds.into())),
        ("https://s/paper.jar".into(), page("jar".into())),
    ]))
}

const BUILD: &str = r#"[{"id": 7, "channel": "KANAL", "downloads": {"server:default":
    {"name": "paper-1.21.4-7.jar", "url": "https://s/ADRES", "size": 3, "checksums": {}}}}]"#;

fn order(path: &Path, more: Value) -> Value {
    let mut v = json!({"kind": "paper", "version": "1.21.4", "name": "Yeni", "path": path, "ram": "4G", "port": 25570,
        "max_players": 8, "motd": "Merhaba\nop=Ali", "gamemode": "creative", "difficulty": "hard", "online_mode": true,
        "whitelist": true, "seed": "123", "level_type": "minecraft:flat", "structures": false, "eula": true});
    v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    v
}

#[test]
fn a_new_server_is_downloaded_and_registered() {
    let e = env();
    let web = site(&BUILD.replace("KANAL", "STABLE").replace("ADRES", "paper.jar"));
    e.panel.use_mirror(&web.base);
    assert_eq!(e.ok("versions", json!({"kind": "paper"})), json!([["1.21.4", 21], ["1.21", 21], ["1.8.8", 8]]));
    let dir = e.dir.path().join("Sunucular").join("Yeni");
    for bad in [json!({"eula": false}), json!({"kind": "x"}), json!({"name": " "}), json!({"ram": "4G -jar x"})] {
        assert_eq!(e.code("create", order(&dir, bad)), "error");
    }
    for bad in [json!({"port": 80}), json!({"seed": "a b"}), json!({"gamemode": "x\ny=1"}), json!({"path": "goreli"})] {
        let id = e.ok("create", order(&dir, bad.clone()));
        assert!(finish(&e, &id)["err"].is_string(), "{bad}");
    }
    assert!(!dir.exists());
    let id = e.ok("create", order(&dir, json!({})));
    let s = finish(&e, &id)["ok"]["done"]["server"].clone();
    assert_eq!((s["name"].as_str(), s["jar_name"].as_str()), (Some("Yeni"), Some("paper-1.21.4-7.jar")));
    assert_eq!(fs::read_to_string(dir.join("paper-1.21.4-7.jar")).unwrap(), "jar");
    let props = fs::read_to_string(dir.join("server.properties")).unwrap();
    for line in
        ["motd=Merhaba op=Ali", "server-port=25570", "level-seed=123", "level-type=minecraft:flat", "white-list=true"]
    {
        assert!(props.lines().any(|l| l == line), "{line}\n{props}");
    }
    assert!(fs::read_to_string(dir.join("eula.txt")).unwrap().contains("eula=true"));
    // dolu klasöre kurulmaz ve içindekilere dokunulmaz
    let id = e.ok("create", order(&dir, json!({})));
    assert!(finish(&e, &id)["err"].is_string() && dir.join("eula.txt").exists());
    assert_eq!(e.ok("servers", json!({})).as_array().unwrap().len(), 1);
}

#[test]
fn a_failed_installation_leaves_nothing_behind() {
    let e = env();
    let web = site(&BUILD.replace("KANAL", "ALPHA").replace("ADRES", "yok.jar"));
    e.panel.use_mirror(&web.base);
    let dir = e.dir.path().join("bos");
    fs::create_dir(&dir).unwrap();
    let id = e.ok("create", order(&dir, json!({})));
    assert!(finish(&e, &id)["ok"]["done"]["experimental"].is_string());
    let id = e.ok("create", order(&dir, json!({"experimental": true})));
    assert!(finish(&e, &id)["err"].as_str().unwrap().contains("404"));
    assert!(dir.is_dir() && fs::read_dir(&dir).unwrap().next().is_none());
    assert_eq!(e.ok("servers", json!({})), json!([]));
    assert_eq!(e.code("job", json!({"id": "999"})), "error");
}

#[test]
fn settings_page_checks_before_writing() {
    let e = env();
    let path = e.folder("a");
    let file = Path::new(&path).join("server.properties");
    fs::write(&file, "# not\nmotd=A\npvp=true\n").unwrap();
    let id = e.ok("add", json!({"path": path, "name": "A"}))["id"].clone();
    let p = |v: Value| {
        let mut o = json!({"server": id});
        o.as_object_mut().unwrap().extend(v.as_object().unwrap().clone());
        o
    };
    let d = e.ok("server.settings", p(json!({})));
    assert_eq!(d["props"], json!([["motd", "A"], ["pvp", "true"]]));
    for bad in [
        json!({"ram_max": "4"}),
        json!({"ram_max": "4G -jar x"}),
        json!({"ram_max": "ğ"}),
        json!({"ram_min": "8G", "ram_max": "4096M"}),
        json!({"java_args": "-jar x.jar"}),
        json!({"props": {"yeni-ayar": "1"}}),
    ] {
        let mut v = bad.clone();
        v["props"]["motd"] = json!("B");
        assert_eq!(e.code("server.save_settings", p(v)), "error", "{bad}");
    }
    assert_eq!(fs::read_to_string(&file).unwrap(), "# not\nmotd=A\npvp=true\n");
    e.ok(
        "server.save_settings",
        p(json!({"ram_max": "6G", "backup_keep": 5, "auto_restart": true, "props": {"motd": "B\nx=1"}})),
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), "# not\nmotd=B x=1\npvp=true\n");
    let d = e.ok("server.settings", p(json!({})));
    assert_eq!((&d["ram_max"], &d["backup_keep"], &d["auto_restart"]), (&json!("6G"), &json!(5), &json!(true)));
    for bad in ["", "AAAA", "iVBORw0KGgo="] {
        assert_eq!(e.code("server.set_icon", p(json!({"png": bad}))), "error");
    }
    let b = json!({"dimension": "minecraft:overworld", "x": 0, "z": 0, "size": 100, "form": {"x1": 5}});
    assert_eq!(e.ok("server.border", p(b)), json!(["worldborder center 0.0 0.0", "worldborder set 100.0"]));
    assert_eq!(e.ok("server.settings", p(json!({})))["border"]["x1"], 5);
    assert_eq!(e.code("server.border", p(json!({"dimension": "x", "remove": true}))), "error");
    // güvenli mod Yüksek: salt okunur
    e.ok("server.safe_mode", p(json!({"level": 3})));
    for m in ["save_settings", "set_icon", "border", "use_java", "get_java"] {
        assert_eq!(
            e.code(&format!("server.{m}"), p(json!({"remove": true, "dimension": "minecraft:overworld"}))),
            "error",
            "{m}"
        );
    }
}

#[test]
fn log_page_reads_only_the_listed_files() {
    let e = env();
    let path = e.folder("a");
    let logs = Path::new(&path).join("logs");
    fs::create_dir(&logs).unwrap();
    let line = |t: &str, m: &str| format!("[{t}] [Server thread/INFO]: {m}\n");
    let live = logs.join("latest.log");
    fs::write(&live, line("10:00:00", "Ali joined the game") + &line("10:00:01", "sıradan satır")).unwrap();
    let gz = fs::File::create(logs.join("2026-01-02-1.log.gz")).unwrap();
    let mut gz = flate2::write::GzEncoder::new(gz, flate2::Compression::fast());
    std::io::Write::write_all(&mut gz, line("09:00:00", "<Veli> selam").as_bytes()).unwrap();
    gz.finish().unwrap();
    let id = e.ok("add", json!({"path": path, "name": "A"}))["id"].clone();
    let get = |file: &str, gen: Value, after: u64| {
        e.ok("server.events", json!({"server": id, "file": file, "gen": gen, "after": after}))
    };
    let a = get("", Value::Null, 0);
    assert_eq!((a["total"].as_u64(), a["events"].as_array().unwrap().len()), (Some(2), 1));
    assert_eq!((&a["events"][0][1], &a["events"][0][2]), (&json!("join"), &json!("Ali")));
    let mut f = fs::OpenOptions::new().append(true).open(&live).unwrap();
    std::io::Write::write_all(&mut f, line("10:00:02", "Ali left the game").as_bytes()).unwrap();
    let b = get("", a["gen"].clone(), 2);
    assert_eq!((b["events"].as_array().unwrap().len(), &b["events"][0][1]), (1, &json!("leave")));
    assert_eq!(e.ok("server.log_files", json!({"server": id})), json!([["2026-01-02-1.log.gz", "02.01.2026"]]));
    assert_eq!(get("2026-01-02-1.log.gz", Value::Null, 0)["events"][0][3], "<Veli> selam");
    for bad in ["../server.jar", "latest.log", "/etc/passwd"] {
        assert_eq!(e.code("server.events", json!({"server": id, "file": bad})), "error", "{bad}");
    }
}

#[test]
fn homes_and_sanctions_are_checked() {
    let e = env();
    let path = e.folder("a");
    fs::write(Path::new(&path).join("ops.json"), r#"[{"name": "Ali"}]"#).unwrap();
    fs::write(
        Path::new(&path).join("usercache.json"),
        r#"[{"name": "Veli", "uuid": "f6ad6b91-4fcb-3ce6-9a6d-4e0f2d0c0b11"}]"#,
    )
    .unwrap();
    let data = Path::new(&path).join("world/playerdata");
    fs::create_dir_all(&data).unwrap();
    fs::write(data.join("f6ad6b91-4fcb-3ce6-9a6d-4e0f2d0c0b11.dat"), "bozuk").unwrap();
    let id = e.ok("add", json!({"path": path, "name": "A"}))["id"].clone();
    let p = |v: Value| {
        let mut o = json!({"server": id, "uuid": "f6ad6b91-4fcb-3ce6-9a6d-4e0f2d0c0b11"});
        o.as_object_mut().unwrap().extend(v.as_object().unwrap().clone());
        o
    };
    let all = e.ok("server.players", p(json!({})));
    assert_eq!((all.as_array().unwrap().len(), &all[0]["name"], &all[0]["online"]), (1, &json!("Veli"), &json!(false)));
    let d = e.ok("server.player", p(json!({})));
    assert_eq!((&d["data"], &d["stats"], &d["homes"]), (&Value::Null, &Value::Null, &json!([])));
    assert_eq!(e.code("server.player", p(json!({"uuid": "../../x"}))), "error");
    let home = |v: Value| {
        let mut h = json!({"name": "Ev", "dim": "minecraft:overworld", "x": 1.25, "y": 64, "z": -3});
        h.as_object_mut().unwrap().extend(v.as_object().unwrap().clone());
        p(h)
    };
    for bad in [
        json!({"name": " "}),
        json!({"dim": "minecraft:overworld run op Ali"}),
        json!({"x": null}),
        json!({"y": 9999}),
        json!({"z": 4e7}),
    ] {
        assert_eq!(e.code("server.home_add", home(bad.clone())), "error", "{bad}");
    }
    e.ok("server.home_add", home(json!({})));
    let h = e.ok("server.home_add", home(json!({"name": "EV", "x": 7})));
    assert_eq!(h, json!([{"dim": "minecraft:overworld", "x": 7.0, "y": 64.0, "z": -3.0, "name": "EV"}]));
    (1..10).for_each(|i| drop(e.ok("server.home_add", home(json!({"name": i.to_string()})))));
    assert_eq!(e.code("server.home_add", home(json!({"name": "on birinci"}))), "error");
    e.ok("server.home_remove", p(json!({"name": "EV"})));
    // kapalı sunucuya komut gitmez, sicile de yazılmaz
    for (m, v) in [
        ("punish", json!({"kind": "kick", "name": "Veli"})),
        ("punish", json!({"kind": "ban", "name": "@a"})),
        ("punish", json!({"kind": "warn", "name": "Veli", "reason": ""})),
        ("access", json!({"what": "op", "name": "a b"})),
        ("access", json!({"what": "stop", "name": "Veli"})),
        ("player_act", json!({"action": "heal"})),
        ("player_act", json!({"action": "give", "item": "stone 64 run", "amount": 1})),
        ("player_act", json!({"action": "to", "target": "@e"})),
    ] {
        assert_eq!(e.code(&format!("server.{m}"), p(v.clone())), "error", "{m} {v}");
    }
    let a = e.ok("server.admin", p(json!({})));
    assert_eq!((&a["ops"], &a["log"], &a["whitelist"]), (&json!(["Ali"]), &json!([]), &json!([])));
    // güvenli mod, sunucu kapalı olsa da önce denetlenir
    e.ok("server.safe_mode", p(json!({"level": 1})));
    assert!(e.ok("server.punish", p(json!({"kind": "ban", "name": "Veli"})))["confirm"].is_string());
    e.ok("server.safe_mode", p(json!({"level": 2})));
    assert!(e.ok("server.player_act", p(json!({"action": "kill"})))["block"].is_string());
    e.ok("server.safe_mode", p(json!({"level": 3})));
    assert_eq!(e.code("server.player_delete", p(json!({}))), "error");
    e.ok("server.safe_mode", p(json!({"level": 0})));
    assert_eq!(e.ok("server.player_delete", p(json!({}))), 1);
    assert_eq!(e.ok("server.players", p(json!({}))), json!([]));
}

fn sha(b: &[u8]) -> String {
    use sha1::{Digest, Sha1};
    Sha1::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}

#[test]
fn plugins_are_uploaded_installed_and_updated() {
    let e = env();
    let path = e.folder("a");
    fs::write(Path::new(&path).join("paper-1.21.4-7.jar"), "").unwrap();
    let id = e.ok("add", json!({"path": path, "name": "A", "jar_name": "paper-1.21.4-7.jar"}))["id"].clone();
    let sid = id.as_str().unwrap();
    let dir = Path::new(&path).join("plugins");
    let names = || {
        let mut v: Vec<String> =
            fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        v.sort();
        v
    };
    let up = |name: &str, body: &[u8]| e.panel.upload(&e.me, sid, name, &mut &body[..]);
    assert_eq!(up("Eski-1.jar", b"PKeski")["ok"]["items"][0]["name"], "Eski-1.jar");
    for (name, body) in
        [("x.jar", &b"MZ"[..]), ("x.jar", b""), ("../x.jar", b"PKx"), ("x.exe", b"PKx"), (".jar", b"PKx")]
    {
        assert!(up(name, body)["err"].is_string(), "{name}");
    }
    assert_eq!(names(), ["Eski-1.jar"]);
    assert!(e.panel.upload(&Mutex::default(), "yok", "a.jar", &mut &b"PK"[..])["err"].is_string());

    let api = "https://api.modrinth.com/v2";
    let ver = |id: &str, project: &str, n: &str, file: &str, date: &str, deps: Value| {
        json!({"id": id, "project_id": project, "version_number": n, "version_type": "release", "game_versions": ["1.21.4"],
            "date_published": date, "dependencies": deps, "files": [{"url": format!("https://cdn.modrinth.com/{file}"),
            "filename": file, "size": 5, "primary": true, "hashes": {"sha1": sha(format!("PK{file}").as_bytes())}}]})
    };
    let old = ver("v1", "esk", "1", "Eski-1.jar", "2026-01-01", json!([]));
    let need = json!([{"project_id": "lib", "dependency_type": "required"}, {"project_id": "yok", "dependency_type": "required"},
        {"project_id": "ops", "dependency_type": "optional"}]);
    let new = ver("v2", "esk", "2", "Eski-2.jar", "2026-02-01", need);
    let q = "loaders=%5B%22paper%22%5D&game_versions=%5B%221.21.4%22%5D";
    let page = |v: Value| common::Page::from(v.to_string().into_bytes());
    let file = |n: &str| common::Page::from(format!("PK{n}").into_bytes());
    let lib = ver("l1", "lib", "5", "Lib.jar", "2026-01-01", json!([]));
    let web = common::serve(HashMap::from([
        (format!("{api}/project/esk/version?{q}"), page(json!([new, old]))),
        (format!("{api}/project/lib/version?{q}"), page(json!([lib]))),
        (format!("{api}/project/yok/version?{q}"), page(json!([]))),
        (format!("{api}/project/yok"), page(json!({"title": "Eksik"}))),
        (format!("{api}/version_files"), page(json!({(sha(b"PKeski")): old}))),
        (format!("{api}/version_files/update"), page(json!({(sha(b"PKeski")): new}))),
        ("https://cdn.modrinth.com/Eski-2.jar".into(), file("Eski-2.jar")),
        ("https://cdn.modrinth.com/Lib.jar".into(), file("Lib.jar")),
    ]));
    e.panel.use_mirror(&web.base);
    let d = e.ok("server.plugins", json!({"server": id}));
    assert_eq!((&d["type"], &d["modded"]), (&json!("plugin"), &json!(false)));
    let f = json!({"server": id, "id": "esk", "version": "v2", "loaders": ["paper", "kötü"], "mc": "1.21.4"});
    let all = e.ok("server.modrinth_versions", f.clone());
    assert_eq!(
        (all[0]["file"].as_str(), all[0]["deps"].as_u64(), &all[1]["installed"]),
        (Some("Eski-2.jar"), Some(2), &json!(true))
    );
    // eski sürümün yerine geçer, bağımlılığı da gelir, bulunamayan söylenir
    let r = finish(&e, &e.ok("server.modrinth_install", f));
    assert_eq!(r["ok"]["done"], json!({"files": ["Eski-2.jar", "Lib.jar"], "missing": ["Eksik"]}));
    assert_eq!(names(), ["Eski-2.jar", "Lib.jar"]);
    // güncelleme: yeni dosya doğrulanınca eskisi silinir
    for n in names() {
        e.ok("server.plugin_remove", json!({"server": id, "file": n}));
    }
    up("Eski-1.jar", b"PKeski");
    let found = finish(&e, &e.ok("server.plugin_updates", json!({"server": id})));
    assert_eq!(found["ok"]["done"], json!([["Eski-1.jar", "1", "2"]]));
    let done = finish(&e, &e.ok("server.plugin_updates", json!({"server": id, "apply": true})));
    assert_eq!(done["ok"]["done"], json!({"done": 1, "failed": []}));
    assert_eq!(names(), ["Eski-2.jar"]);
    let off = e.ok("server.plugin_toggle", json!({"server": id, "file": "Eski-2.jar"}));
    assert_eq!((&off["items"][0]["file"], &off["items"][0]["on"]), (&json!("Eski-2.jar.disabled"), &json!(false)));
    for bad in ["../server.jar", "yok.jar"] {
        assert_eq!(e.code("server.plugin_remove", json!({"server": id, "file": bad})), "error");
    }
    e.ok("server.safe_mode", json!({"server": id, "level": 3}));
    assert!(up("b.jar", b"PK")["err"].is_string());
}

/// Geri alınamaz işlemler arayüze güvenmez: kilit, ad onayı ve durum burada denetlenir.
#[test]
fn danger_zone_checks_every_step() {
    let e = env();
    let path = e.folder("a");
    let sp = Path::new(&path);
    let put = |f: &str| {
        let f = sp.join(f);
        fs::create_dir_all(f.parent().unwrap()).unwrap();
        fs::write(f, "x").unwrap();
    };
    fs::write(sp.join("server.properties"), "level-name=world\nlevel-seed=42\n").unwrap();
    for f in
        ["world/level.dat", "world/region/r.0.0.mca", "world/playerdata/a.dat", "world_nether/DIM-1/region/r.0.0.mca"]
    {
        put(f);
    }
    let id = e.ok("add", json!({"path": path, "name": "Ana Sunucu"}))["id"].clone();
    let p = |v: Value| {
        let mut v = v;
        v["server"] = id.clone();
        v
    };
    let why = |m: &str, v: Value| e.call(m, p(v))["err"].as_str().unwrap_or("").to_owned();
    let reset = json!({"op": "reset", "dims": ["nether"], "seed_mode": "random", "backup": true, "name": "Ana Sunucu"});
    assert_eq!(e.ok("server.danger", p(json!({}))), json!({"open": false, "pin": false}));
    assert!(why("server.danger_act", reset.clone()).contains("kilitli"));
    assert!(why("server.danger_players", json!({"file": "x.zip"})).contains("kilitli"));
    assert!(why("server.danger_unlock", json!({"answer": "ana sunucu"})).contains("eşleşmiyor"));
    e.ok("server.danger_unlock", p(json!({"answer": "Ana Sunucu"})));
    assert_eq!(e.ok("server.danger", p(json!({})))["open"], true);
    // başka bir oturum için kilitli kalır
    let other = e.panel.call(&Mutex::default(), "server.danger", &p(json!({})));
    assert_eq!(other["ok"]["open"], false);

    let act = |v: Value| finish(&e, &e.ok("server.danger_act", p(v)))["ok"]["done"].clone();
    let with = |k: &str, v: Value| {
        let mut r = reset.clone();
        r[k] = v;
        r
    };
    assert!(why("server.danger_act", with("name", json!(""))).contains("aynı değil"));
    assert!(why("server.danger_act", with("dims", json!([]))).contains("boyut"));
    assert!(why("server.danger_act", with("dims", json!(["../.."]))).contains("Geçersiz"));
    e.ok("server.safe_mode", p(json!({"level": 3})));
    assert!(why("server.danger_act", reset.clone()).contains("Güvenli mod"));
    e.ok("server.safe_mode", p(json!({"level": 0})));
    assert!(sp.join("world_nether").exists());

    let r = act(reset);
    assert_eq!(r["n"], 1);
    assert!(!sp.join("world_nether").exists() && sp.join("world/level.dat").exists());
    assert!(fs::read_to_string(sp.join("server.properties")).unwrap().contains("level-seed=\n"));
    let back = json!({"op": "restore", "mode": "parts", "file": r["backup"], "dims": ["nether"], "name": "Ana Sunucu"});
    assert_eq!(act(back), json!({"n": 1, "backup": null}));
    assert!(sp.join("world_nether/DIM-1/region/r.0.0.mca").exists());
    assert_eq!(act(json!({"op": "players", "name": "Ana Sunucu"})), json!({"n": 1}));
    assert!(!sp.join("world/playerdata").exists());

    e.ok("server.danger_lock", p(json!({})));
    assert!(why("server.danger_act", json!({"op": "delete", "name": "Ana Sunucu"})).contains("kilitli"));
    // PIN varsa ad yetmez; panel açılışında girilmiş PIN de bu kilidi açmaz
    e.ok("server.edit", p(json!({"path": path, "pin_on": true, "pin": "1234"})));
    assert!(why("server.danger_unlock", json!({"answer": "Ana Sunucu"})).contains("PIN"));
    e.ok("server.danger_unlock", p(json!({"answer": "1234"})));
    #[cfg(not(windows))] // Windows'ta Geri Dönüşüm Kutusu'na gider; testte çöp bırakmasın
    {
        assert_eq!(act(json!({"op": "delete", "name": "Ana Sunucu"})), json!({"recycled": false}));
        assert!(!sp.exists() && e.dir.path().join("config.json").exists());
        assert_eq!(e.ok("servers", json!({})), json!([]));
    }
}

#[test]
fn backups_plans_and_tasks_are_checked() {
    let e = env();
    let path = e.folder("a");
    fs::create_dir_all(Path::new(&path).join("world")).unwrap();
    fs::write(Path::new(&path).join("world/level.dat"), "x").unwrap();
    let id = e.ok("add", json!({"path": path, "name": "A"}))["id"].clone();
    let p = |mut v: Value| {
        v["server"] = id.clone();
        v
    };
    let why = |m: &str, v: Value| e.call(m, p(v))["err"].as_str().unwrap_or("").to_owned();
    let r = finish(&e, &e.ok("server.backup", p(json!({}))));
    let d = e.ok("server.upkeep", p(json!({})));
    assert_eq!((&d["backups"][0]["name"], &r["ok"]["done"]["skipped"]), (&r["ok"]["done"]["file"], &json!(0)));

    let plan = json!({"enabled": true, "days": [], "time": "04:30", "duration": 1, "backup": false});
    assert!(why("server.maintenance_plan", json!({"plan": plan})).contains("gün"));
    let plan = json!({"enabled": true, "days": [0, 1, 2, 3, 4, 5, 6], "time": "04:30", "duration": 1, "backup": false});
    let d = e.ok("server.maintenance_plan", p(json!({"plan": plan})));
    assert!(d["plan"]["duration"] == 5 && d["next"].as_str().unwrap().ends_with("04:30"));
    assert!(!e.ok("server.maintenance", p(json!({"on": true})))["active"].is_null());
    assert_eq!(e.ok("server.upkeep", p(json!({})))["active"], true);
    assert_eq!(e.ok("server.maintenance", p(json!({"on": false})))["active"], false);

    let d = e.ok("server.tasks", p(json!({})));
    let task = |more: Value| {
        let mut t = d["blank"].clone();
        more.as_object().unwrap().iter().for_each(|(k, v)| t[k] = v.clone());
        json!({"task": t})
    };
    for (t, text) in [
        (json!({"days": []}), "gün"),
        (json!({"mode": "interval", "every": 4}), "en az 5"),
        (json!({"mode": "interval", "every": 1441}), "en fazla 24"),
        (json!({"action": "announce", "message": " "}), "mesaj"),
        (json!({"action": "command", "command": ""}), "komut"),
    ] {
        assert!(why("server.task_save", task(t.clone())).contains(text), "{t}");
    }
    let mut risky = task(json!({"action": "command", "command": "say a\nstop\nop Ali", "name": "Gece"}));
    assert!(!e.ok("server.task_save", p(risky.clone()))["risky"].as_array().unwrap().is_empty());
    assert_eq!(e.ok("server.tasks", p(json!({})))["tasks"], json!([]));
    risky["confirmed"] = json!(true);
    let d = e.ok("server.task_save", p(risky));
    let t = json!({"id": d["tasks"][0]["task"]["id"]});
    assert_eq!(d["tasks"][0]["title"], "Gece");
    let r = e.ok("server.task_run", p(t.clone()));
    assert!(r["status"].as_str().unwrap().contains("kapalı") && r["list"]["tasks"][0]["last"] != d["tasks"][0]["last"]);
    let mut off = t.clone();
    off["on"] = json!(false);
    assert_eq!(e.ok("server.task_toggle", p(off))["tasks"][0]["next"], Value::Null);
    assert_eq!(e.ok("server.task_remove", p(t.clone()))["tasks"], json!([]));
    assert!(why("server.task_run", t).contains("bulunamadı"));
}

#[test]
fn files_teams_and_discord_are_guarded() {
    let e = env();
    let path = e.folder("a");
    let sp = Path::new(&path);
    fs::write(sp.join("a.yml"), "a: 1\n").unwrap();
    fs::write(e.dir.path().join("gizli.yml"), "x: 1\n").unwrap();
    let id = e.ok("add", json!({"path": path, "name": "A"}))["id"].clone();
    let p = |mut v: Value| {
        v["server"] = id.clone();
        v
    };
    assert_eq!(e.ok("server.configs", p(json!({}))), json!(["a.yml"]));
    let f = e.ok("server.config", p(json!({"file": "a.yml"})));
    assert_eq!((&f["kind"], &f["problem"]), (&json!("yaml"), &Value::Null));
    let bad = e.ok("server.config_check", p(json!({"file": "a.yml", "text": "a: 1\na: 2\n"})));
    assert!(bad[0] == 2 && bad[2].as_str().unwrap().contains("iki kez"));
    let save = |file: &str| json!({"file": file, "text": " a: 2\n", "stamp": f["stamp"]});
    e.ok("server.safe_mode", p(json!({"level": 3})));
    for (m, v) in [
        ("config_save", save("a.yml")),
        ("file_delete", json!({"file": "a.yml"})),
        ("team_act", json!({"do": "add", "team": "x"})),
        ("discord_save", json!({"enabled": false, "events": {}})),
    ] {
        assert_eq!(e.code(&format!("server.{m}"), p(v)), "error", "{m}");
    }
    e.ok("server.safe_mode", p(json!({"level": 0})));
    for out in ["../gizli.yml", "..", e.dir.path().join("gizli.yml").to_str().unwrap()] {
        assert_eq!(e.code("server.config", p(json!({"file": out}))), "error");
        assert_eq!(e.code("server.config_save", p(save(out))), "error");
        assert_eq!(e.code("server.file_delete", p(json!({"file": out}))), "error");
        assert_eq!(e.code("server.files", p(json!({"dir": out}))), "error");
    }
    assert!(e.ok("server.config_save", p(save("a.yml"))).is_string());
    assert_eq!(fs::read_to_string(sp.join("a.yml")).unwrap(), " a: 2\n");
    assert_eq!(e.ok("server.config_backups", p(json!({"file": "a.yml"}))).as_array().unwrap().len(), 1);
    #[cfg(not(windows))] // Windows'ta Geri Dönüşüm Kutusu'na gider
    {
        e.ok("server.file_delete", p(json!({"file": "a.yml"})));
        assert!(!sp.join("a.yml").exists() && sp.join("spypaper_deleted_files").is_dir());
    }

    let url = format!("https://discord.com/api/webhooks/12345/{}", "a".repeat(30));
    assert_eq!(e.code("server.discord_save", p(json!({"enabled": true, "events": {}}))), "error");
    let d = e.ok("server.discord_save", p(json!({"enabled": true, "events": {"chat": true}, "url": url})));
    assert!(d["has_url"] == true && !d.to_string().contains("webhooks"));
    assert!(!fs::read_to_string(e.dir.path().join("config.json")).unwrap().contains("webhooks"));
}

/// Arayüzdeki her metnin çevirisi olmalı (yeniler: src/tools/translations/99_ui.tsv).
#[test]
fn every_ui_text_is_translated() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let en: Value = serde_json::from_str(spypaper_panel::assets::locale("en").unwrap()).unwrap();
    let s = r#"(?:'((?:[^'\\]|\\.)*)'|"((?:[^"\\]|\\.)*)")"#;
    let calls = Regex::new(&format!(r"\bt\({s}|\btoggle\('\w+', {s}, {s}")).unwrap();
    let rust = Regex::new(r#"(?:Error::new|Text::new|fail|\.t)\(\s*"((?:[^"\\]|\\.)*)""#).unwrap();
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
    for f in [
        "nav.js",
        "theme.js",
        "serverform.js",
        "pages/dashboard.js",
        "pages/logs.js",
        "pages/players.js",
        "pages/admin.js",
    ] {
        take(&data, &fs::read_to_string(root.join("../../ui").join(f)).unwrap(), &sentence);
    }
    for f in fs::read_dir(root.join("src")).unwrap().flatten() {
        take(&rust, &fs::read_to_string(f.path()).unwrap(), &|_| true);
    }
    // özel adlar, kısaltmalar ve MODDED listesi çevrilmez
    let fixed = [
        "Java",
        "TPS",
        "MSPT",
        "RAM",
        "CPU",
        "Discord",
        "Esplora",
        "Fabric",
        "Quilt",
        "Forge",
        "NeoForge",
        "Vanilla",
        "Enter",
        "Escape",
        "Whitelist",
    ];
    let missing: Vec<_> = all.iter().filter(|t| en.get(t).is_none() && !fixed.contains(&t.as_str())).collect();
    assert!(all.len() > 200, "{}", all.len());
    assert!(missing.is_empty(), "çevirisi yok: {missing:#?}");
}

#[test]
fn contents_are_checked_saved_and_packed() {
    let e = env();
    let path = e.folder("a");
    let dir = Path::new(&path);
    fs::write(dir.join("paper-1.21.8-1.jar"), "").unwrap();
    fs::write(dir.join("server.properties"), "level-name=world\nresource-pack=\n").unwrap();
    let id = e.ok("add", json!({"path": path, "name": "A", "jar_name": "paper-1.21.8-1.jar"}))["id"].clone();
    // 1×1 kırmızı PNG
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg==";
    let item = json!({"type": "tool", "id": "kilic", "name": "Kılıç", "base": "diamond_sword", "damage": 7, "speed": 1.6,
        "recipe": {"enabled": false, "count": 1, "grid": ["", "", "", "", "", "", "", "", ""]}});
    let save = |item: &Value, old: &str, files: Value| {
        e.call("server.content_save", json!({"server": id, "item": item, "old": old, "files": files}))
    };
    assert!(save(&item, "", json!({"texture": "bozuk"}))["err"].is_string());
    let bad = json!({"type": "tool", "id": "../x", "name": "x", "base": "stick"});
    assert!(save(&bad, "", json!({"texture": png}))["err"].is_string());
    assert!(!dir.join("spypaper_content").exists() && !dir.join("x_item.png").exists());

    let r = save(&item, "", json!({"texture": png}));
    assert_eq!(r["ok"]["items"][0]["texture"], "kilic_item.png", "{r}");
    assert!(save(&item, "", json!({}))["err"].is_string(), "aynı kimlik");
    let seen = e.ok("server.content_files", json!({"server": id, "id": "kilic"}));
    assert!(seen["texture"].as_str().unwrap().starts_with("data:image/png;base64,"));
    let share = json!({"server": id, "enabled": true, "address": "127.0.0.1", "port": 1, "required": false});
    assert!(e.call("server.content_share", share.clone())["err"].is_string(), "paket yokken paylaşılamaz");

    let b = e.ok("server.content_build", json!({"server": id}));
    assert_eq!((&b["pack"], &b["shared"], &b["live"]), (&json!(true), &json!(false), &json!(false)), "{b}");
    assert!(dir.join("world/datapacks/spypaper_content/pack.mcmeta").is_file());
    let mut odd = share;
    odd["address"] = json!("a b/c");
    assert!(e.call("server.content_share", odd)["err"].is_string());
    assert_eq!(e.ok("server.content_delete", json!({"server": id, "id": "kilic"}))["items"], json!([]));

    let on = e.ok("server.spymod_toggle", json!({"server": id, "id": "death_coords"}));
    assert_eq!(on["on"], true);
    assert_eq!(e.ok("server.spymod_toggle", json!({"server": id, "id": "death_coords"}))["on"], false);
    assert!(e.call("server.spymod_toggle", json!({"server": id, "id": "yok"}))["err"].is_string());
}

#[test]
fn language_pages_only_touch_their_own_jars() {
    let e = env();
    let path = e.folder("a");
    let id = e.ok("add", json!({"path": path, "name": "A"}))["id"].clone();
    let jar = |p: &Path| {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        let mut z = zip::ZipWriter::new(fs::File::create(p).unwrap());
        z.start_file("assets/x/lang/en_us.json", zip::write::SimpleFileOptions::default()).unwrap();
        std::io::Write::write_all(&mut z, br#"{"a": "A", "b": "B"}"#).unwrap();
        z.finish().unwrap();
    };
    let (own, other) = (Path::new(&path).join("mods/x.jar"), e.dir.path().join("baska/y.jar"));
    jar(&own);
    jar(&other);
    let q = |p: &Path, lang: &str| json!({"server": id, "lang": lang, "path": p, "file": "x", "texts": {"a": "Ç"}});
    let list = e.ok("server.modlang", json!({"server": id, "lang": "tr_tr"}))["list"].clone();
    assert_eq!((list.as_array().unwrap().len(), &list[0]["missing"]), (1, &json!(2)));
    assert_eq!(e.ok("server.modlang_save", q(&own, "tr_tr"))["n"], 1);
    assert_eq!(e.ok("server.modlang_open", q(&own, "tr_tr"))["text"], json!({"a": "Ç"}));
    for (m, p) in [
        ("modlang_open", q(&other, "tr_tr")),
        ("modlang_save", q(&other, "tr_tr")),
        ("modlang_open", q(&own, "../x")),
        ("modlang_restore", q(&other, "tr_tr")),
    ] {
        assert_eq!(e.code(&format!("server.{m}"), p), "error", "{m}");
    }
    let bad = json!({"server": id, "lang": "tr_tr", "folder": e.dir.path().join("yok")});
    assert_eq!(e.code("server.modlang", bad), "error");
    assert_eq!(e.code("gamefiles_make", json!({"langs": "../x", "remote": false})), "error");
}

#[test]
fn finished_backups_go_to_the_cloud() {
    let e = env();
    e.panel.use_mirror("http://127.0.0.1:9"); // ulaşılamayan adres: yüklemenin denendiği hatadan anlaşılır
    let path = e.folder("a");
    fs::create_dir_all(Path::new(&path).join("world")).unwrap();
    fs::write(Path::new(&path).join("world/level.dat"), "x").unwrap();
    let id = e.ok("add", json!({"path": path, "name": "A"}))["id"].clone();
    let q = |x: Value| {
        let mut q = json!({"server": id});
        q.as_object_mut().unwrap().extend(x.as_object().unwrap().clone());
        q
    };
    assert_eq!(e.code("server.cloud_set", q(json!({"do": "on", "on": true}))), "error", "bağlı değil");
    fs::write(e.dir.path().join("gdrive_token.json"), r#"{"refresh_token": "R", "email": "a@b.c"}"#).unwrap();
    assert_eq!(e.ok("server.cloud_set", q(json!({"do": "on", "on": true})))["on"], true);
    e.ok("server.backup", q(json!({})));
    let end = std::time::Instant::now() + Duration::from_secs(20);
    loop {
        let c = e.ok("server.cloud", q(json!({})));
        assert!(!c.to_string().contains("\"R\""));
        if c["last"]["state"] == "error" {
            break;
        }
        assert!(std::time::Instant::now() < end, "{c}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn own_maps_can_be_sent_and_shared() {
    let e = env();
    let path = e.folder("a");
    let dir = Path::new(&path);
    fs::create_dir_all(dir.join("world/region")).unwrap();
    fs::write(dir.join("world/level.dat"), "x").unwrap();
    fs::write(dir.join("server.properties"), "level-name=world\n").unwrap();
    let id = e.ok("add", json!({"path": path, "name": "Ana: Sunucu"}))["id"].clone();
    let out = e.folder("cikti");
    let job = e.ok("server.map_export", json!({"server": id, "folder": out}));
    let r = finish(&e, &job)["ok"]["done"].clone();
    let zip = fs::read(r["file"].as_str().unwrap()).unwrap();
    assert!(r["file"].as_str().unwrap().ends_with("Ana Sunucu-harita.zip"));
    assert_eq!((&r["entry"]["id"], &r["entry"]["mc"]), (&json!("world"), &json!("")));

    let got = e.panel.upload(&e.me, "-", "Haritam.spymap", &mut zip.as_slice());
    assert_eq!(got["ok"]["name"], "Haritam", "{got}");
    assert!(e.panel.upload(&e.me, "-", "x.spymap", &mut &b"PKbozuk"[..])["err"].is_string());
    assert_eq!(e.code("map_own", json!({"path": dir.join("yok")})), "error");
    assert_eq!(e.code("map_own", json!({"path": path})), "ok");

    // Tehlikeli Bölge: kilit ve ad onayı harita için de gerekir
    let act = |m: Value, name: &str| json!({"server": id, "op": "map", "map": m, "name": name});
    assert_eq!(e.code("server.danger_act", act(json!({"path": path}), "Ana: Sunucu")), "error");
    e.ok("server.danger_unlock", json!({"server": id, "answer": "Ana: Sunucu"}));
    assert_eq!(e.code("server.danger_act", act(json!({"path": path}), "x")), "error");
    assert_eq!(e.code("server.danger_act", act(json!({"upload": "../../x"}), "Ana: Sunucu")), "error");
    let r = finish(&e, &e.ok("server.danger_act", act(json!({"path": path}), "Ana: Sunucu")))["ok"]["done"].clone();
    assert!(r["moved"][0].as_str().unwrap().starts_with("world-yedek-"), "{r}");
    assert!(dir.join("world/level.dat").is_file());
}

/// Öldürülen sunucu log'a kapanış yazmaz: süre, çevrimiçi sayısı ve oynama süresi yine de durmalı.
#[test]
fn a_killed_server_is_not_shown_as_running() {
    let e = env();
    let dir = e.folder("a");
    fs::create_dir_all(Path::new(&dir).join("logs")).unwrap();
    let start = (chrono::Local::now() - chrono::TimeDelta::seconds(5)).format("%H:%M:%S");
    let log = ["Starting minecraft server version 26.3", "Done (1.0s)! For help, type \"help\"", "Ali joined the game"]
        .map(|m| format!("[{start}] [Server thread/INFO]: {m}\n"));
    fs::write(Path::new(&dir).join("logs/latest.log"), log.concat()).unwrap();
    let id = e.ok("add", json!({"path": dir, "name": "a"}))["id"].clone();
    let d = e.ok("server.dashboard", json!({"server": id}));
    assert_eq!((&d["up_since"], &d["up_seconds"], &d["online"]), (&Value::Null, &Value::Null, &json!(0)));
    assert_eq!((&d["joins"], &d["peak"]), (&json!(1), &json!(1)));
    assert!(d["top"].as_array().unwrap().iter().all(|t| t[1].as_f64().unwrap() < 1.0), "{}", d["top"]);
}
