//! Python sürümüyle karşılaştırma, altıncı bölüm (rust/tools/parity6.py).
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use spypaper_core::commands::{suggest, texts, Context};
use spypaper_core::i18n::Translator;
use spypaper_core::image::Image;
use spypaper_core::{bedrock_addon, content, spymods};
use std::fs;
use std::io::Read;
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

// ------------------------------------------------------------------ içerik editörü
fn arr(v: &Value) -> &[Value] {
    v.as_array().unwrap()
}

/// Python'daki `show`: JSON çözülür, zip açılır, PNG piksellerine bakılır.
fn show(name: &str, data: &[u8]) -> Value {
    if name.ends_with(".json") || name.ends_with(".mcmeta") {
        return serde_json::from_slice(data).unwrap();
    }
    if name.ends_with(".zip") || name.ends_with(".mcpack") {
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(data)).unwrap();
        let names: Vec<String> = z.file_names().map(str::to_owned).collect();
        let mut out = serde_json::Map::new();
        for n in names {
            let mut b = Vec::new();
            z.by_name(&n).unwrap().read_to_end(&mut b).unwrap();
            out.insert(n.clone(), show(&n, &b));
        }
        return out.into();
    }
    if name.ends_with(".png") {
        let i = Image::read(data).unwrap();
        return json!([i.width, i.height, STANDARD.encode(i.rgba)]);
    }
    String::from_utf8_lossy(data).into_owned().into()
}

fn tree(root: &Path) -> Value {
    let all = walkdir::WalkDir::new(root).into_iter().flatten().filter(|e| e.file_type().is_file());
    let name = |p: &Path| p.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
    all.map(|e| (name(e.path()), show(&name(e.path()), &fs::read(e.path()).unwrap())))
        .collect::<serde_json::Map<_, _>>()
        .into()
}

/// Farkın yeri görünsün; sayılar 7 ile 7.0 aynı sayılır, sürüm numaraları ve kimlikler karşılaştırılmaz.
fn same(at: &str, a: &Value, b: &Value) {
    let skip = ["/version", "/uuid", "/pack_id", "/header/uuid"];
    if skip.iter().any(|s| at.ends_with(s)) {
        return;
    }
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            assert!((x.as_f64().unwrap() - y.as_f64().unwrap()).abs() < 1e-6, "{at}: {a} {b}")
        }
        (Value::Array(x), Value::Array(y)) => {
            assert_eq!(x.len(), y.len(), "{at}: {a} {b}");
            x.iter().zip(y).enumerate().for_each(|(i, (x, y))| same(&format!("{at}/{i}"), x, y));
        }
        (Value::Object(x), Value::Object(y)) => {
            let keys =
                |m: &serde_json::Map<String, Value>| m.keys().cloned().collect::<std::collections::BTreeSet<_>>();
            assert_eq!(keys(x), keys(y), "{at}");
            x.iter().for_each(|(k, v)| same(&format!("{at}/{k}"), v, &y[k]));
        }
        (Value::String(x), Value::String(y)) if at.ends_with(".mcfunction") => {
            let plain = |s: &str| s.replace("\\u2764", "❤").replace("\\u2620", "☠").replace(' ', "");
            assert_eq!(plain(x), plain(y), "{at}");
        }
        _ => assert_eq!(a, b, "{at}"),
    }
}

fn sources(server: &Path, g: &Value) {
    fs::create_dir_all(content::folder(server)).unwrap();
    for (n, d) in g["files"].as_object().unwrap() {
        fs::write(content::folder(server).join(n), STANDARD.decode(d.as_str().unwrap()).unwrap()).unwrap();
    }
}

#[test]
fn content_packs_match() {
    let g = golden("content");
    for row in arr(&g["build"]) {
        let (d, mc) = (tempfile::tempdir().unwrap(), row[0].as_str().unwrap());
        fs::create_dir_all(d.path().join("world")).unwrap();
        fs::create_dir_all(d.path().join("plugins/Geyser-Spigot")).unwrap();
        fs::write(d.path().join("plugins/Geyser-Spigot/config.yml"), "").unwrap();
        sources(d.path(), &g);
        assert!(content::build(d.path(), "world", mc, arr(&row[1]), Default::default()).unwrap());
        fs::remove_dir_all(content::folder(d.path())).unwrap();
        same(mc, &tree(d.path()), &row[2]);
        let give = arr(&row[1]).iter().filter(|c| c["type"] != "hud" && c["type"] != "block");
        let give: Vec<String> = give.map(|c| content::give_command("Ali", c, mc)).collect();
        // JSON yazısındaki boşluklar dışında aynı
        assert_eq!(json!(give).to_string().replace(' ', ""), row[3].to_string().replace(' ', ""), "{mc}");
    }
}

#[test]
fn bedrock_addon_matches() {
    let (g, d) = (golden("content"), tempfile::tempdir().unwrap());
    fs::write(d.path().join("server.properties"), "level-name=Dunya\n").unwrap();
    fs::create_dir_all(d.path().join("worlds/Dunya")).unwrap();
    sources(d.path(), &g);
    let b = bedrock_addon::build(d.path(), arr(&g["all"])).unwrap();
    assert_eq!(json!([b.count, b.skipped, b.faces]), json!([g["addon"][0], g["addon"][1], g["addon"][2]]));
    fs::remove_dir_all(content::folder(d.path())).unwrap();
    same("bds", &tree(d.path()), &g["addon"][3]);
    // içerik kalmayınca paketler dünyadan da kalkar
    bedrock_addon::build(d.path(), &[]).unwrap();
    assert!(!d.path().join("behavior_packs/spypaper_content").exists());
    assert_eq!(tree(d.path())["worlds/Dunya/world_behavior_packs.json"], json!([]));
}

#[test]
fn spypaper_mods_match() {
    let (g, tr) = (golden("spymods"), Translator::build("tr", &|_| Vec::new()));
    let list: Vec<Value> =
        spymods::MODS.iter().map(|m| json!([m.id, m.name, m.about, m.warning, m.resource, m.cleanup])).collect();
    assert_eq!(list.len(), arr(&g["list"]).len());
    for m in arr(&g["list"]) {
        assert!(list.contains(m), "{m}");
    }
    let d = tempfile::tempdir().unwrap();
    fs::create_dir_all(d.path().join("w")).unwrap();
    for m in spymods::MODS.iter().filter(|m| !m.resource) {
        spymods::install(d.path(), "w", "26.4", m.id, &tr).unwrap();
        assert!(spymods::installed(d.path(), "w", m.id));
        same(m.id, &tree(&d.path().join("w/datapacks").join(format!("spypaper_mod_{}", m.id))), &g["files"][m.id]);
        spymods::remove(d.path(), "w", m.id).unwrap();
        assert!(!spymods::installed(d.path(), "w", m.id));
    }
    let bars: serde_json::Map<String, Value> =
        spymods::resource_files(&json!(["flat_bars"])).iter().map(|(n, d)| (n.clone(), show(n, d))).collect();
    same("flat_bars", &bars.into(), &g["files"]["flat_bars"]);
}
