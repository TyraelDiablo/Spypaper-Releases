//! Python sürümüyle karşılaştırma, yedinci bölüm (rust/tools/parity7.py).
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use spypaper_core::image::Image;
use spypaper_core::{iconrender, modlang};
use std::fs;
use std::io::Write;
use std::path::Path;

fn golden(key: &str) -> Value {
    let all: Value = serde_json::from_str(include_str!("parity.json")).unwrap();
    all[key].clone()
}

fn jar(path: &Path, files: impl Iterator<Item = (String, Vec<u8>)>) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut z = zip::ZipWriter::new(fs::File::create(path).unwrap());
    for (n, d) in files {
        z.start_file(n, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(&d).unwrap();
    }
    z.finish().unwrap();
}

#[test]
fn language_files_match() {
    let g = golden("modlang");
    let d = tempfile::tempdir().unwrap();
    for (p, files) in g["jars"].as_object().unwrap() {
        let files = files.as_object().unwrap().iter();
        jar(&d.path().join(p), files.map(|(k, v)| (k.clone(), v.as_str().unwrap().into())));
    }
    for (p, t) in g["copy"].as_object().unwrap() {
        fs::create_dir_all(d.path().join(p).parent().unwrap()).unwrap();
        fs::write(d.path().join(p), t.as_str().unwrap()).unwrap();
    }
    let folders = [d.path().join("mods"), d.path().join("plugins")];
    for (code, want) in g["scan"].as_object().unwrap() {
        let all = modlang::scan(&folders, code);
        let head = |m: &modlang::Mod| json!([m.name, m.jar(), m.total, m.missing]);
        let wanted: Vec<Value> = want.as_array().unwrap().iter().map(|m| json!(m.as_array().unwrap()[..4])).collect();
        assert_eq!(all.iter().map(head).collect::<Vec<_>>(), wanted, "{code}");
        for (m, want) in all.iter().zip(want.as_array().unwrap()) {
            let files: Vec<Value> = m
                .files
                .iter()
                .map(|f| {
                    let (en, have) = m.load(f).unwrap();
                    json!([f.en, f.target, f.mc, f.label, en, have])
                })
                .collect();
            let wanted: Vec<Value> =
                want[4].as_array().unwrap().iter().map(|f| json!(f.as_array().unwrap()[..6])).collect();
            assert_eq!(files, wanted, "{code} {}", m.name);
            for (f, want) in m.files.iter().zip(want[4].as_array().unwrap()) {
                if code != "tr_tr" {
                    continue;
                }
                let (en, mut new) = m.load(f).unwrap();
                new.insert(en.keys().next().unwrap().clone(), "YENİ".into());
                assert_eq!(json!(m.save(f, &new).unwrap()), want[6], "{}", f.en);
                let saved = m.load(f).unwrap().1;
                let got: std::collections::BTreeMap<_, _> = saved.iter().collect();
                assert_eq!(got, want[7].as_object().unwrap().iter().collect(), "{}", f.en);
            }
        }
    }
    // sayı gibi metin olmayan ayarlar çeviride de durur (Python sürümü bunları düşürüyordu)
    let copy = fs::read_to_string(d.path().join("plugins/Eklenti/lang/tr.yml")).unwrap();
    assert!(copy.contains("n: 5") && copy.contains("a: \"YENİ\""), "{copy}");
    let m = modlang::Mod::read(&d.path().join("plugins/eklenti.jar"), "tr_tr");
    assert!(d.path().join("backups/mods/orijinal/Eklenti/tr.yml").is_file());
    assert!(m.restore().unwrap());
    assert_eq!(fs::read(&m.path).unwrap(), fs::read(d.path().join("backups/mods/orijinal/eklenti.jar")).unwrap());
}

#[test]
fn icons_look_the_same() {
    let g = golden("icons");
    let d = tempfile::tempdir().unwrap();
    let bytes = |v: &Value| STANDARD.decode(v.as_str().unwrap()).unwrap();
    let p = d.path().join("c.jar");
    jar(&p, g["files"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), bytes(v))));
    assert_eq!(iconrender::render_all(&p, d.path(), &mut |_, _| true).unwrap(), 4);
    for (name, want) in g["icons"].as_object().unwrap() {
        let want = Image::read(&bytes(want)).unwrap();
        let got = Image::read(&fs::read(d.path().join(format!("{name}.png"))).unwrap()).unwrap();
        // kenarlarda yuvarlama farkı olabilir
        let same = want.rgba.chunks(4).zip(got.rgba.chunks(4));
        let bad = same.filter(|(a, b)| a.iter().zip(*b).any(|(x, y)| x.abs_diff(*y) > 6)).count();
        assert!(bad * 100 < 64 * 64 * 3, "{name}: {bad}");
    }
}
