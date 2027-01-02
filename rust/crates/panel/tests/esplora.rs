//! Esplora: soru, veri isteği, onay, ayar önerisi, geçmiş. Yapay zeka servisinin yerini küçük bir sunucu tutar.
use serde_json::{json, Value};
use spypaper_core::Settings;
use spypaper_panel::{Panel, Session};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[path = "../../core/tests/common/mod.rs"]
mod common;

const CLAUDE: &str = "https://api.anthropic.com/v1/messages";
const LOCAL: &str = "https://yerel.test/v1/chat/completions";

struct Env {
    _dir: tempfile::TempDir,
    panel: Panel,
    me: Mutex<Session>,
    web: common::Web,
    id: Value,
    path: String,
}

fn env() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let panel = Panel::new(Settings::open(dir.path().join("config.json")).unwrap());
    let path = dir.path().join("s");
    fs::create_dir_all(&path).unwrap();
    fs::write(path.join("server.jar"), "").unwrap();
    fs::write(path.join("server.properties"), "max-players=20\nrcon.password=cokgizli\n").unwrap();
    fs::write(path.join("whitelist.json"), r#"[{"uuid": "x", "name": "Ali"}]"#).unwrap();
    let wants = "Bakayım.\n```esplora-get\nlists.read\n```";
    let offers = "Şöyle:\n```mc\n/say selam\n```\n```esplora-set\nmax-players=30\n```";
    let pages = HashMap::from([
        (CLAUDE.to_owned(), json!({"content": [{"type": "thinking"}, {"type": "text", "text": wants}]})),
        (LOCAL.to_owned(), json!({"choices": [{"message": {"content": offers}}]})),
    ]);
    let web = common::serve(pages.into_iter().map(|(k, v)| (k, v.to_string().into_bytes().into())).collect());
    panel.use_mirror(&web.base);
    let mut e =
        Env { _dir: dir, panel, me: Mutex::default(), web, id: Value::Null, path: path.to_str().unwrap().into() };
    e.id = e.ok("add", json!({"path": e.path, "name": "A"}))["id"].clone();
    e
}

impl Env {
    fn call(&self, method: &str, mut params: Value) -> Value {
        if method.starts_with("server.") {
            params["server"] = self.id.clone();
        }
        self.panel.call(&self.me, method, &params)
    }

    fn ok(&self, method: &str, params: Value) -> Value {
        let r = self.call(method, params);
        assert!(r.get("ok").is_some(), "{method}: {r}");
        r["ok"].clone()
    }

    fn fails(&self, method: &str, params: Value) -> String {
        let r = self.call(method, params);
        r["err"].as_str().unwrap_or_else(|| panic!("{method}: {r}")).to_owned()
    }

    /// Yanıt bitene kadar bekler.
    fn wait(&self) -> Value {
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            let v = self.ok("server.esplora", json!({}));
            if v["busy"] == false {
                return v;
            }
            assert!(Instant::now() < end, "{v}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn sent(&self) -> Vec<Value> {
        let all = self.web.seen.lock().unwrap();
        all.iter().filter_map(|r| serde_json::from_str(r.split_once("\r\n\r\n")?.1).ok()).collect()
    }
}

fn roles(v: &Value) -> Vec<&str> {
    v["messages"].as_array().unwrap().iter().map(|m| m["role"].as_str().unwrap()).collect()
}

#[test]
fn data_is_only_given_after_approval() {
    let e = env();
    e.ok("server.esplora_ask", json!({"text": "merhaba"}));
    let v = e.wait();
    assert_eq!(roles(&v), ["user", "error"], "anahtar yokken: {v}");
    let s = e.ok("ai_save", json!({"provider": "anthropic", "model": "claude-x", "key": "sk-ant-1234567890abcdef"}));
    assert_eq!((&s["key"], &s["ready"]), (&json!("sk-ant-…cdef"), &json!(true)));

    e.ok("server.esplora_retry", json!({"pages": {"DashboardPage": "Özel Ad"}}));
    let v = e.wait();
    assert_eq!(roles(&v), ["user", "assistant"]);
    assert_eq!(v["messages"][1]["parts"][0], json!(["text", "Bakayım."]));
    assert_eq!(v["pending"].as_array().unwrap().len(), 1, "{v}");
    let first = &e.sent()[0];
    let system = first["system"].as_str().unwrap();
    assert!(system.contains("max-players=20") && system.contains("\"Özel Ad\""));
    assert!(!system.contains("cokgizli") && first.get("temperature").is_none());

    e.ok("server.esplora_decide", json!({"choice": "deny"}));
    let v = e.wait();
    assert_eq!(roles(&v), ["user", "assistant", "note", "assistant"]);
    let last = e.sent().pop().unwrap()["messages"].to_string();
    assert!(last.contains("DENIED") && !last.contains("Ali"));

    // "hep izin ver": bir daha sorulmaz; model istemeyi sürdürse de tur sınırında durur
    e.ok("server.esplora_decide", json!({"choice": "always"}));
    let v = e.wait();
    assert!(v["pending"].is_null(), "{v}");
    assert!(e.sent().pop().unwrap()["messages"].to_string().contains("Whitelist (1): Ali"));
    assert_eq!(e.sent().len(), 4);
}

#[test]
fn only_offered_settings_can_be_applied() {
    let e = env();
    e.ok("ai_save", json!({"provider": "openai", "model": "m", "base_url": "https://yerel.test/v1"}));
    assert!(!e.fails("ai_save", json!({"provider": "openai", "base_url": "file:///x"})).is_empty());
    let img = "data:image/png;base64,iVBORw0KGgo=";
    e.ok("server.esplora_ask", json!({"text": "/lag", "images": [img], "files": [{"name": "a.yml", "text": "x: 1"}]}));
    let v = e.wait();
    assert_eq!(roles(&v), ["user", "assistant"], "{v}");
    assert_eq!(v["messages"][1]["parts"][1], json!(["cmds", ["say selam"]]));
    assert_eq!(v["messages"][1]["parts"][2], json!(["set", [["max-players", "20", "30"]]]));
    assert_eq!(v["messages"][0]["text"], "/lag\n📎 a.yml");
    assert_eq!(e.ok("server.esplora_image", json!({"i": 0, "n": 0})), img);
    let sent = e.sent().pop().unwrap();
    assert!(sent["messages"][0]["content"].as_str().unwrap().contains("ACTIVE SKILL: /lag"));
    assert_eq!(sent["messages"][1]["content"][0]["image_url"]["url"], img);

    for (k, v) in [("max-players", "31"), ("rcon.password", "x")] {
        e.fails("server.esplora_apply", json!({"key": k, "value": v}));
    }
    e.ok("server.esplora_apply", json!({"key": "max-players", "value": "30"}));
    let text = fs::read_to_string(Path::new(&e.path).join("server.properties")).unwrap();
    assert!(text.contains("max-players=30") && text.contains("rcon.password=cokgizli"));
    assert_eq!(roles(&e.wait()), ["user", "assistant", "note"]);
    e.ok("server.esplora_access", json!({"levels": {"settings.write": "off"}}));
    e.fails("server.esplora_apply", json!({"key": "max-players", "value": "30"}));

    // geçmiş: görsel diske yazılmaz, sohbet geri açılır
    let h = e.ok("server.esplora_chats", json!({}));
    assert_eq!((&h["list"][0]["id"], h["list"][0]["title"].as_str()), (&h["current"], Some("/lag")));
    e.ok("server.esplora_reset", json!({}));
    assert!(roles(&e.wait()).is_empty());
    e.ok("server.esplora_open", json!({"id": h["current"]}));
    assert_eq!(roles(&e.wait()).len(), 3);
    assert!(e.ok("server.esplora_image", json!({"i": 0, "n": 0})).is_null());
    e.fails("server.esplora_open", json!({"id": "../../config"}));
    e.ok("server.esplora_delete", json!({}));
    assert_eq!(e.ok("server.esplora_chats", json!({}))["list"], json!([]));
    assert!(!e.fails("server.esplora_ask", json!({"text": "/yokboyle"})).is_empty());
}

#[test]
fn skills_files_and_reports_work() {
    let e = env();
    let md = "---\nname: denk\ndescription: Dene\n---\nYap\n";
    let all = e.ok("skill_save", json!({"md": md}));
    assert!(all.as_array().unwrap().iter().any(|s| s["name"] == "denk" && s["builtin"] == false));
    e.fails("skill_save", json!({"md": "x"}));
    let all = e.ok("skill_delete", json!({"name": "denk"}));
    assert!(!all.to_string().contains("denk"));
    let b64 = |t: &[u8]| {
        use base64::{engine::general_purpose::STANDARD, Engine};
        STANDARD.encode(t)
    };
    let got = e.ok("server.esplora_attach", json!({"name": "a.yml", "data": b64(b"password: gizli\nx: 1")}));
    assert_eq!(got, "password: ***\nx: 1");
    e.fails("server.esplora_attach", json!({"name": "a.exe", "data": b64(b"x")}));
    e.fails("server.esplora_attach", json!({"name": "a.txt", "data": b64(&[0, 1, 2])}));
    let r = e.ok("server.esplora_report", json!({}));
    assert!(r["lines"][0].as_str().unwrap().starts_with("[[trending-up]] "), "{r}");
    assert!(!r["text"].as_str().unwrap().contains("[["));
    // zamanlanmış rapor dosyaya da yazılır
    let preset = json!({"action": "report", "mode": "weekly", "time": "09:00", "days": [0, 1, 2, 3, 4, 5, 6]});
    let t = e.ok("server.task_save", json!({"task": preset}));
    let run = e.ok("server.task_run", json!({"id": t["tasks"][0]["task"]["id"]}));
    assert_eq!(run["status"], "Rapor hazırlandı (24 saat).");
    assert_eq!(fs::read_dir(Path::new(&e.path).join(".spypaper/reports")).unwrap().count(), 2);
    let o = e.ok("server.ingame_save", json!({"enabled": true, "trigger": " !AI soru ", "daily": "x", "cooldown": 5}));
    assert_eq!((&o["trigger"], &o["daily"], &o["cooldown"]), (&json!("!ai"), &json!(30), &json!(5)));
}
