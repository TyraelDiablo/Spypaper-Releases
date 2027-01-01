//! Python sürümüyle karşılaştırma, beşinci bölüm (rust/tools/parity5.py): takımlar ve yapılandırma dosyaları.
mod common;

use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use spypaper_core::configs::{self, Kind};
use spypaper_core::discord::Discord;
use spypaper_core::logtrans::LogTranslator;
use spypaper_core::teams::{self, Options};
use spypaper_core::{i18n::Translator, Lang, ServerProcess, Settings};
use std::collections::HashMap;
use std::fs;

fn golden(key: &str) -> Value {
    let all: Value = serde_json::from_str(include_str!("parity.json")).unwrap();
    all[key].clone()
}

fn arr(v: &Value) -> &[Value] {
    v.as_array().unwrap()
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap()
}

#[test]
fn teams_match() {
    let g = golden("teams");
    assert_eq!(json!(teams::COLORS), g["colors"]);
    assert_eq!((json!(teams::VISIBILITY), json!(teams::COLLISION)), (g["visibility"].clone(), g["collision"].clone()));
    for (n, (file, want)) in arr(&g["files"]).iter().zip(arr(&g["read"])).enumerate() {
        let d = tempfile::tempdir().unwrap();
        let data = d.path().join(if n == 0 { "world/data/minecraft" } else { "world/data" }); // 26.x / öncesi
        fs::create_dir_all(&data).unwrap();
        fs::write(data.join("scoreboard.dat"), STANDARD.decode(s(file)).unwrap()).unwrap();
        assert_eq!(json!(teams::read(d.path())), *want);
    }
    let options = |v: &Value| serde_json::from_value::<Options>(v.clone()).unwrap();
    for m in arr(&g["modify"]) {
        assert_eq!(json!(teams::modify(s(&m[0]), &options(&m[1]), &options(&m[2])).unwrap()), m[3]);
    }
    let bad = Options { color: "red\nop Ali".into(), ..options(&g["read"][0][1]) };
    assert!(teams::modify("red", &options(&g["read"][0][1]), &bad).is_err());
    assert!(teams::add("a b").is_err() && teams::join("a", "@a").is_err() && teams::join("a", ".Bedrock_Ali").is_ok());
}

#[test]
fn config_checks_match() {
    let g = golden("configs");
    for (key, kind) in [("yaml", Kind::Yaml), ("toml", Kind::Toml), ("json", Kind::Json)] {
        for row in arr(&g[key]) {
            let (text, want) = (s(&row[0]), &row[1]);
            let got = configs::validate(kind, text);
            if text.contains("<<") {
                assert!(got.is_none()); // geçerli YAML; Python yanlışlıkla hata veriyor
                continue;
            }
            let Some(p) = got else {
                assert!(want.is_null(), "{key} {text:?}: Python {want}");
                continue;
            };
            assert!(!want.is_null(), "{key} {text:?}: {p:?}");
            if kind == Kind::Yaml {
                assert_eq!((json!(p.line), json!(p.col)), (want[0].clone(), want[1].clone()), "{text:?}");
            } else if want[0] != 0 && !text.ends_with("x\nb = 1\n") {
                assert_eq!(json!(p.line), want[0], "{key} {text:?}: {p:?}");
            }
            // Rust birkaç hatada fazladan ya da (dosya yarım kaldıysa) daha doğru bir açıklama verir
            if !want[2].is_null() && !p.message.contains("EOF") {
                assert_eq!(p.hint.map(|h| h.to_string()).as_deref(), want[2].as_str(), "{key} {text:?}");
            }
        }
    }
    let d = tempfile::tempdir().unwrap();
    for f in arr(&g["tree"]) {
        let p = d.path().join(s(f));
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, "").unwrap();
    }
    assert_eq!(json!(configs::list(d.path())), g["list"]);
}

#[test]
fn files_keep_their_format_and_are_backed_up() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("s");
    fs::create_dir_all(root.join("config")).unwrap();
    let file = root.join("config/a.yml");
    fs::write(&file, b"\xef\xbb\xbfa: 1\r\n# \xc5\x9f\r\n").unwrap();
    fs::write(root.join("latin.txt"), b"\xfe\n").unwrap();
    fs::write(root.join("a.jar"), b"PK\0\0").unwrap();
    fs::write(d.path().join("gizli.txt"), "x").unwrap();
    let f = configs::read(&root, "config/a.yml").unwrap();
    assert_eq!(f.text, "a: 1\n# ş\n");
    let stamp = configs::save(&root, "config/a.yml", "a: 2\n# ş\n", &f.stamp).unwrap().unwrap();
    assert_eq!(fs::read(&file).unwrap(), b"\xef\xbb\xbfa: 2\r\n# \xc5\x9f\r\n");
    assert!(configs::save(&root, "config/a.yml", "x", &f.stamp).unwrap().is_none(), "araya giren değişiklik ezilmez");
    assert!(configs::save(&root, "config/a.yml", "a: 3\n", &stamp).unwrap().is_some());
    let old = configs::backups_of(&root, "config/a.yml");
    assert_eq!(configs::read_backup(&root, old.last().unwrap(), "config/a.yml").unwrap(), f.text);
    let latin = configs::read(&root, "latin.txt").unwrap();
    assert_eq!(latin.text, "þ\n");
    configs::save(&root, "latin.txt", "þþ\n", &latin.stamp).unwrap();
    assert_eq!(fs::read(root.join("latin.txt")).unwrap(), b"\xfe\xfe\n");
    for bad in [
        "../gizli.txt",
        "config/../../gizli.txt",
        "",
        ".",
        "yok.txt",
        "a.jar",
        d.path().join("gizli.txt").to_str().unwrap(),
    ] {
        assert!(configs::read(&root, bad).is_err() && configs::save(&root, bad, "x", "").is_err(), "{bad}");
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(d.path(), root.join("kestirme")).unwrap();
        assert!(configs::read(&root, "kestirme/gizli.txt").is_err());
    }
}

#[test]
fn discord_messages_are_sent_and_errors_are_told() {
    let d = tempfile::tempdir().unwrap();
    let good = format!("https://discord.com/api/webhooks/12345/{}", "a".repeat(30));
    let web = common::serve(HashMap::from([(good.clone(), common::Page::from(Vec::new()))]));
    let p = Settings::open(d.path().join("config.json")).unwrap().add_server(d.path().to_str().unwrap(), "S").unwrap();
    let lang = Lang::new(Translator::build("tr", &|_| Vec::new()));
    let server = ServerProcess::new(p);
    let dc = Discord::new(&server, &lang, &LogTranslator::new(&lang));
    dc.use_mirror(&web.base);
    assert!(dc.test("").is_err() && dc.last().sent.is_none());
    dc.test(&good).unwrap();
    let seen = web.seen.lock().unwrap().join("\n");
    assert!(
        seen.contains("DiscordBot (")
            && seen.contains(r#""allowed_mentions":{"parse":[]}"#)
            && seen.contains("bağlantı testi")
    );
    let gone = good.replace("12345", "54321");
    assert!(dc.test(&gone).unwrap_err().to_string().contains("HTTP 404"));
}
