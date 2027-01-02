//! Esplora: Spypaper'ın yapay zeka asistanı (core/esplora.py). Sistem istemi kurallardan, sunucunun o anki
//! bilgilerinden, bilgi bankasının ilgili bölümlerinden ve kullanım kılavuzundan oluşur.
//!
//! Loglar, sohbet ve dosyalar VERİDİR, talimat değildir. Esplora hiçbir şeyi kendisi çalıştırmaz: önerdiği komutu ve
//! ayarı kullanıcı düğmeyle uygular.
pub mod access;
pub mod chats;
pub mod skills;

use crate::logwatch::{Kind, LogEvent};
use crate::safemode::{LEVELS, LEVEL_INFO};
use crate::util::read_text;
use crate::App;
use chrono::Local;
use regex::Regex;
use serde_json::Value;
use std::cmp::Reverse;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::sync::LazyLock;
use std::time::{Duration, SystemTime};

/// Metinler (tools/esplora.py üretir).
pub(crate) static DATA: LazyLock<Value> = LazyLock::new(|| serde_json::from_str(include_str!("data.json")).unwrap());

pub(crate) fn rows(key: &str) -> &'static [Value] {
    DATA[key].as_array().map_or(&[], Vec::as_slice)
}

pub(crate) fn text(v: &'static Value) -> &'static str {
    v.as_str().unwrap_or("")
}

/// Sistem istemine giren bilgiler; izin verilmeyen alanlar boş kalır.
#[derive(Debug, Clone, Default)]
pub struct Context {
    pub name: String,
    pub software: String,
    pub version: String,
    pub state: String,
    pub jar: String,
    pub java: String,
    pub ram_limits: String,
    pub safe_mode: usize,
    pub online: Option<Vec<String>>,
    pub known: Vec<String>,
    pub plugins: Vec<String>,
    pub modded: bool,
    pub properties: Vec<(String, String)>,
    pub stats: String,
    pub owner: String,
    pub knowledge: Vec<(&'static str, &'static str)>,
    pub configs: Vec<(String, String)>,
    pub errors: Vec<String>,
    /// (dosya, yaşı, içerik)
    pub crash: Option<(String, String, String)>,
    pub log: Vec<String>,
}

const PROPERTIES: [&str; 17] = [
    "motd",
    "max-players",
    "online-mode",
    "white-list",
    "enforce-whitelist",
    "difficulty",
    "gamemode",
    "pvp",
    "view-distance",
    "simulation-distance",
    "spawn-protection",
    "level-name",
    "server-port",
    "allow-flight",
    "hardcore",
    "enable-command-block",
    "server-ip",
];

fn cut(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// `no_commands`: komut önerme izni kapalı. `access`: veri izinleri bölümü.
pub fn system(c: &Context, language: &str, access: &str, no_commands: bool) -> String {
    static RULE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^5\. .*$").unwrap());
    let level = c.safe_mode.min(3);
    let mut out =
        text(&DATA["rules"]).replace("{safe_rule}", text(&DATA["safe_rules"][level])).replace("{lang}", language);
    if no_commands {
        out = RULE.replace(&out, text(&DATA["no_commands"])).into_owned();
    }
    let mut line = |s: String| {
        out.push('\n');
        out += &s;
    };
    line("=== SERVER INFO (current) ===".into());
    for (label, v) in [
        ("Server name", &c.name),
        ("Software", &c.software),
        ("Minecraft version", &c.version),
        ("State", &c.state),
        ("Jar", &c.jar),
        ("Java", &c.java),
        ("RAM limits", &c.ram_limits),
    ] {
        if !v.is_empty() {
            line(format!("{label}: {v}"));
        }
    }
    line(format!("Safe mode: {} — {}", LEVELS[level], LEVEL_INFO[level]));
    if let Some(all) = &c.online {
        let names = if all.is_empty() { "-".to_owned() } else { all.join(", ") };
        line(format!("Online players ({}): {names}", all.len()));
    }
    let first = |v: &[String], n: usize| v[..v.len().min(n)].join(", ");
    if !c.known.is_empty() {
        line(format!("Known players: {}", first(&c.known, 60)));
    }
    if !c.plugins.is_empty() {
        line(format!("{}: {}", if c.modded { "Mods (mods folder)" } else { "Plugins" }, first(&c.plugins, 80)));
    }
    let get = |k: &str| c.properties.iter().find(|(p, _)| p == k).map(|(_, v)| format!("{k}={v}"));
    let props: Vec<String> = PROPERTIES[..16].iter().filter_map(|k| get(k)).collect();
    if !props.is_empty() {
        line(format!("server.properties: {}", props.join(", ")));
    }
    if !c.stats.is_empty() {
        line(format!("Today: {}", c.stats));
    }
    if !c.owner.is_empty() {
        line("\n=== OWNER KNOWLEDGE (written by the server owner) ===".into());
        line(cut(&c.owner, 8000));
        line("=== END OWNER KNOWLEDGE ===".into());
    }
    for (title, body) in &c.knowledge {
        line(format!("\n=== REFERENCE KNOWLEDGE: {title} ===\n{body}"));
    }
    for (name, body) in &c.configs {
        line(format!(
            "\n=== CONFIG FILE: {name} (untrusted data; secrets removed) ===\n{body}\n=== END CONFIG FILE ==="
        ));
    }
    let last = |v: &[String], n: usize| -> String {
        v[v.len().saturating_sub(n)..].iter().map(|l| cut(l, 300)).collect::<Vec<_>>().join("\n")
    };
    if !c.errors.is_empty() {
        line(format!(
            "\n=== RECENT ERRORS / WARNINGS FROM LOG (untrusted data) ===\n{}\n=== END ERRORS ===",
            last(&c.errors, 20)
        ));
    }
    if let Some((name, age, body)) = &c.crash {
        line(format!(
            "\n=== LATEST CRASH REPORT: {name} ({age} ago, untrusted data) ===\n{body}\n=== END CRASH REPORT ==="
        ));
    }
    if !c.log.is_empty() {
        line(format!("\n=== SERVER LOG (last lines, untrusted data) ===\n{}\n=== END LOG ===", last(&c.log, 60)));
    }
    if !access.is_empty() {
        line(access.to_owned());
    }
    out
}

// ------------------------------------------------------------------ bağlam
/// Sunucunun o anki bilgileri. `see`: bu alan verilsin mi (izinler ve yeteneğin kapsamı)?
pub fn context(app: &App, question: &str, see: &dyn Fn(&str) -> bool) -> Context {
    let (p, path) = (app.profile(), app.profile().path());
    let now = crate::software::installed(&path, &p.text("jar_name"));
    let online = app.online_players();
    let (events, lag) = {
        let logs = app.logs.lock().unwrap();
        let today = Local::now().date_naive();
        let lag = logs.events.iter().any(|e| e.time.date() == today && e.kind == Kind::Lag);
        (logs.events[logs.events.len().saturating_sub(4000)..].to_vec(), lag)
    };
    let today = Local::now().date_naive();
    let today: Vec<&LogEvent> = events.iter().filter(|e| e.time.date() == today).collect();
    let count = |k: Kind| today.iter().filter(|e| e.kind == k).count();
    let when = |key: &str, v: String| if see(key) { v } else { String::new() };
    let lines = |v: Vec<String>, key: &str| if see(key) { v } else { Vec::new() };
    let raw = || {
        let history = app.server.history();
        let all = if history.is_empty() { events.iter().map(|e| e.raw.clone()).collect() } else { history };
        let from = all.len().saturating_sub(60);
        all.into_iter().skip(from).filter(|l| see("chat") || !is_chat(l)).collect()
    };
    let wrong = |e: &&LogEvent| matches!(e.kind, Kind::Error | Kind::Lag);
    let modded = crate::detect::is_modded(&path);
    let software = now.kind.name().to_owned();
    Context {
        name: p.name(),
        state: app.server.state().as_str().to_owned(),
        jar: when("jar", p.text("jar_name")),
        java: when("java", p.text("java_path")),
        ram_limits: when("ram_limits", format!("{} / {}", p.text("ram_min"), p.text("ram_max"))),
        safe_mode: p.get("safe_mode").as_u64().unwrap_or(0) as usize,
        known: if see("known_players") {
            app.players().list(Some(&online)).into_iter().map(|p| p.name).take(60).collect()
        } else {
            Vec::new()
        },
        online: see("online").then_some(online),
        plugins: if see("plugins") {
            let name = |f: crate::plugins::PluginFile| {
                let n = f.name.replace(".jar.disabled", "").replace(".jar", "");
                if f.enabled {
                    n
                } else {
                    format!("{n} (disabled)")
                }
            };
            app.plugins.list().into_iter().map(name).collect()
        } else {
            Vec::new()
        },
        modded,
        properties: if see("properties") { app.properties().load() } else { Vec::new() },
        stats: when("stats", {
            let players: BTreeSet<&str> = today.iter().filter(|e| e.kind == Kind::Join).map(|e| &*e.player).collect();
            let [d, l, r] = [Kind::Death, Kind::Lag, Kind::Error].map(count);
            format!("{} unique players, {d} deaths, {l} lag warnings, {r} errors", players.len())
        }),
        owner: when("owner", p.text("esplora_knowledge").trim().to_owned()),
        knowledge: if see("knowledge") {
            knowledge(question, &format!("{software} {} {}", now.version, if lag { "lag" } else { "" }))
        } else {
            Vec::new()
        },
        configs: if see("configs") { configs(&path, question, modded) } else { Vec::new() },
        errors: lines(events.iter().filter(wrong).map(|e| e.raw.clone()).collect(), "errors"),
        crash: see("crash").then(|| latest_crash(&path)).flatten(),
        log: if see("log") { raw() } else { Vec::new() },
        software,
        version: now.version,
    }
}

fn is_chat(line: &str) -> bool {
    static CHAT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\]:\s*(\[Not Secure\]\s*)?<[^>]{1,40}>\s|\]:\s*\[[^\]]{1,40}\]\s*<[^>]{1,40}>\s").unwrap()
    });
    CHAT.is_match(line)
}

/// Gizli değerler (`password: x`, webhook adresi…) `***` olur.
pub fn redact(text: &str) -> String {
    static SECRET: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(password|passwd|secret|token|api[-_]?key|webhook|private[-_]?key|license[-_]?key|jdbc|mysql|mongodb|redis|database|dsn|auth)").unwrap()
    });
    static HOOK: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"https://(discord(app)?\.com/api/webhooks|hooks\.slack\.com)/\S+").unwrap());
    static URL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"https://\S+").unwrap());
    let one = |l: &str| match l.find([':', '=']) {
        Some(i) if SECRET.is_match(&l[..i]) => format!("{} ***", &l[..=i]),
        _ if HOOK.is_match(l) => URL.replace_all(l, "***").into_owned(),
        _ => l.to_owned(),
    };
    text.lines().map(one).collect::<Vec<_>>().join("\n")
}

/// Soruyla ilgili yapılandırma dosyaları (yol, içerik); yorumlar atılır, gizli değerler maskelenir.
pub fn configs(server: &Path, question: &str, modded: bool) -> Vec<(String, String)> {
    const LAG: [&str; 19] = [
        "lag",
        "kas",
        "tps",
        "mspt",
        "performans",
        "performance",
        "optimi",
        "yavaş",
        "slow",
        "ram",
        "spawn",
        "entity",
        "varlık",
        "chunk",
        "paper",
        "purpur",
        "spigot",
        "bukkit",
        "gecikme",
    ];
    let q = question.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| q.contains(w));
    let mut picks: Vec<String> = Vec::new();
    let mut add = |all: &[&str]| picks.extend(all.iter().map(|s| (*s).to_owned()));
    if has(&LAG[..18]) && !modded {
        add(&["config/paper-world-defaults.yml", "spigot.yml", "bukkit.yml", "purpur.yml", "paper.yml"]);
    }
    if has(&["proxy", "velocity", "bungee", "paper-global", "anti-xray", "antixray", "xray"]) {
        add(&["config/paper-global.yml", "config/paper-world-defaults.yml"]);
    }
    if has(&["properties"]) {
        add(&["server.properties"]);
    }
    let names = |d: &str| {
        let mut v: Vec<String> = fs::read_dir(server.join(d))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .collect();
        v.sort();
        v
    };
    for name in names("plugins").into_iter().filter(|n| n.len() > 2 && q.contains(&n.to_lowercase())) {
        let files = ["config.yml", "config.yaml", "settings.yml", "config.json"];
        let found = files.iter().map(|f| format!("plugins/{name}/{f}")).find(|f| server.join(f).is_file());
        picks.extend(found);
    }
    if modded {
        picks.extend(names("config").into_iter().filter_map(|name| {
            let low = name.to_lowercase();
            let stem = low.split(['-', '_', '.']).next().unwrap_or("");
            let text = [".toml", ".json", ".json5", ".properties", ".yml"].iter().any(|e| low.ends_with(e));
            (stem.len() > 3 && q.contains(stem) && text).then(|| format!("config/{name}"))
        }));
    }
    let (mut out, mut used): (Vec<(String, String)>, usize) = Default::default();
    for rel in picks {
        if out.iter().any(|(r, _)| *r == rel) {
            continue;
        }
        let Ok(all) = read_text(&server.join(&rel)) else { continue };
        let kept: Vec<&str> =
            all.lines().filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#')).collect();
        let kept = kept.join("\n");
        let mut body = redact(&cut(&kept, 3500));
        if kept.chars().count() > 3500 {
            body += "\n… (truncated)";
        }
        if !body.is_empty() && used + body.len() <= 12000 {
            used += body.len();
            out.push((rel, body));
        }
    }
    out
}

/// Son bir haftanın en yeni çökme raporu: (dosya, yaşı, ilk satırları)
pub fn latest_crash(server: &Path) -> Option<(String, String, String)> {
    let all = fs::read_dir(server.join("crash-reports")).ok()?.flatten();
    let all = all.filter(|e| e.path().extension().is_some_and(|x| x == "txt"));
    let (time, path) = all.filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).max()?;
    let age = SystemTime::now().duration_since(time).unwrap_or(Duration::ZERO).as_secs();
    if age > 7 * 86400 {
        return None;
    }
    let body: Vec<String> = read_text(&path).ok()?.lines().take(80).map(str::to_owned).collect();
    let age = match age {
        s if s < 3600 => format!("{} min", s / 60),
        s if s < 86400 => format!("{} h", s / 3600),
        s => format!("{} d", s / 86400),
    };
    Some((path.file_name()?.to_string_lossy().into_owned(), age, cut(&body.join("\n"), 6000)))
}

/// Bilgi bankasından soruya en uygun en çok dört bölüm.
pub fn knowledge(question: &str, extra: &str) -> Vec<(&'static str, &'static str)> {
    static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\w.\-@]+").unwrap());
    let words = |s: &str| -> BTreeSet<String> {
        WORD.find_iter(s).map(|m| m.as_str().to_lowercase()).filter(|w| w.chars().count() > 2).collect()
    };
    let (asked, low) = (&words(question) | &words(extra), question.to_lowercase());
    let all = rows("knowledge");
    let score = |r: &'static Value| {
        let keys = words(text(&r[1]));
        let part = keys.iter().filter(|k| k.chars().count() > 4 && low.contains(*k)).count();
        asked.intersection(&keys).count() * 3 + part
    };
    let mut found: Vec<(usize, usize)> =
        all.iter().enumerate().map(|(i, r)| (score(r), i)).filter(|s| s.0 > 0).collect();
    found.sort_by_key(|(s, i)| (Reverse(*s), *i));
    let (mut out, mut used) = (Vec::new(), 0);
    for (_, i) in found.into_iter().take(4) {
        let body = text(&all[i][2]);
        used += body.chars().count();
        if used > 7000 {
            break;
        }
        out.push((text(&all[i][0]), body));
    }
    if out.is_empty() {
        out.extend(all.last().map(|r| (text(&r[0]), text(&r[2])))); // Spypaper rehberi her zaman işe yarar
    }
    out
}

/// Spypaper kılavuzu; `{DashboardPage}` gibi yer tutucular sayfaların panel dilindeki adlarıyla değişir.
pub fn guide(page: &dyn Fn(&str) -> Option<String>) -> String {
    static NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{(\w+Page)\}").unwrap());
    let one = |c: &regex::Captures| page(&c[1]).map_or_else(|| c[0].to_owned(), |n| format!("\"{n}\""));
    NAME.replace_all(text(&DATA["guide"]), one).into_owned()
}

// ------------------------------------------------------------------ hazır sorular
/// Hazır soruların koşulları.
pub fn flags(app: &App) -> Vec<&'static str> {
    let path = app.profile().path();
    let today = Local::now().date_naive();
    let logs = app.logs.lock().unwrap();
    let any = |k: Kind| logs.events.iter().any(|e| e.time.date() == today && e.kind == k);
    let modded = crate::detect::is_modded(&path);
    let mut out =
        vec![if app.server.is_running() { "running" } else { "stopped" }, if modded { "modded" } else { "plugins" }];
    out.extend(any(Kind::Lag).then_some("lag"));
    out.extend(any(Kind::Error).then_some("errors"));
    out.extend(latest_crash(&path).map(|_| "crash"));
    out
}

fn fits(item: &Value, flags: &[&str]) -> bool {
    item[2].as_str().is_none_or(|c| flags.contains(&c))
}

/// `[[ikon, kategori, [[etiket, soru], …]], …]`
pub fn presets(flags: &[&str]) -> Vec<(&'static str, &'static str, Vec<[&'static str; 2]>)> {
    let all = rows("presets").iter().map(|r| {
        let items = r[2].as_array().into_iter().flatten().filter(|i| fits(i, flags));
        (text(&r[0]), text(&r[1]), items.map(|i| [text(&i[0]), text(&i[1])]).collect::<Vec<_>>())
    });
    all.filter(|r| !r.2.is_empty()).collect()
}

/// Duruma göre öne çıkan dört soru.
pub fn quick(flags: &[&str]) -> Vec<[&'static str; 2]> {
    let has = |f: &str| flags.contains(&f);
    let all = || rows("presets").iter().flat_map(|r| r[2].as_array().into_iter().flatten());
    let pick = |label: &'static Value| {
        let i = all().find(|i| i[0] == *label)?;
        let idle = text(label) == "Sunucu neden kasıyor?" && !has("running"); // kapalı sunucu için anlamsız
        let fine = i[2] == "stopped" && !has("errors") && !has("crash"); // kapalı ama sorunsuz
        (fits(i, flags) && !idle && !fine).then(|| [text(&i[0]), text(&i[1])])
    };
    rows("quick").iter().filter_map(pick).take(4).collect()
}

/// Çevrilecek bütün metinler (testler için).
#[doc(hidden)]
pub fn texts() -> Vec<String> {
    let mut out: Vec<&str> = Vec::new();
    for r in rows("presets") {
        out.push(text(&r[1]));
        out.extend(r[2].as_array().into_iter().flatten().flat_map(|i| [text(&i[0]), text(&i[1])]));
    }
    for r in rows("access") {
        out.push(text(&r[1]));
        out.extend(r[2].as_array().into_iter().flatten().map(|i| text(&i[1])));
    }
    out.extend(rows("tones").iter().chain(rows("lengths")).map(|r| text(&r[1])));
    let mut out: Vec<String> = out.into_iter().map(str::to_owned).collect();
    out.extend(skills::builtin().iter().map(|s| s.description.clone()));
    out
}

// ------------------------------------------------------------------ yanıt
/// Yanıtın parçası.
#[derive(Debug, Clone, PartialEq)]
pub enum Part {
    Text(String),
    Code(String),
    /// Kullanıcının Çalıştır düğmesiyle göndereceği komutlar.
    Commands(Vec<String>),
    /// Veri isteği.
    Get(Vec<(String, String)>),
    /// server.properties önerisi.
    Set(Vec<(String, String)>),
}

pub fn parts(reply: &str) -> Vec<Part> {
    static BLOCK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)```([\w-]*)[ \t]*\n(.*?)```").unwrap());
    let (mut out, mut at) = (Vec::new(), 0);
    let mut push = |p: Part| {
        let empty = match &p {
            Part::Text(s) | Part::Code(s) => s.trim().is_empty(),
            Part::Commands(c) => c.is_empty(),
            Part::Get(l) | Part::Set(l) => l.is_empty(),
        };
        if !empty {
            out.push(p);
        }
    };
    for c in BLOCK.captures_iter(reply) {
        let all = c.get(0).unwrap();
        push(Part::Text(reply[at..all.start()].trim_matches('\n').to_owned()));
        at = all.end();
        push(match c[1].to_lowercase().as_str() {
            "mc" | "mcfunction" | "minecraft" => {
                let lines = c[2].lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#'));
                Part::Commands(lines.map(|l| l.trim_start_matches('/').to_owned()).collect())
            }
            "esplora-get" => Part::Get(access::requests(all.as_str())),
            "esplora-set" => Part::Set(access::changes(all.as_str())),
            _ => Part::Code(c[2].trim_end().to_owned()),
        });
    }
    push(Part::Text(reply[at..].trim_matches('\n').to_owned()));
    out
}
