//! İndirme ve kurulum: yarıda kopan bağlantı, yanlış özet, iptal, Bedrock güncellemesi, Java arşivi.
mod common;

use common::{serve, Page};
use sha2::{Digest, Sha256};
use spypaper_core::java::{JavaManager, EXE};
use spypaper_core::net::{Check, Net};
use spypaper_core::software::{self, Build, Kind};
use std::collections::HashMap;
use std::fs;
use std::io::{Cursor, Write};
use std::path::Path;

fn build(kind: Kind, url: &str, file: &str) -> Build {
    Build {
        kind,
        version: "1.21".into(),
        label: "5".into(),
        url: url.into(),
        file: file.into(),
        check: Check::None,
        size: 0,
        beta: false,
    }
}

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> =
        fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    v.sort();
    v
}

fn sha256(b: &[u8]) -> String {
    Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}

#[test]
fn a_bad_download_never_replaces_the_working_jar() {
    let body = vec![b'x'; 300_000];
    let good = sha256(&body);
    let web = serve(HashMap::from([
        ("https://s/yarim".into(), Page { body: body.clone(), length: 1_000_000 }),
        ("https://s/tam".into(), Page::from(body.clone())),
    ]));
    let net = Net::new("").with_mirror(&web.base);
    let d = tempfile::tempdir().unwrap();
    fs::write(d.path().join("purpur-1.jar"), "sağlam").unwrap();
    let go = |b: &Build, progress: &mut dyn FnMut(u64, u64) -> bool| {
        software::install(&net, b, d.path(), "purpur-1.jar", "", progress, &mut |_| {})
    };
    let same = || {
        assert_eq!(names(d.path()), ["purpur-1.jar"]);
        assert_eq!(fs::read_to_string(d.path().join("purpur-1.jar")).unwrap(), "sağlam");
    };
    for file in ["purpur-2.jar", "purpur-1.jar"] {
        let e = go(&build(Kind::Purpur, "https://s/yarim", file), &mut |_, _| true).unwrap_err();
        assert!(e.to_string().starts_with("İndirme başarısız:"), "{e}");
        same();
    }
    let missing = go(&build(Kind::Purpur, "https://s/yok", "purpur-2.jar"), &mut |_, _| true).unwrap_err();
    assert!(missing.to_string().contains("404"), "{missing}");
    same();
    let wrong = Build { check: Check::sha256(&"0".repeat(64)), ..build(Kind::Paper, "https://s/tam", "p.jar") };
    assert!(go(&wrong, &mut |_, _| true).unwrap_err().to_string().contains("SHA-256"));
    same();
    let e = go(&build(Kind::Purpur, "https://s/tam", "p.jar"), &mut |_, _| false).unwrap_err();
    assert_eq!(e.template, "İndirme iptal edildi.");
    same();
    for bad in ["../kacak.jar", "a/b.jar", "", "..\\x.jar", "c:x.jar"] {
        assert!(go(&build(Kind::Purpur, "https://s/tam", bad), &mut |_, _| true).is_err(), "{bad}");
    }
    same();

    let mut last = (0, 0);
    let right = Build { check: Check::sha256(&good.to_uppercase()), ..build(Kind::Paper, "https://s/tam", "p.jar") };
    let jar = go(&right, &mut |a, b| {
        last = (a, b);
        true
    });
    assert_eq!((jar.unwrap().as_str(), last), ("p.jar", (300_000, 300_000)));
    assert_eq!(names(d.path()), ["backups", "p.jar"]);
    let old = d.path().join("backups/jars");
    assert!(names(&old)[0].ends_with("_purpur-1.jar"));
}

fn zip_of(files: &[(&str, &str)]) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, text) in files {
        z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(text.as_bytes()).unwrap();
    }
    z.finish().unwrap().into_inner()
}

#[test]
fn bedrock_update_keeps_worlds_and_settings() {
    let exe = spypaper_core::bedrock::exe_name();
    let new = zip_of(&[
        (exe, "yeni"),
        ("server.properties", "varsayılan"),
        ("permissions.json", "[]"),
        ("worlds/Bedrock level/level.dat", "yeni dünya"),
        ("behavior_packs/vanilla/manifest.json", "{}"),
        ("../kacak.txt", "x"),
    ]);
    let links = format!(
        r#"{{"result": {{"links": [{{"downloadType": "serverBedrock{}", "downloadUrl": "https://m/x/bedrock-server-1.26.0.2.zip"}}]}}}}"#,
        if cfg!(windows) { "Windows" } else { "Linux" }
    );
    let api = "https://net-secondary.web.minecraft-services.net/api/v1.0/download/links";
    let web = serve(HashMap::from([
        (api.into(), links.into_bytes().into()),
        ("https://m/x/bedrock-server-1.26.0.2.zip".into(), new.into()),
    ]));
    let net = Net::new("").with_mirror(&web.base);
    assert_eq!(software::versions(&net, Kind::Bedrock).unwrap(), ["1.26.0.2"]);
    assert!(software::versions(&net, Kind::BedrockPreview).is_err());
    let software::Latest::Build(b) = software::latest(&net, Kind::Bedrock, "1.26.0.2", false).unwrap() else {
        panic!()
    };

    let top = tempfile::tempdir().unwrap();
    let d = top.path().join("s");
    fs::create_dir_all(d.join("worlds/Bedrock level")).unwrap();
    fs::write(d.join("worlds/Bedrock level/level.dat"), "benim dünyam").unwrap();
    fs::write(d.join("server.properties"), "benim ayarım").unwrap();
    fs::write(d.join(exe), "eski").unwrap();
    assert_eq!(software::install(&net, &b, &d, exe, "", &mut |_, _| true, &mut |_| {}).unwrap(), exe);
    let text = |f: &str| fs::read_to_string(d.join(f)).unwrap();
    assert_eq!((text(exe).as_str(), text("server.properties").as_str()), ("yeni", "benim ayarım"));
    assert_eq!(
        (text("permissions.json").as_str(), text("worlds/Bedrock level/level.dat").as_str()),
        ("[]", "benim dünyam")
    );
    assert!(text(".spypaper-bedrock.json").contains("behavior_packs/vanilla"));
    assert_eq!(names(top.path()), ["s"]);
    assert!(!d.join(&b.file).exists());
    let i = software::installed(&d, exe);
    assert_eq!((i.kind, i.version.as_str()), (Kind::Bedrock, "1.26.0.2"));
}

/// Adoptium'un verdiği gibi bir arşiv: `jdk-21.0.9+1-jre/bin/java` ve `release`.
fn java_archive(top: &str, extra: Option<(&str, &str)>) -> (Vec<u8>, &'static str) {
    let release = "JAVA_VERSION=\"21.0.9\"\nJAVA_RUNTIME_VERSION=\"21.0.9+1-LTS\"\nIMPLEMENTOR=\"Eclipse Adoptium\"\n";
    let bin = if cfg!(target_os = "macos") { "Contents/Home/bin" } else { "bin" };
    let home = bin.trim_end_matches("bin");
    let mut files = vec![(format!("{top}/{bin}/{EXE}"), "#!java"), (format!("{top}/{home}release"), release)];
    files.extend(extra.map(|(a, b)| (a.to_owned(), b)));
    if cfg!(windows) {
        let list: Vec<(&str, &str)> = files.iter().map(|(a, b)| (a.as_str(), *b)).collect();
        return (zip_of(&list), "zip");
    }
    let mut t = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
    for (name, text) in files {
        let mut h = tar::Header::new_gnu();
        h.set_size(text.len() as u64);
        h.set_mode(0o755);
        t.append_data(&mut h, name, text.as_bytes()).unwrap();
    }
    (t.into_inner().unwrap().finish().unwrap(), "tar.gz")
}

fn adoptium(body: Vec<u8>, ext: &str) -> Option<HashMap<String, Page>> {
    let os = match std::env::consts::OS {
        "windows" => "windows",
        "macos" => "mac",
        "linux" => "linux",
        _ => return None,
    };
    let arch = if cfg!(target_arch = "aarch64") { "aarch64" } else { "x64" };
    let url = |kind: &str| {
        format!("https://api.adoptium.net/v3/assets/latest/21/hotspot?architecture={arch}&image_type={kind}&os={os}&vendor=eclipse")
    };
    let json = format!(
        r#"[{{"binary": {{"package": {{"name": "jre.{ext}", "link": "https://g/jre.{ext}", "checksum": "{}"}}}}}}]"#,
        sha256(&body)
    );
    Some(HashMap::from([
        (url("jre"), b"[]".to_vec().into()), // JRE yoksa JDK'ya düşülür
        (url("jdk"), json.into_bytes().into()),
        (format!("https://g/jre.{ext}"), body.into()),
    ]))
}

#[test]
fn java_is_downloaded_and_found() {
    let (body, ext) = java_archive("jdk-21.0.9+1-jre", None);
    let Some(pages) = adoptium(body, ext) else { return };
    let web = serve(pages);
    let net = Net::new("").with_mirror(&web.base);
    let d = tempfile::tempdir().unwrap();
    let m = JavaManager::new(d.path());
    for _ in 0..2 {
        // ikinci kez: aynı sürümün üstüne
        let exe = m.download(&net, 21, &mut |_, _| true).unwrap();
        assert!(exe.starts_with(d.path().join("java")) && exe.is_file());
        assert_eq!(names(&d.path().join("java")), ["jdk-21.0.9+1-jre"]);
        let j = m.find().into_iter().find(|j| j.path == exe).unwrap();
        assert_eq!((j.major, j.version.as_str(), j.vendor.as_str()), (21, "21.0.9+1-LTS", "Eclipse Adoptium"));
    }
    assert!(m.download(&net, 17, &mut |_, _| true).is_err());
    assert_eq!(names(&d.path().join("java")), ["jdk-21.0.9+1-jre"]);
}

#[test]
fn a_strange_java_archive_is_refused() {
    let (body, ext) = java_archive("jdk", Some(("ikinci/klasor.txt", "x")));
    let Some(pages) = adoptium(body, ext) else { return };
    let web = serve(pages);
    let d = tempfile::tempdir().unwrap();
    let e = JavaManager::new(d.path()).download(&Net::new("").with_mirror(&web.base), 21, &mut |_, _| true);
    assert_eq!(e.unwrap_err().template, "Arşiv geçersiz.");
    assert!(names(&d.path().join("java")).is_empty());
}

/// Gerçek siteler. Ağ gerektirdiği için yalnızca istenince çalışır: cargo test --test net -- --ignored
#[test]
#[ignore = "internet gerekir"]
fn live_sites_answer() {
    let net = Net::new("github.com/TyraelDiablo/Spypaper-Releases");
    let mut bad = Vec::new();
    for k in Kind::ALL {
        let got = software::versions(&net, k).and_then(|v| {
            let first = v.first().cloned().unwrap_or_default();
            software::latest(&net, k, &first, true).map(|b| (v.len(), first, b))
        });
        println!("{}: {got:?}", k.key());
        if got.is_err() {
            bad.push(k.key());
        }
    }
    // küçük ve özeti olan gerçek bir indirme: Java kadar büyük değil, doğrulama yolu aynı
    let d = tempfile::tempdir().unwrap();
    let v = software::versions(&net, Kind::Velocity).unwrap();
    if let software::Latest::Build(b) = software::latest(&net, Kind::Velocity, &v[0], true).unwrap() {
        let jar = software::install(&net, &b, d.path(), "", "", &mut |_, _| true, &mut |_| {}).unwrap();
        assert_ne!(b.check, Check::None);
        println!("indirildi: {jar} {} bayt", fs::metadata(d.path().join(&jar)).unwrap().len());
    }
    assert!(bad.is_empty(), "yanıt vermeyenler: {bad:?}");

    // Modrinth: ara, eski bir sürümü kur, güncellemesini bul ve uygula
    use spypaper_core::modrinth::{self, Query};
    let (mc, loaders) = ("1.21.1", ["fabric".to_owned()]);
    let q = Query {
        text: "lithium".into(),
        kind: "mod".into(),
        version: mc.into(),
        loaders: loaders.to_vec(),
        ..Query::default()
    };
    let (hits, total) = modrinth::search(&net, &q).unwrap();
    let id = hits.iter().find(|h| h["slug"] == "lithium").expect("lithium")["id"].as_str().unwrap().to_owned();
    let all = modrinth::versions(&net, &id, &loaders, mc).unwrap();
    let chunky = modrinth::versions(&net, spypaper_core::pregen::PROJECT, &loaders, "").unwrap();
    assert!(chunky.iter().any(|v| v.file.to_lowercase().starts_with("chunky") && v.file.ends_with(".jar")));
    println!("modrinth: {total} sonuç, {} sürüm", all.len());
    let mods = d.path().join("mods");
    let old = modrinth::install(&net, &mods, all.last().unwrap(), &loaders, mc, &mut |_, _| true).unwrap();
    let found = modrinth::updates(&net, &mods, &loaders, mc).unwrap();
    println!(
        "kuruldu: {old:?}, güncelleme: {:?}",
        found.iter().map(|u| (&u.name, &u.current, u.latest())).collect::<Vec<_>>()
    );
    assert_eq!(found.len(), 1);
    modrinth::update(&net, &mods, &found[0], &mut |_, _| true).unwrap();
    assert!(modrinth::updates(&net, &mods, &loaders, mc).unwrap().is_empty() && names(&mods).len() == 1);
}
