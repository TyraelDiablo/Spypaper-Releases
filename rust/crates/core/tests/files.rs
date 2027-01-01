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

// ------------------------------------------------------------------ Tehlikeli Bölge (hepsi geçici klasörlerde)
struct Danger {
    dir: tempfile::TempDir,
    dz: spypaper_core::danger::Danger,
}

fn danger(level: &str) -> Danger {
    let dir = tempfile::tempdir().unwrap();
    let sp = dir.path().join("s");
    fs::create_dir(&sp).unwrap();
    fs::write(sp.join("server.properties"), format!("level-name={level}\nlevel-seed=5\n")).unwrap();
    fs::write(sp.join("notlar.txt"), "x").unwrap();
    let settings = Settings::open(dir.path().join("config.json")).unwrap();
    let p = settings.add_server(sp.to_str().unwrap(), "x").unwrap();
    let dz = spypaper_core::danger::Danger::new(&spypaper_core::ServerProcess::new(p));
    Danger { dir, dz }
}

impl Danger {
    fn sp(&self) -> std::path::PathBuf {
        self.dir.path().join("s")
    }

    fn zip(&self, name: &str, files: &[(&str, &str)]) {
        fs::create_dir_all(self.sp().join("backups")).unwrap();
        let mut z = zip::ZipWriter::new(fs::File::create(self.sp().join("backups").join(name)).unwrap());
        let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        for (k, v) in files {
            z.start_file(*k, stored).unwrap();
            std::io::Write::write_all(&mut z, v.as_bytes()).unwrap();
        }
        z.finish().unwrap();
    }
}

#[test]
fn bad_backups_never_touch_the_world() {
    let d = danger("world");
    world(&d.sp(), "world");
    let before = fs::read(d.sp().join("world/level.dat")).unwrap();
    d.zip("slip.zip", &[("world/a", "1"), ("world/../../disari.txt", "x")]);
    d.zip("ters.zip", &[("..\\disari.txt", "x")]);
    d.zip("mutlak.zip", &[("/disari.txt", "x")]);
    d.zip("surucu.zip", &[("C:/disari.txt", "x")]);
    d.zip("eklenti.zip", &[("plugins/x.jar", "x")]);
    d.zip("bos.zip", &[]);
    fs::write(d.sp().join("backups/zipdegil.zip"), "selam").unwrap();
    // içindeki bir bayt bozulmuş yedek: sağlama toplamı tutmaz
    d.zip("bozuk.zip", &[("world/level.dat", "BURASIDEGISECEK"), ("world/b", "2")]);
    let p = d.sp().join("backups/bozuk.zip");
    let mut raw = fs::read(&p).unwrap();
    let i = raw.windows(5).position(|w| w == b"BURAS").unwrap();
    raw[i] = b'X';
    fs::write(&p, raw).unwrap();
    for f in [
        "slip.zip",
        "ters.zip",
        "mutlak.zip",
        "surucu.zip",
        "eklenti.zip",
        "bos.zip",
        "zipdegil.zip",
        "bozuk.zip",
        "yok.zip",
        "",
        "../config.json",
    ] {
        assert!(d.dz.restore(f, true, |_, _| {}).is_err(), "{f}");
        assert_eq!(fs::read(d.sp().join("world/level.dat")).unwrap(), before, "{f}");
    }
    assert!(!d.dir.path().join("disari.txt").exists());
    // geçici klasör de, gereksiz güvenlik yedeği de kalmaz
    assert_eq!(names(&d.sp()), ["backups", "notlar.txt", "server.properties", "world"]);
    assert!(!names(&d.sp().join("backups")).iter().any(|n| n.starts_with("before_")));
}

#[test]
fn restoring_one_world_keeps_its_neighbours() {
    let d = danger("./worlds/ana/");
    world(&d.sp(), "worlds/ana");
    world(&d.sp(), "worlds/diger");
    d.zip("y.zip", &[("worlds/ana/level.dat", "eski"), ("worlds/ana_nether/level.dat", "eski")]);
    let (units, bk) = d.dz.restore("y.zip", true, |_, _| {}).unwrap();
    assert_eq!(units, ["worlds/ana", "worlds/ana_nether"]);
    assert_eq!(fs::read_to_string(d.sp().join("worlds/ana/level.dat")).unwrap(), "eski");
    assert!(!d.sp().join("worlds/ana/region").exists());
    assert!(d.sp().join("worlds/diger/region").exists());
    // güvenlik yedeğiyle geri dönülebilir
    let bk = bk.unwrap().file_name().unwrap().to_str().unwrap().to_owned();
    d.dz.restore(&bk, false, |_, _| {}).unwrap();
    assert!(d.sp().join("worlds/ana/region/r.0.0.mca").exists());
}

#[cfg(windows)]
#[test]
fn a_file_in_use_cancels_the_whole_reset() {
    use spypaper_core::danger::{Dimension, Seed};
    let d = danger("world");
    world(&d.sp(), "world");
    world(&d.sp(), "world_nether");
    let open = fs::File::open(d.sp().join("world_nether/level.dat")).unwrap();
    assert!(d.dz.reset_world(&[Dimension::Overworld, Dimension::Nether], Seed::Random, false).is_err());
    drop(open);
    assert!(d.sp().join("world/region/r.0.0.mca").exists() && d.sp().join("world_nether/level.dat").exists());
    assert_eq!(names(&d.sp()), ["notlar.txt", "server.properties", "world", "world_nether"]);
}

/// Yalnızca denetim sınanır: `may_delete` hiçbir şey silmez.
#[test]
fn protected_folders_may_not_be_deleted() {
    use spypaper_core::danger::may_delete;
    let d = danger("world");
    let other = tempfile::tempdir().unwrap();
    assert!(may_delete(&d.sp(), other.path()));
    assert!(!may_delete(&d.sp(), &d.sp())); // Spypaper'ın kendi klasörü
    fs::create_dir(d.sp().join("spypaper")).unwrap();
    assert!(!may_delete(&d.sp(), &d.sp().join("spypaper"))); // onu içeren klasör
    fs::write(other.path().join("tatil.jpg"), "x").unwrap();
    assert!(!may_delete(other.path(), &d.sp())); // sunucuya benzemiyor
    let home = std::env::home_dir().unwrap();
    assert!(!may_delete(&home, other.path()) && !may_delete(home.parent().unwrap(), other.path()));
    assert!(!may_delete(home.ancestors().last().unwrap(), other.path()));
    assert!(!may_delete(&d.sp().join("yok"), other.path()));
}

#[test]
fn plugin_folder() {
    let d = tempfile::tempdir().unwrap();
    let sp = d.path().join("s");
    fs::create_dir_all(sp.join("plugins")).unwrap();
    for f in ["b.jar", "A.jar", "c.jar.disabled", "not.txt"] {
        fs::write(sp.join("plugins").join(f), "x").unwrap();
    }
    let s = Settings::open(d.path().join("config.json")).unwrap();
    let store = spypaper_core::plugins::PluginStore::new(s.add_server(sp.to_str().unwrap(), "").unwrap());
    let show = || -> Vec<String> {
        store.list().iter().map(|f| format!("{}{}", f.name, if f.enabled { "" } else { " kapalı" })).collect()
    };
    assert_eq!(show(), ["A.jar", "b.jar", "c.jar.disabled kapalı"]);
    assert_eq!(store.toggle("b.jar").unwrap(), "b.jar.disabled");
    assert_eq!(store.toggle("c.jar.disabled").unwrap(), "c.jar");
    fs::write(sp.join("plugins/b.jar"), "yeni").unwrap();
    assert!(store.toggle("b.jar").is_err()); // kapalı eskisinin üzerine yazmaz
    assert_eq!(fs::read_to_string(sp.join("plugins/b.jar.disabled")).unwrap(), "x");
    for bad in ["../server.properties", "..", "", "C:x", "a/b.jar"] {
        assert!(store.remove(bad).is_err() && store.toggle(bad).is_err(), "{bad}");
    }
    store.remove("A.jar").unwrap();
    store.remove("A.jar").unwrap(); // zaten yok
    let new = d.path().join("yeni eklenti.jar");
    fs::write(&new, "j").unwrap();
    store.add(&[new]).unwrap();
    assert_eq!(show(), ["b.jar", "b.jar.disabled kapalı", "c.jar", "yeni eklenti.jar"]);
}

#[test]
fn log_watcher_follows_rotation() {
    let d = tempfile::tempdir().unwrap();
    let log = d.path().join("logs/latest.log");
    let mut w = spypaper_core::logwatch::LogWatcher::new(d.path());
    assert_eq!(w.poll(), 0);
    fs::create_dir(d.path().join("logs")).unwrap();
    let add = |b: &[u8]| {
        let mut f = fs::File::options().create(true).append(true).open(&log).unwrap();
        std::io::Write::write_all(&mut f, b).unwrap();
    };
    add("[10:00:00 INFO]: Ali joined the game\r\n[10:00:01 INFO]: <Ali> ğ".as_bytes());
    assert_eq!((w.poll(), w.online()), (1, vec!["Ali".to_owned()]));
    add(&"ü\n".as_bytes()[..1]); // harfin yarısı: sonraki okumada tamamlanır
    assert_eq!(w.poll(), 0);
    add(&"ü\n".as_bytes()[1..]);
    assert_eq!(w.poll(), 1);
    assert_eq!(w.events[1].text, "ğü");
    assert_eq!(w.poll(), 0);
    // yeni dosya eskisinden uzun olsa bile yenilendiği anlaşılır
    let g = w.generation;
    fs::rename(&log, d.path().join("logs/eski.log")).unwrap();
    add("[11:00:00 INFO]: Veli joined the game\n".repeat(5).as_bytes());
    assert_eq!((w.poll(), w.generation), (5, g + 1));
    assert_eq!(w.online(), ["Veli"]);
}
