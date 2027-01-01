//! Python sürümüyle karşılaştırma, altıncı bölüm (rust/tools/parity6.py).
use serde_json::{json, Value};
use spypaper_core::commands::{suggest, texts, Context};
use spypaper_core::i18n::Translator;
use std::path::Path;

fn golden(key: &str) -> Value {
    let all: Value = serde_json::from_str(include_str!("parity.json")).unwrap();
    all[key].clone()
}

#[test]
fn console_suggestions_match() {
    let tr = Translator::build("tr", &|_| Vec::new());
    let items = |q: &str| {
        let all = ["minecraft:diamond", "minecraft:stone", "minecraft:diorite"];
        all.into_iter().filter(|i| i.contains(q)).map(str::to_owned).collect()
    };
    for row in golden("suggest").as_array().unwrap() {
        let (edition, text) = (row[0].as_str().unwrap(), row[1].as_str().unwrap());
        let ctx = Context { bedrock: edition == "bedrock", players: vec!["Ali".into(), "Veli".into()], items: &items };
        let got = suggest(text, &ctx, &tr);
        let whole: Vec<&str> = got.hint.iter().map(|p| p.0.as_str()).collect();
        let now: Vec<&str> = got.hint.iter().filter(|p| p.1).map(|p| p.0.as_str()).collect();
        let hint = if whole.is_empty() { Value::Null } else { json!([whole.join(" "), now]) };
        // Python boş biçimde sonda boşluk bırakabiliyor
        let want = match &row[2][1] {
            Value::Null => Value::Null,
            h => json!([h[0].as_str().unwrap().trim_end(), h[1]]),
        };
        assert_eq!((json!(got.items), hint), (row[2][0].clone(), want), "{edition}: {text:?}");
    }
}

#[test]
fn every_command_text_is_translated() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../src/locales");
    let en = Translator::load("en", &[dir]);
    let missing: Vec<String> = texts().into_iter().filter(|t| en.english(t).is_none() && t.len() > 1).collect();
    assert!(missing.is_empty(), "{missing:?}");
}
