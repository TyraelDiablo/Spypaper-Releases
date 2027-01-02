//! Python sürümüyle karşılaştırma. Beklenen sonuçları rust/tools/parity.py üretir.
use serde_json::{json, Value};
use spypaper_core::{detect, i18n, i18n::Translator, javaargs, logline, settings, Settings};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

fn golden(key: &str) -> Value {
    let all: Value = serde_json::from_str(include_str!("parity.json")).unwrap();
    all[key].clone()
}

fn rows(key: &str) -> Vec<Vec<Value>> {
    golden(key).as_array().unwrap().iter().map(|r| r.as_array().unwrap().clone()).collect()
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap()
}

#[test]
fn defaults_match() {
    let d = golden("defaults");
    // anahtar sırası da aynı olmalı: config.json aynı düzende yazılır
    assert_eq!(serde_json::to_string(settings::app_defaults()).unwrap(), d["app"].to_string());
    assert_eq!(serde_json::to_string(settings::server_defaults()).unwrap(), d["server"].to_string());
}

#[test]
fn java_args_match() {
    for r in rows("java") {
        let got = match javaargs::parse(s(&r[0])) {
            Ok(v) => json!({ "ok": v }),
            Err(e) => json!({ "err": e.to_string() }),
        };
        assert_eq!(got, r[1], "girdi: {}", r[0]);
    }
}

#[test]
fn log_lines_match() {
    for r in rows("lines") {
        let line = s(&r[0]);
        assert_eq!(logline::classify(line).as_str(), s(&r[1]), "tür: {line}");
        let phase = logline::phase(line).map(|p| match p {
            logline::Phase::Ready => "running",
            logline::Phase::Stopping => "stopping",
        });
        assert_eq!(json!(phase), r[2], "durum: {line}");
        assert_eq!(json!(logline::normalize(line)), r[3], "normalize: {line}");
    }
}

#[test]
fn secrets_match() {
    let g = golden("secrets");
    assert_eq!(settings::strip_secrets(&g[0]), g[1]);
}

/// Rastgele üretilen kimlik ve oluşturma zamanını sabitler.
fn blank_ids(text: &str) -> String {
    let mut v: Value = serde_json::from_str(text).unwrap();
    for srv in v["servers"].as_array_mut().unwrap() {
        if s(&srv["id"]).len() == 10 {
            srv["id"] = json!("ID");
            srv["created"] = json!("ZAMAN");
        }
    }
    if s(&v["last_server"]).len() == 10 {
        v["last_server"] = json!("ID");
    }
    serde_json::to_string_pretty(&v).unwrap()
}

#[test]
fn settings_match() {
    for r in rows("settings") {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("config.json");
        fs::write(&p, s(&r[0])).unwrap();
        Settings::open(&p).unwrap();
        let got = fs::read_to_string(&p).unwrap();
        assert_eq!(blank_ids(&got), blank_ids(s(&r[1])), "girdi: {}", r[0]);
        // rastgele alan yoksa dosya bayt bayt aynı
        if !s(&r[1]).contains("Eski Sunucu") {
            assert_eq!(got, s(&r[1]));
        }
    }
}

fn build(root: &Path, files: &Value) {
    for (name, body) in files.as_object().unwrap() {
        let p: PathBuf = root.join(name);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        let (text, age) = match body {
            Value::Array(a) => (s(&a[0]), a[1].as_u64().unwrap()),
            v => (s(v), 0),
        };
        fs::write(&p, text).unwrap();
        let t = UNIX_EPOCH + Duration::from_secs(1_700_000_000 - age);
        fs::File::options().write(true).open(&p).unwrap().set_modified(t).unwrap();
    }
}

#[test]
fn detection_matches() {
    for r in rows("detect") {
        let (spec, want) = (&r[0], &r[1]);
        let dir = tempfile::tempdir().unwrap();
        build(dir.path(), &spec["files"]);
        let sw = detect::software(dir.path());
        let jars: Vec<String> =
            detect::jars(dir.path()).iter().map(|j| j.replace(detect::ARGS_FILE, "unix_args.txt")).collect();
        let got = json!({
            "version": sw.version, "name": sw.name, "jars": jars,
            "proxy": detect::is_proxy(dir.path()), "modded": detect::is_modded(dir.path()),
        });
        assert_eq!(&got, want, "{}", spec["name"]);
    }
    for r in rows("neoforge") {
        assert_eq!(detect::neoforge_mc(s(&r[0])), s(&r[1]), "{}", r[0]);
    }
}

#[test]
fn translation_matches() {
    for r in rows("format") {
        let args: BTreeMap<String, String> = serde_json::from_value(r[1].clone()).unwrap();
        let args: Vec<(String, String)> = args.into_iter().collect();
        assert_eq!(i18n::format(s(&r[0]), &args), s(&r[2]));
    }
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../src/locales");
    for (code, want) in golden("i18n").as_object().unwrap() {
        let t = Translator::load(code, std::slice::from_ref(&dir));
        assert_eq!(json!(t.len()), want[0], "{code}");
        if code != "tr" {
            assert_eq!(t.t("Sunucu zaten çalışıyor!"), s(&want[1]), "{code}");
        }
        assert_eq!(t.t("böyle bir metin yok"), "böyle bir metin yok");
    }
}

/// Çekirdekteki her iletinin çevirisi olmalı (yeniler: src/tools/translations/99_rust.tsv).
#[test]
fn every_message_is_translated() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let en = Translator::load("en", &[root.join("../../../src/locales")]);
    let text = r#""((?:[^"\\]|\\.)*)""#;
    let one = regex::Regex::new(&format!(r"(?:Error|Text)::new\(\s*{text}")).unwrap();
    let two = regex::Regex::new(&format!(r"Text::new\(if \w+ \{{ {text} \}} else \{{ {text} \}}")).unwrap();
    let fold = regex::Regex::new(r"\\\r?\n\s*").unwrap();
    let (mut seen, mut missing) = (0, Vec::new());
    let direct = regex::Regex::new(&format!(r"\.t\({text}\)")).unwrap();
    for t in spypaper_core::esplora::texts() {
        if en.english(&t).is_none() {
            missing.push(t);
        }
    }
    let files = walkdir::WalkDir::new(root.join("src")).into_iter().flatten();
    for f in files.filter(|f| f.path().extension().is_some_and(|x| x == "rs")) {
        let code = fs::read_to_string(f.path()).unwrap();
        for c in one.captures_iter(&code).chain(two.captures_iter(&code)).chain(direct.captures_iter(&code)) {
            for m in c.iter().skip(1).flatten() {
                let msg = fold.replace_all(m.as_str(), "").replace("\\n", "\n").replace("\\\"", "\"");
                seen += 1;
                if en.english(&msg).is_none() {
                    missing.push(msg);
                }
            }
        }
    }
    assert!(seen > 60, "{seen}");
    assert!(missing.is_empty(), "çevirisi yok: {missing:#?}");
}
