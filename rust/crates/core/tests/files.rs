//! Ayar dosyası ve yedek testleri (disk üzerinde).
use serde_json::{json, Value};
use spypaper_core::{backup::Backups, Settings};
use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> =
        fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    v.sort();
    v
}

#[test]
fn broken_config_is_kept() {
    for bad in ["{\"servers\": [,]}", "[]", "{\"servers\": {}}", "{\"servers\": [1]}", "", "\u{0}\u{0}"] {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("config.json");
        fs::write(&p, bad).unwrap();
        let s = Settings::open(&p).unwrap();
        assert!(s.servers().is_empty());
        assert_eq!(fs::read_to_string(s.broken_copy().unwrap()).unwrap(), bad);
    }
}

#[test]
fn bom_is_accepted() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("config.json");
    fs::write(&p, "\u{feff}{\"servers\": [{\"id\": \"a\", \"name\": \"A\"}]}").unwrap();
    let s = Settings::open(&p).unwrap();
    assert!(s.broken_copy().is_none());
    assert_eq!(s.servers()[0].name(), "A");
}

#[test]
fn unreadable_config_is_an_error() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("config.json");
    fs::create_dir(&p).unwrap(); // var ama dosya olarak okunamıyor
    assert!(Settings::open(&p).is_err());
    assert!(p.is_dir());
}

#[test]
fn unchanged_config_is_not_rewritten() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("config.json");
    Settings::open(&p).unwrap();
    let old = SystemTime::now() - Duration::from_secs(1000);
    let f = fs::File::options().write(true).open(&p).unwrap();
    f.set_modified(old).unwrap();
    drop(f);
    let before = fs::metadata(&p).unwrap().modified().unwrap();
    Settings::open(&p).unwrap();
    assert_eq!(fs::metadata(&p).unwrap().modified().unwrap(), before);
}

#[test]
fn servers_and_sharing() {
    let d = tempfile::tempdir().unwrap();
    let sp = d.path().join("Benim Sunucum");
    fs::create_dir(&sp).unwrap();
    fs::write(sp.join("paper-26.3-10.jar"), "").unwrap();
    let p = d.path().join("config.json");
    let s = Settings::open(&p).unwrap();
    let a = s.add_server(sp.to_str().unwrap(), "").unwrap();
    assert_eq!((a.name().as_str(), a.text("jar_name").as_str()), ("Benim Sunucum", "paper-26.3-10.jar"));
    a.set("pin_hash", "gizli").unwrap();
    a.set("discord", json!({"webhook": "https://x", "on": true})).unwrap();
    s.touch(a.id()).unwrap();
    // aynı ayarların kopyası aynı veriyi görür, yeniden açılınca da durur
    assert_eq!(s.clone().server(a.id()).unwrap().get("pin_hash"), "gizli");
    assert_eq!(Settings::open(&p).unwrap().get("last_server"), a.id());

    let out = d.path().join("disa.json");
    s.export(&out, false).unwrap();
    let v: Value = serde_json::from_str(&fs::read_to_string(&out).unwrap()).unwrap();
    assert_eq!(v["servers"][0]["discord"], json!({"on": true}));
    assert!(v["servers"][0].get("pin_hash").is_none());

    s.remove_server(a.id()).unwrap();
    assert!(s.servers().is_empty() && s.get("last_server") == "" && sp.is_dir());
    assert_eq!(s.import(&out).unwrap(), 1);
    assert_eq!(s.servers()[0].name(), "Benim Sunucum");
    assert!(s.get("_spypaper_export").is_null());
    let bak = fs::read_to_string(d.path().join("config.json.bak")).unwrap();
    assert!(serde_json::from_str::<Value>(&bak).unwrap()["servers"].as_array().unwrap().is_empty());
    fs::write(&out, "{\"servers\": 5}").unwrap();
    assert!(s.import(&out).is_err());
    assert_eq!(s.servers().len(), 1); // geçersiz dosya ayarları bozmaz
}

fn world(root: &Path, name: &str) {
    fs::create_dir_all(root.join(name).join("region")).unwrap();
    fs::write(root.join(name).join("level.dat"), name).unwrap();
    fs::write(root.join(name).join("session.lock"), "kilit").unwrap();
    fs::write(root.join(name).join("region").join("r.0.0.mca"), vec![7u8; 300_000]).unwrap();
}

#[test]
fn backup_uses_the_real_world() {
    let d = tempfile::tempdir().unwrap();
    let b = Backups::new(d.path());
    assert!(b.create("world_backup", 0, |_, _| {}).is_err());
    world(d.path(), "hayatta ğ");
    world(d.path(), "hayatta ğ_nether");
    world(d.path(), "world"); // eskiden kalan, kullanılmayan dünya
    fs::write(d.path().join("server.properties"), "level-name=hayatta ğ\n").unwrap();
    let mut last = (0, 0);
    let c = b.create("world_backup", 0, |i, n| last = (i, n)).unwrap();
    assert_eq!((c.files, last, c.skipped.len()), (4, (4, 4), 0));
    let mut z = zip::ZipArchive::new(fs::File::open(&c.path).unwrap()).unwrap();
    let mut got: Vec<String> = z.file_names().map(String::from).collect();
    got.sort();
    assert_eq!(got[0], "hayatta ğ/level.dat");
    assert!(got.iter().all(|n| n.starts_with("hayatta ğ") && !n.contains("session.lock")), "{got:?}");
    let mut buf = Vec::new();
    std::io::Read::read_to_end(&mut z.by_name("hayatta ğ/region/r.0.0.mca").unwrap(), &mut buf).unwrap();
    assert_eq!(buf, vec![7u8; 300_000]);

    // level-name'in klasörü yoksa varsayılan adlar
    fs::write(d.path().join("server.properties"), "level-name=yeni\n").unwrap();
    assert_eq!(b.world_dirs(), ["world"]);
}

#[test]
fn pruning_keeps_the_newest() {
    let d = tempfile::tempdir().unwrap();
    world(d.path(), "world");
    let b = Backups::new(d.path());
    fs::create_dir(b.folder()).unwrap();
    for i in 1..=4u64 {
        let p = b.folder().join(format!("eski{i}.zip"));
        fs::write(&p, "x").unwrap();
        let t = SystemTime::now() - Duration::from_secs(1000 * i);
        fs::File::options().write(true).open(p).unwrap().set_modified(t).unwrap();
    }
    fs::write(b.folder().join("whitelist_maintenance.json"), "[]").unwrap();
    let c = b.create("world_backup", 2, |_, _| {}).unwrap();
    assert_eq!(c.pruned, ["eski2.zip", "eski3.zip", "eski4.zip"]);
    let left = names(&b.folder());
    assert_eq!(left.len(), 3, "{left:?}"); // yeni yedek + eski1 + bakım dosyası
    assert!(left.contains(&"eski1.zip".to_owned()) && !left.iter().any(|n| n.ends_with(".part")));
    // aynı saniyede ikinci yedek birincinin üzerine yazmaz
    let c2 = b.create("world_backup", 0, |_, _| {}).unwrap();
    assert_ne!(c.path, c2.path);
}
