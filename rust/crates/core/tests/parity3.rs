//! Python sürümüyle karşılaştırma, üçüncü bölüm (rust/tools/parity3.py).
mod common;

use base64::{engine::general_purpose::STANDARD, Engine};
use chrono::NaiveDateTime;
use serde_json::{json, Value};
use spypaper_core::gamelang::{self, GameLang, Status};
use spypaper_core::i18n::Translator;
use spypaper_core::logtrans::LogTranslator;
use spypaper_core::net::{Check, Net};
use spypaper_core::perfhist::{self, PerfHistory, Values};
use spypaper_core::players::{self, Account, Item, Place, Players, Slot};
use spypaper_core::software::{self, Kind, Latest};
use spypaper_core::{auth, java, perf, Lang, Settings};
use std::fs;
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

fn n(v: &Value) -> i64 {
    v.as_i64().unwrap()
}

fn close(a: f64, b: &Value) -> bool {
    (a - b.as_f64().unwrap()).abs() < 1e-4
}

fn write(path: &Path, data: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, data).unwrap();
}

fn game(dir: &Path, code: &str) -> GameLang {
    let g = golden("gamelang");
    write(&dir.join("Translation/en_us.json"), g["en"].to_string().as_bytes());
    write(&dir.join("Translation/TR_TR.json"), g["tr"].to_string().as_bytes());
    GameLang::load(&gamelang::dirs(dir, &dir.join("yok")), code)
}

fn ui(lang: &str) -> Lang {
    Lang::new(Translator::load(lang, &[Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../src/locales")]))
}

#[test]
fn game_language_and_log_translation_match() {
    for c in arr(&golden("gamelang")["cases"]) {
        let d = tempfile::tempdir().unwrap();
        let g = game(d.path(), s(&c["code"]));
        let want = match s(&c["status"]) {
            "ok" => Status::Ok,
            "fallback" => Status::English,
            _ => Status::Missing,
        };
        assert_eq!(g.status, want);
        for r in arr(&c["items"]) {
            assert_eq!(g.item_name(s(&r[0])), s(&r[1]));
        }
        for r in arr(&c["enchants"]) {
            assert_eq!(g.enchant_name(s(&r[0]), n(&r[1])), s(&r[2]));
        }
        assert_eq!(g.trim_text("wavy", "goo") + &g.trim_text("yok", "x"), s(&c["trim"]));
        for r in arr(&c["search"]) {
            assert_eq!(json!(g.search_items(s(&r[0]), n(&r[1]) as usize)), r[2], "{r}");
        }
        let t = LogTranslator::new(&ui(s(&c["ui"])));
        t.set_game(g);
        let table = LogTranslator::new(&ui(s(&c["ui"])));
        for round in 0..2 {
            for r in arr(&c["messages"]) {
                let (msg, python, got) = (s(&r[0]), s(&r[1]), t.message(s(&r[0])));
                // Bilinçli fark: oyunun dosyasında karşılığı olmadığı için 3.0'ın İngilizce bıraktığı satır
                // burada hazır tablodan çevrilir.
                if msg.trim_start_matches("System chat: ") == python && got == table.message(msg) {
                    continue;
                }
                assert_eq!(got, python, "{} / {} / {round}", c["code"], c["ui"]);
            }
        }
        for r in arr(&c["lines"]) {
            let (line, python, got) = (s(&r[0]), s(&r[1]), t.line(s(&r[0])));
            if python == line && got == table.line(line) {
                continue; // aynı bilinçli fark
            }
            assert_eq!(got, python);
        }
        for r in arr(&c["titles"]) {
            assert_eq!(t.title(s(&r[0])), s(&r[1]));
        }
    }
    let none = GameLang::load(&[], "tr_tr");
    assert_eq!((none.status, none.item_name("minecraft:a_b").as_str()), (Status::Missing, "A B"));
}

/// Panel dili çalışırken değişirse eski dilde saklanmış sonuç dönmez.
#[test]
fn translation_follows_the_panel_language() {
    let lang = ui("tr");
    let t = LogTranslator::new(&lang);
    assert_eq!(t.message("Saved the game"), "Oyun kaydedildi");
    lang.set((*ui("de").get()).clone());
    assert_eq!(t.message("Saved the game"), "Spiel gespeichert");
    lang.set((*ui("en").get()).clone());
    assert_eq!(t.message("Saved the game"), "Saved the game");
}

/// Uzun karşılaştırma: SPY_EXTRA, `[[dil klasörü, kod, panel dili], [[ileti, çeviri], …]]` içeren dosya.
#[test]
fn extra_messages_match() {
    let Some(f) = std::env::var_os("SPY_EXTRA") else { return };
    let v: Value = serde_json::from_str(&fs::read_to_string(f).unwrap()).unwrap();
    let t = LogTranslator::new(&ui(s(&v[0][2])));
    t.set_game(GameLang::load(&[s(&v[0][0]).into()], s(&v[0][1])));
    let bad: Vec<_> = arr(&v[1]).iter().filter(|r| t.message(s(&r[0])) != s(&r[1])).collect();
    for r in bad.iter().take(20) {
        println!("{}\n  python: {}\n  rust:   {}", r[0], r[1], t.message(s(&r[0])));
    }
    println!("{} ileti, {} farklı", arr(&v[1]).len(), bad.len());
    assert!(bad.is_empty());
}

// ------------------------------------------------------------------ panel doğrulaması
#[test]
fn panel_auth_matches() {
    let g = golden("auth");
    let now = g["now"].as_u64().unwrap();
    for set in arr(&g["sets"]) {
        for r in arr(&set[1]) {
            let d = tempfile::tempdir().unwrap();
            let st = Settings::open(d.path().join("config.json")).unwrap();
            st.set("panel_auth", set[0].clone()).unwrap();
            let a = auth::PanelAuth::new(&st);
            let t = arr(&r[0]);
            let got = a.check_at(s(&t[0]), s(&t[1]), s(&t[2]), now);
            assert_eq!(got.clone().err().map(|e| e.template), r[2].as_str(), "{:?} {t:?}", a.methods());
            assert_eq!(got.is_ok(), r[1] == true);
            assert_eq!(a.recovery_left() as i64, n(&r[3]), "{t:?}");
        }
    }
    for r in arr(&g["totp"]) {
        assert_eq!(auth::totp(s(&r[0]), r[1].as_u64().unwrap()).unwrap(), s(&r[2]));
    }
    for r in arr(&g["uri"]) {
        assert_eq!(auth::otpauth_uri("JBSWY3DPEHPK3PXP", s(&r[0])), s(&r[1]));
    }
    // Python'un sakladığı cevap özetleri burada da tutar (ß, sondaki Σ, İ/ı, birleşik harfler)
    for r in arr(&g["answers"]) {
        let d = tempfile::tempdir().unwrap();
        let st = Settings::open(d.path().join("config.json")).unwrap();
        st.set("panel_auth", json!({"question": {"q": "x", "a": r[1]}})).unwrap();
        let a = auth::PanelAuth::new(&st);
        assert!(a.check("", s(&r[0]), "").is_ok(), "{}", r[0]);
        assert!(a.check("", "başka", "").is_err());
    }
}

#[test]
fn panel_auth_setup() {
    let d = tempfile::tempdir().unwrap();
    let st = Settings::open(d.path().join("config.json")).unwrap();
    let a = auth::PanelAuth::new(&st);
    assert!(!a.enabled() && a.check("", "", "").is_ok() && a.on_sleep() && !a.on_start());
    assert!(a.set_password("kısa1").is_err() && a.set_password("uzunama rakamsız").is_err());
    a.set_password("пароль123").unwrap(); // Python yalnızca Latin harfi sayıyordu
    let (secret, codes) = (auth::new_secret(), auth::recovery_codes());
    assert_eq!((secret.len(), codes.len(), codes[0].len()), (32, 8, 9));
    a.set_totp(&secret, &codes).unwrap();
    a.set_when(true, false).unwrap();
    assert!(a.on_start() && !a.on_sleep());
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let code = auth::totp(&secret, now).unwrap();
    assert!(a.check("пароль123", "", &code).is_ok());
    assert!(a.check("пароль123", "", &codes[3]).is_ok());
    assert!(a.check("пароль123", "", &codes[3]).is_err()); // tek kullanımlık
    assert_eq!(a.recovery_left(), 7);
    // Spypaper kapanıp açılınca da aynı
    st.save().unwrap();
    let again = auth::PanelAuth::new(&Settings::open(d.path().join("config.json")).unwrap());
    assert!(again.check("пароль123", "", &codes[4]).is_ok());
    a.remove(auth::Method::Password).unwrap();
    a.remove(auth::Method::Totp).unwrap();
    assert!(!a.enabled());

    let mut l = auth::Limiter::default();
    let t = std::time::Instant::now();
    (0..4).for_each(|_| l.failed(t));
    assert_eq!(l.wait(t).as_secs(), 0);
    l.failed(t);
    assert_eq!(l.wait(t).as_secs(), 30);
    (0..40).for_each(|_| l.failed(t));
    assert_eq!(l.wait(t).as_secs(), 900);
    l.ok();
    assert_eq!(l.wait(t).as_secs(), 0);
}

// ------------------------------------------------------------------ TPS
#[test]
fn tps_replies_match() {
    let g = golden("perf");
    for r in arr(&g["probes"]) {
        assert_eq!(json!(perf::probes(s(&r[0]), s(&r[1]))), r[2], "{r}");
    }
    for r in arr(&g["replies"]) {
        let mut got = perf::Reply::default();
        for (line, hidden) in arr(&r[0]).iter().zip(arr(&r[1])) {
            assert_eq!(json!(got.read_line(s(line))), *hidden, "{line}");
        }
        let want = if r[2].is_null() { json!([null, null]) } else { r[2].clone() };
        if want == json!([null, 0.0]) {
            assert_eq!(got.tps(), Some(20.0)); // boş sunucuda 0 ms: Python TPS'i boş bırakıyordu
            continue;
        }
        assert_eq!(json!([got.tps(), got.mspt]), want, "{}", r[0]);
    }
}

#[test]
fn performance_history_matches() {
    let g = golden("perfhist");
    let d = tempfile::tempdir().unwrap();
    let h = PerfHistory::new(d.path());
    let time = |v: &Value| NaiveDateTime::parse_from_str(s(v), "%Y-%m-%dT%H:%M:%S").unwrap();
    for r in arr(&g["rows"]) {
        let f = |i: usize| r[i].as_f64();
        h.write(time(&r[0]), &Values { tps: f(1), mspt: f(2), ram_mb: f(3), cpu: f(4), players: f(5) }).unwrap();
    }
    for (name, text) in g["files"].as_object().unwrap() {
        assert_eq!(fs::read_to_string(d.path().join(".spypaper/perf").join(name)).unwrap(), s(text));
    }
    let now = time(&json!("2027-01-01T01:00:00"));
    let got = h.load(24, now);
    let show = |(t, v): &(NaiveDateTime, Values)| {
        json!([t.format("%Y-%m-%dT%H:%M:%S").to_string(), [v.tps, v.mspt, v.ram_mb, v.cpu, v.players]])
    };
    assert_eq!(Value::Array(got.iter().map(show).collect()), g["load"]);
    let (a, b, c) = perfhist::summary(&got, |v| v.tps).unwrap();
    assert!(close(a, &g["summary"][0]) && close(b, &g["summary"][1]) && close(c, &g["summary"][2]));
    assert_eq!(perfhist::worst_moments(&got, 1)[0].0, time(&g["worst"][0]));

    // dakikada bir yazar, 8 günden eskiyi siler
    write(&d.path().join(".spypaper/perf/20261220.csv"), b"x");
    assert!(h.tick(now, Values::default).unwrap());
    assert!(!h.tick(now + chrono::Duration::seconds(59), || unreachable!()).unwrap());
    assert!(h.tick(now + chrono::Duration::seconds(60), Values::default).unwrap());
    assert!(!d.path().join(".spypaper/perf/20261220.csv").exists());
    assert!(d.path().join(".spypaper/perf/20261231.csv").exists());
}

// ------------------------------------------------------------------ oyuncular
fn show_item(i: &Item) -> Value {
    json!({"id": i.id, "name": i.name, "count": i.count, "enchants": i.enchants, "stored": i.stored, "trim": i.trim,
           "custom_name": i.custom_name, "damage": i.damage, "color": i.color, "unbreakable": i.unbreakable,
           "extra": i.extra})
}

fn show_items(v: &[(Slot, Item)]) -> Value {
    v.iter()
        .map(|(s, i)| match s {
            Slot::Number(n) => json!([n, show_item(i)]),
            s => panic!("{s:?}"),
        })
        .collect()
}

fn same_place(a: &Option<Place>, b: &Value) -> bool {
    match a {
        None => b.is_null(),
        Some(p) => p.dimension == s(&b[0]) && close(p.x, &b[1]) && close(p.y, &b[2]) && close(p.z, &b[3]),
    }
}

#[test]
fn player_data_matches() {
    let g = golden("players");
    let d = tempfile::tempdir().unwrap();
    let lang = game(d.path(), "tr_tr");
    for (k, v) in g["files"].as_object().unwrap() {
        write(&d.path().join(k), s(v).as_bytes());
    }
    for (u, b) in g["dats"].as_object().unwrap() {
        write(&d.path().join(format!("hayat/playerdata/{u}.dat")), &STANDARD.decode(s(b)).unwrap());
    }
    write(&d.path().join("hayat/playerdata/00000000-0000-4000-8000-000000000000.dat"), b"bozuk");
    let store = Players::new(d.path());
    let mut list = store.list(Some(&["Can".into()]));
    let broken = list.iter().position(|p| p.name == "Bilinmeyen (00000000)").unwrap();
    assert!(store.details(&list.remove(broken), &lang).is_err());
    assert_eq!(list.len(), arr(&g["players"]).len());
    for (p, w) in list.iter().zip(arr(&g["players"])) {
        assert_eq!(json!([p.name, p.uuid, p.online]), json!([w["name"], w["uuid"], w["online"]]));
        let x = store.details(p, &lang).unwrap();
        assert_eq!(json!([x.xp_level, x.xp_progress]), w["xp"]);
        assert_eq!(json!([x.health, x.absorption, x.food]), w["health"]);
        assert_eq!(json!([x.gamemode, x.armor_points]), json!([w["mode"], w["armor_points"]]), "{}", p.name);
        assert_eq!(show_items(&x.inventory), w["inventory"]);
        assert_eq!(json!(x.armor.each_ref().map(|i| i.as_ref().map(show_item))), w["armor"]);
        assert_eq!(json!(x.offhand.as_ref().map(show_item)), w["offhand"]);
        assert_eq!(show_items(&x.ender), w["ender"]);
        assert!(same_place(&x.pos, &w["pos"]) && same_place(&x.last_death, &w["death"]), "{x:?}");
        assert_eq!(json!([x.rot.0, x.rot.1]), w["rot"]);
    }
    let notch = list.iter().find(|p| p.name == "Notch").unwrap();
    let st = store.stats(notch).unwrap();
    let want = ["play_time_sec", "deaths", "jumps", "mob_kills", "player_kills", "walk_cm"].map(|k| n(&g["stats"][k]));
    assert_eq!([st.play_time_sec, st.deaths, st.jumps, st.mob_kills, st.player_kills, st.walk_cm], want);
    assert!(st.last_seen.is_some());

    let adv = r#"{"minecraft:story/b": {"done": true}, "minecraft:story/a": {"done": true}, "minecraft:x": {"done": false},
                  "minecraft:recipes/y": {"done": true}, "DataVersion": 1}"#;
    write(&d.path().join(format!("hayat/players/advancements/{}.json", notch.uuid)), adv.as_bytes());
    assert_eq!(store.advancements(notch), ["story/a", "story/b"]);

    write(&notch.file.with_extension("dat_old"), b"x");
    assert_eq!(store.delete(notch).unwrap(), 4);
    assert!(!notch.file.exists() && !store.list(None).iter().any(|p| p.name == "Notch"));
    let moved = fs::read_dir(d.path().join("spypaper_deleted_players")).unwrap().next().unwrap().unwrap().path();
    assert!(moved.join(format!("hayat/playerdata/{}.dat", notch.uuid)).is_file());
}

#[test]
fn player_helpers_match() {
    let g = golden("players");
    for r in arr(&g["durability"]) {
        assert_eq!(i64::from(players::max_durability(s(&r[0]))), n(&r[1]), "{r}");
    }
    assert_eq!((players::max_durability("copper_helmet"), players::max_durability("copper_axe")), (121, 190));
    for r in arr(&g["armor"]) {
        assert_eq!(i64::from(players::armor_points(arr(&r[0]).iter().map(s))), n(&r[1]));
    }
    for r in arr(&g["offline"]) {
        assert_eq!(players::offline_uuid(s(&r[0])), s(&r[1]));
    }
    assert_eq!(players::offline_uuid("Notch"), "b50ad385-829d-3141-a216-7e7d7539ba7f");
    for r in arr(&g["account"]) {
        let want = match s(&r[1]) {
            "premium" => Account::Premium,
            "offline" => Account::Offline,
            _ => Account::Unknown,
        };
        assert_eq!(players::account_type(s(&r[0])), want);
    }
    for r in arr(&g["commands"]) {
        let p = s(&r[0]);
        let got = [players::heal, players::feed, players::starve, players::kill, players::to_spawn].map(|f| f(p));
        assert_eq!(json!(got), r[1]);
        let at = Place { dimension: "minecraft:overworld".into(), x: 1.0, y: -2.0, z: 3.0 };
        assert_eq!(players::give(p, "stone", 5), s(&r[2]));
        assert_eq!(players::teleport(p, &at), s(&r[3]));
        assert_eq!(players::teleport_to(p, "Can"), s(&r[4]));
    }
    // tırnak komutu bölemez
    assert_eq!(players::kill("a\" run op x"), "kill \"a run op x\"");
    for r in arr(&g["list"]) {
        let got = players::parse_list(s(&r[0])).map(|mut v| {
            v.sort();
            v
        });
        assert_eq!(json!(got), r[1]);
    }
    let r = golden("random_tp");
    let pts: Vec<(i32, i32)> = arr(&r[0]).iter().map(|p| (n(&p[0]) as i32, n(&p[1]) as i32)).collect();
    assert_eq!(json!(players::random_teleport("a b", &pts)), r[1]);
}

// ------------------------------------------------------------------ Java ve yazılım
#[test]
fn software_matches() {
    let g = golden("software");
    let pages = g["pages"].as_object().unwrap().iter();
    let pages = pages.map(|(k, v)| {
        let body = v.as_str().map_or_else(|| v.to_string(), str::to_owned);
        // Purpur'da Python "latest" adresini, Rust derlemenin kendi adresini kullanır
        (k.clone(), common::Page::from(body.into_bytes()))
    });
    let web = common::serve(pages.collect());
    let net = Net::new("ben@ornek\r\nX: y").with_mirror(&web.base);
    for r in arr(&g["versions"]) {
        let k = Kind::from_key(s(&r[0])).unwrap();
        assert_eq!(json!(software::versions(&net, k).unwrap()), r[1], "{}", r[0]);
    }
    for r in arr(&g["builds"]) {
        let (k, v, w) = (Kind::from_key(s(&r[0])).unwrap(), s(&r[1]), &r[3]);
        let got = match software::latest(&net, k, v, r[2] == true) {
            Ok(Latest::OnlyExperimental(e)) => json!({"experimental": e.to_string()}),
            Err(e) => json!({"error": e.to_string()}),
            Ok(Latest::Build(b)) => {
                let (sha1, sha256) = match &b.check {
                    Check::None => ("", ""),
                    Check::Sha1(h) => (h.as_str(), ""),
                    Check::Sha256(h) => ("", h.as_str()),
                    Check::Sha512(_) => unreachable!(),
                };
                let url = if k == Kind::Purpur { b.url.replace("/2300/", "/latest/") } else { b.url.clone() };
                json!({"label": b.label, "url": url, "name": b.file, "sha256": sha256, "sha1": sha1, "beta": b.beta, "size": b.size})
            }
        };
        assert_eq!(&got, w, "{k:?} {v}");
    }
    assert!(software::latest(&net, Kind::Paper, "../x", false).is_err());
    let seen = web.seen.lock().unwrap();
    // iletişim bilgisi yalnızca PaperMC'ye gider
    let contact = |h: &String| h.contains("contact: ben@ornekX: y)");
    assert!(seen.iter().any(contact) && seen.iter().all(|h| contact(h) == h.contains("papermc.io/")), "{}", seen[0]);
    assert!(seen.iter().all(|h| !h.contains("ben@ornek") || contact(h)) && !seen.iter().any(|h| h.contains("\nX:")));

    let d = tempfile::tempdir().unwrap();
    for r in arr(&g["installed"]) {
        let i = software::installed(d.path(), s(&r[0]));
        assert_eq!(json!([i.kind.key(), i.version, i.label]), r[1], "{}", r[0]);
    }
    for r in arr(&g["jar_versions"]) {
        // NeoForge/Forge'un başlatma dosyasının yolundan da sürüm okunur (Python boş bırakıyordu)
        let want = if s(&r[0]).contains("21.1.77") { "1.21.1" } else { s(&r[1]) };
        assert_eq!(java::mc_version(d.path(), s(&r[0])), want, "{}", r[0]);
    }
    for r in arr(&g["required"]) {
        let need = java::required(s(&r[0]));
        assert_eq!(json!([need, java::recommended(need)]), json!([r[1], r[2]]), "{}", r[0]);
    }
}

#[test]
fn mod_compatibility_matches() {
    use spypaper_core::modcompat::Requirement;
    let g = golden("modcompat");
    for (kind, make) in [
        (
            "fabric",
            (|v| Requirement::Fabric(arr(v).iter().map(|x| s(x).to_owned()).collect())) as fn(&Value) -> Requirement,
        ),
        ("maven", |v| Requirement::Maven(s(v).to_owned())),
    ] {
        for r in arr(&g[kind]) {
            let spec = if r[0].is_string() && kind == "fabric" { json!([r[0]]) } else { r[0].clone() };
            let got: Vec<Option<bool>> = arr(&g["mc"]).iter().map(|mc| make(&spec).supports(s(mc))).collect();
            assert_eq!(json!(got), r[1], "{kind} {}", r[0]);
        }
    }
}
