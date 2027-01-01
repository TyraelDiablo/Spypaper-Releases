//! Python sürümüyle karşılaştırma, ikinci bölüm (rust/tools/parity2.py).
use chrono::{Duration, Local, NaiveDate, NaiveDateTime};
use serde_json::{json, Map, Value};
use spypaper_core::danger::{Area, Danger, Dimension, Parts, Seed};
use spypaper_core::logwatch::{self, LogEvent, LogWatcher};
use spypaper_core::maintenance::{Maintenance, Plan};
use spypaper_core::safemode::{self, Verdict};
use spypaper_core::{playermsg, scheduler::Task, Lang, ServerProcess, Settings};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::Path;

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

fn time(v: &Value) -> NaiveDateTime {
    NaiveDateTime::parse_from_str(s(v), "%Y-%m-%dT%H:%M:%S").unwrap()
}

fn iso(t: NaiveDateTime) -> Value {
    json!(t.format("%Y-%m-%dT%H:%M:%S").to_string())
}

fn close(a: f64, b: &Value) -> bool {
    (a - b.as_f64().unwrap()).abs() < 0.01
}

#[test]
fn log_events_match() {
    let g = golden("log");
    let lines: Vec<String> = arr(&g["lines"]).iter().map(|l| s(l).to_owned()).collect();
    let end: NaiveDate = s(&g["end"]).parse().unwrap();
    let evs = logwatch::parse_lines(&lines, end);
    let show = |e: &LogEvent| json!([iso(e.time), e.kind.as_str(), e.player, e.text, e.raw]);
    for (got, want) in evs.iter().map(show).zip(arr(&g["events"])) {
        assert_eq!(&got, want);
    }
    assert_eq!(evs.len(), arr(&g["events"]).len());
    let (tl, online) = logwatch::online_timeline(&evs);
    assert_eq!(Value::Array(tl.iter().map(|(t, n)| json!([iso(*t), n])).collect()), g["timeline"]);
    assert_eq!(json!(online), g["online"]);
    let got = logwatch::sessions(&evs, time(&g["now"]));
    let want = g["sessions"].as_object().unwrap();
    assert_eq!(got.len(), want.len());
    assert!(want.iter().all(|(p, t)| close(got[p], t)), "{got:?}");
    assert_eq!(json!(logwatch::hourly_counts(&evs, end)), g["hourly"]);
    // saati geçersiz satır Python'da hata veriyordu, burada atlanır
    assert!(logwatch::parse_lines(&["[25:61:00 INFO]: x".into()], end).is_empty());
}

#[test]
fn history_matches() {
    let g = golden("history");
    let d = tempfile::tempdir().unwrap();
    let today = Local::now().date_naive();
    let now = today.and_hms_opt(1, 0, 0).unwrap();
    fs::create_dir(d.path().join("logs")).unwrap();
    for a in arr(&g["archives"]) {
        let day = today - Duration::days(a[0].as_i64().unwrap());
        let f = fs::File::create(d.path().join(format!("logs/{day}-1.log.gz"))).unwrap();
        let mut gz = flate2::write::GzEncoder::new(f, flate2::Compression::fast());
        gz.write_all(s(&a[1]).as_bytes()).unwrap();
        gz.finish().unwrap();
    }
    fs::write(d.path().join("logs/latest.log"), s(&g["latest"])).unwrap();
    let mut w = LogWatcher::new(d.path());
    w.poll();
    let days: Vec<Value> = w
        .daily_history(7, today)
        .iter()
        .map(|x| json!([(today - x.date).num_days(), x.players, x.joins, x.deaths]))
        .collect();
    assert_eq!(Value::Array(days), g["days"]);
    let h = w.player_history("ali", 30, now);
    let rel = |t: NaiveDateTime| (now - t).num_seconds();
    let got: Vec<Value> = h.sessions.iter().map(|(a, b)| json!([rel(*a), b.map(rel)])).collect();
    assert_eq!(Value::Array(got), g["sessions"]);
    assert!(close(h.week, &g["week"]) && close(h.period, &g["period"]), "{h:?}");
    assert!(h.hours.iter().zip(arr(&g["hours"])).all(|(a, b)| close(*a, b)), "{h:?}");
}

#[test]
fn safe_mode_matches() {
    for r in arr(&golden("safemode")) {
        let cmd = s(&r[0]);
        assert_eq!(safemode::command_root(cmd), s(&r[1]), "{cmd}");
        for (level, want) in arr(&r[2]).iter().enumerate() {
            let got = match safemode::check(level as i64, cmd) {
                Verdict::Allow => json!(["allow", ""]),
                Verdict::Confirm(w) => json!(["confirm", w]),
                Verdict::Block(w) => json!(["block", w]),
            };
            assert_eq!(&got, want, "{cmd} düzey {level}");
        }
    }
    assert_eq!(safemode::check(2, "bukkit:reload confirm"), safemode::check(2, "reload")); // Python bunu kaçırıyordu
    for r in arr(&golden("pin")) {
        assert!(safemode::verify_pin(s(&r[0]), s(&r[1])));
        assert!(!safemode::verify_pin("yanlış", s(&r[1])));
    }
    let h = safemode::hash_pin("4321");
    assert!(safemode::verify_pin("4321", &h) && h.len() == 32 + 1 + 64);
    for bad in ["", "$", "zz$zz", "00$", "ğ$ğ"] {
        assert!(!safemode::verify_pin("", bad), "{bad}");
    }
}

#[test]
fn tasks_match() {
    for r in arr(&golden("tasks")) {
        let t = Task::from_value(&r[0]);
        let mut v = t.to_value();
        if r[0].get("id").is_none() {
            assert_eq!(v.as_object_mut().unwrap().shift_remove("id").unwrap().as_str().unwrap().len(), 8);
        }
        assert_eq!(v, r[1]);
        assert_eq!(Task::from_value(&t.to_value()), t);
        for sp in arr(&r[2]) {
            let got: Vec<Value> = t.occurrences(time(&sp[0]), time(&sp[1])).into_iter().map(iso).collect();
            assert_eq!(Value::Array(got), sp[2], "{} {}-{}", r[0], sp[0], sp[1]);
        }
        for n in arr(&r[3]) {
            assert_eq!(t.next_run(time(&n[0])).map_or(Value::Null, iso), n[1], "{} {}", r[0], n[0]);
        }
    }
}

#[test]
fn maintenance_plans_match() {
    for r in arr(&golden("plans")) {
        let p = Plan::from_value(&r[0]);
        assert_eq!(p.to_value(), r[1]);
        for n in arr(&r[2]) {
            let got: Vec<Value> = p.next_window(time(&n[0])).map_or(vec![], |w| vec![iso(w.0), iso(w.1)]);
            assert_eq!(Value::Array(got), n[1], "{} {}", r[0], n[0]);
        }
    }
}

#[test]
fn player_messages_match() {
    assert_eq!(json!(playermsg::MESSAGES), golden("messages"));
    for r in arr(&golden("tellraw")) {
        assert_eq!(playermsg::tellraw(s(&r[0]), &Lang::default()), r[1]);
    }
    assert_eq!(
        playermsg::parse_locale("[12:00:00 INFO]: [SpypaperMessages] locale Ali_1 tr_TR"),
        Some(("Ali_1".into(), "tr_tr".into()))
    );
}

// ------------------------------------------------------------------ klasör senaryoları
fn put(root: &Path, tree: &Value) {
    for (k, v) in tree.as_object().unwrap() {
        let p = root.join(k);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, s(v)).unwrap();
    }
}

fn tree_of(root: &Path) -> Value {
    let mut out = BTreeMap::new();
    for e in walkdir::WalkDir::new(root).into_iter().map(Result::unwrap).filter(|e| e.file_type().is_file()) {
        let rel: Vec<_> = e.path().strip_prefix(root).unwrap().iter().map(|p| p.to_str().unwrap()).collect();
        if rel[0] != "backups" {
            out.insert(rel.join("/"), fs::read_to_string(e.path()).unwrap());
        }
    }
    json!(out)
}

fn server_in(d: &Path) -> ServerProcess {
    let set = Settings::open(d.join("config.json")).unwrap();
    ServerProcess::new(set.add_server(d.join("s").to_str().unwrap(), "x").unwrap())
}

fn dim(v: &Value) -> Option<Dimension> {
    match s(v) {
        "overworld" => Some(Dimension::Overworld),
        "nether" => Some(Dimension::Nether),
        "end" => Some(Dimension::End),
        _ => None,
    }
}

#[test]
fn danger_zone_matches() {
    for r in arr(&golden("danger")) {
        let (name, op, kw, g) = (s(&r[0]), s(&r[1]), &r[2], &r[3]);
        let d = tempfile::tempdir().unwrap();
        let sp = d.path().join("s");
        put(&sp, &g["before"]);
        fs::create_dir(sp.join("backups")).unwrap();
        let mut z = zip::ZipWriter::new(fs::File::create(sp.join("backups/y.zip")).unwrap());
        for (k, v) in g["backup"].as_object().unwrap() {
            z.start_file(k.as_str(), zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(s(v).as_bytes()).unwrap();
        }
        z.finish().unwrap();
        let dz = Danger::new(&server_in(d.path()));
        let bk = match op {
            "reset" => {
                let seed = match kw.get("seed_mode").map(s) {
                    Some("keep") => Seed::Keep,
                    Some("custom") => Seed::Custom(s(&kw["seed"]).into()),
                    _ => Seed::Random,
                };
                let dims: Vec<_> = arr(&kw["dims"]).iter().filter_map(dim).collect();
                dz.reset_world(&dims, seed, true).unwrap().1
            }
            "players" => dz.reset_players().map(|_| None).unwrap(),
            "restore" => dz.restore("y.zip", true, |_, _| {}).unwrap().1,
            _ => {
                let has = |p: &str| arr(&kw["parts"]).iter().any(|x| x == p);
                let list = || kw.get("players").map_or(vec![], |l| arr(l).iter().map(|x| s(x).into()).collect());
                let n = |i: usize| kw["area"][i].as_i64().unwrap();
                let parts = Parts {
                    dimensions: arr(&kw["parts"]).iter().filter_map(dim).collect(),
                    players: has("players").then(list),
                    area: has("area").then(|| Area {
                        dimension: dim(&kw["area"][0]).unwrap(),
                        x: n(1),
                        z: n(2),
                        radius: n(3),
                    }),
                };
                dz.restore_partial("y.zip", &parts, true, |_, _| {}).unwrap().1
            }
        };
        // geçici klasörler de (.spypaper-…) geride kalmamalı
        assert_eq!(tree_of(&sp), g["after"], "{name}");
        assert_eq!(bk.is_some_and(|p| p.is_file()), op != "players", "{name}");
    }
}

#[test]
fn maintenance_files_match() {
    for r in arr(&golden("maintenance")) {
        let (name, g) = (s(&r[0]), &r[3]);
        let d = tempfile::tempdir().unwrap();
        let sp = d.path().join("s");
        put(&sp, &r[1]);
        let server = server_in(d.path());
        let m = Maintenance::new(&server, &Lang::default(), Vec::new);
        m.enable_now().unwrap();
        assert!(m.active());
        assert_eq!(parsed(tree_of(&sp)), parsed(g["during"].clone()), "{name} (bakımda)");
        if !r[2].is_null() {
            let file = if r[1].get("allowlist.json").is_some() { "allowlist.json" } else { "whitelist.json" };
            fs::write(sp.join(file), s(&r[2])).unwrap();
        }
        m.disable().unwrap();
        assert_eq!(parsed(tree_of(&sp)), parsed(g["after"].clone()), "{name} (sonra)");
        assert_eq!(server.profile().get("maintenance_state"), g["state"], "{name}");
        assert!(!sp.join("backups/whitelist_maintenance.json").exists());
    }
}

/// .json dosyaları içerikçe karşılaştırılır (boşluk düzeni önemsiz).
fn parsed(tree: Value) -> Map<String, Value> {
    let Value::Object(m) = tree else { panic!() };
    let read = |k: &str, v: Value| if k.ends_with(".json") { serde_json::from_str(s(&v)).unwrap() } else { v };
    m.into_iter().map(|(k, v)| (k.clone(), read(&k, v))).collect()
}
