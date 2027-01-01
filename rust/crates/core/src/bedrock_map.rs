//! Bedrock dünyasının haritası (core/bedrock_map.py): dünyanın kopyası Chunker (The Hive, MIT) ile Java biçimine
//! çevrilir, BlueMap'in bağımsız sürümü (MIT) çizer ve kendi web sunucusuyla gösterir. Araçlar programa gömülmez;
//! ilk kullanımda GitHub'daki resmî sürümlerinden `<sunucu>/.spypaper/bedrock_map/tools` klasörüne indirilir.
use crate::backup::SavePause;
use crate::bedrock::level_name;
use crate::bluemap::{conf_value, set_value};
use crate::error::{Error, Result};
use crate::net::{Check, Net};
use crate::structures::{self, Found};
use crate::util::{no_window, read_text, write_atomic};
use crate::{i18n::Translator, ServerProcess};
use regex::Regex;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, LazyLock, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Chunker'ın en yeni 1.21.x Java biçimi.
const FORMAT: &str = "JAVA_1_21";
pub const JAVA: u32 = 21;
/// Java sunucularındaki BlueMap'in portundan (8100) ayrı: iki harita aynı anda açık olabilir.
const PORT: u16 = 8105;
/// (GitHub deposu, dosya adının başı, sonu)
const TOOLS: [(&str, &str, &str); 2] =
    [("HiveGamesOSS/Chunker", "chunker-cli", ".jar"), ("BlueMap-Minecraft/BlueMap", "bluemap-", "-cli.jar")];
/// Oyuncudan bu kadar bloktan uzak yapılar alınmaz: keşfedilmemiş yerler ele verilmesin.
const NEAR: i64 = 192;

/// Yapı grubu -> Bedrock'un `locate structure` adları (harita yalnızca Overworld'ü çizer).
const LOCATE: [(&str, &[&str]); 12] = [
    ("village", &["village"]),
    ("outpost", &["pillager_outpost"]),
    ("mansion", &["mansion"]),
    ("stronghold", &["stronghold"]),
    ("ancient_city", &["ancient_city"]),
    ("trial", &["trial_chambers"]),
    ("monument", &["monument"]),
    ("temple", &["temple"]),
    ("ruins", &["ruins", "shipwreck", "buried_treasure", "trail_ruins"]),
    ("mineshaft", &["mineshaft"]),
    ("portal", &["ruined_portal"]),
    ("camp", &["abandoned_camp"]),
];

type Log<'a> = &'a mut dyn FnMut(&str);

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Status {
    pub tools: bool,
    pub accepted: bool,
    /// Son çizimin zamanı (Unix saniyesi).
    pub drawn: Option<u64>,
    pub port: u16,
}

fn fail(e: impl std::fmt::Display) -> Error {
    Error::new("İşlem başarısız: {e}").with("e", e)
}

fn base(server: &Path) -> PathBuf {
    server.join(".spypaper").join("bedrock_map")
}

fn config(server: &Path) -> PathBuf {
    base(server).join("bluemap").join("config")
}

fn fits(t: &(&str, &str, &str), name: &str) -> bool {
    let n = name.to_lowercase();
    n.starts_with(t.1) && n.ends_with(t.2)
}

fn tool(server: &Path, i: usize) -> Option<PathBuf> {
    let all = fs::read_dir(base(server).join("tools")).into_iter().flatten().flatten();
    all.filter(|e| fits(&TOOLS[i], &e.file_name().to_string_lossy())).map(|e| e.path()).max()
}

pub fn status(server: &Path) -> Status {
    let value = |file: &str, key: &str| conf_value(&read_text(&config(server).join(file)).ok()?, key);
    let last: Value =
        read_text(&base(server).join("last.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    Status {
        tools: (0..2).all(|i| tool(server, i).is_some()),
        accepted: value("core.conf", "accept-download").as_deref() == Some("true"),
        drawn: last["time"].as_f64().map(|t| t as u64),
        port: value("webserver.conf", "port").and_then(|p| p.parse().ok()).unwrap_or(PORT),
    }
}

/// Eksik araçları indirir.
pub fn install_tools(net: &Net, server: &Path, progress: &mut dyn FnMut(u64, u64) -> bool) -> Result<()> {
    let dir = base(server).join("tools");
    fs::create_dir_all(&dir).map_err(fail)?;
    for (i, t) in TOOLS.iter().enumerate() {
        if tool(server, i).is_some() {
            continue;
        }
        let v = net.json(&format!("https://api.github.com/repos/{}/releases/latest", t.0))?;
        let asset = v["assets"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|a| a["name"].as_str().is_some_and(|n| fits(t, n) && !n.contains(['/', '\\'])));
        let missing = || Error::new("{repo} sürümünde uygun dosya bulunamadı.").with("repo", t.0);
        let asset = asset.ok_or_else(missing)?;
        let url = asset["browser_download_url"].as_str().filter(|u| u.starts_with("https://")).ok_or_else(missing)?;
        let sum = asset["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).unwrap_or("");
        net.download(url, &dir.join(asset["name"].as_str().unwrap_or("")), &Check::sha256(sum), progress)?;
    }
    Ok(())
}

/// Aracı çalıştırır, çıktısını `log`a verir. Başarısızsa son satırlarını gösteren hata.
fn run(java: &Path, args: &[&str], jar: &Path, tail: &[&str], dir: &Path, log: Log) -> Result<()> {
    let mut cmd = Command::new(java);
    cmd.args(args)
        .arg("-jar")
        .arg(jar)
        .args(tail)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = no_window(&mut cmd).spawn().map_err(fail)?;
    let (out, err) = (child.stdout.take(), child.stderr.take());
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    let pump = |r: Box<dyn std::io::Read + Send>, tx: std::sync::mpsc::Sender<String>| {
        thread::spawn(move || {
            for l in BufReader::new(r).split(b'\n').map_while(std::io::Result::ok) {
                let _ = tx.send(String::from_utf8_lossy(&l).trim_end().to_owned());
            }
        })
    };
    if let (Some(o), Some(e)) = (out, err) {
        pump(Box::new(o), tx.clone());
        pump(Box::new(e), tx);
    }
    let mut last: VecDeque<String> = VecDeque::new();
    for l in rx.iter().filter(|l| !l.is_empty()) {
        log(&l);
        last.push_back(l);
        if last.len() > 8 {
            last.pop_front();
        }
    }
    if child.wait().map_err(fail)?.success() {
        return Ok(());
    }
    let tool = jar.file_name().unwrap_or_default().to_string_lossy().into_owned();
    Err(Error::new("{tool} hata verdi:\n{tail}").with("tool", tool).with("tail", last.make_contiguous().join("\n")))
}

fn needed(server: &Path, i: usize) -> Result<PathBuf> {
    tool(server, i).ok_or_else(|| Error::new("Harita araçları kurulu değil."))
}

/// BlueMap'in ayarları yoksa oluşturtur, çevrilen dünyaya yönlendirir. `accept`: doku indirme izni de verilir.
pub fn prepare(server: &Path, java: &Path, accept: bool, log: Log) -> Result<()> {
    let (cfg, dir, jar) = (config(server), base(server).join("bluemap"), needed(server, 1)?);
    fs::create_dir_all(&dir).map_err(fail)?;
    if !cfg.join("core.conf").is_file() {
        // ilk çalıştırma ayarları üretip "accept-download" uyarısıyla çıkar
        let _ = run(java, &[], &jar, &["-c", &cfg.to_string_lossy()], &dir, log);
    }
    if !cfg.join("core.conf").is_file() {
        return Err(Error::new("BlueMap ayarları oluşturulamadı."));
    }
    if accept {
        set_value(&cfg.join("core.conf"), "accept-download", "true")?;
    }
    set_value(&cfg.join("webserver.conf"), "port", &PORT.to_string())?;
    let world = json!(base(server).join("java_world").to_string_lossy().replace('\\', "/")).to_string();
    for e in fs::read_dir(cfg.join("maps")).into_iter().flatten().flatten() {
        if e.path().extension().is_some_and(|x| x == "conf") {
            set_value(&e.path(), "world", &world)?;
        }
    }
    Ok(())
}

/// Dünyanın tutarlı kopyası: açık sunucuda yazma kısa süre durdurulur.
fn snapshot(server: &ServerProcess, to: &Path) -> Result<()> {
    let sp = server.profile().path();
    let from = sp.join("worlds").join(level_name(&sp)?);
    if !from.join("db").is_dir() {
        return Err(Error::new("Dünya bulunamadı."));
    }
    let _ = fs::remove_dir_all(to);
    fs::create_dir_all(to.join("db")).map_err(fail)?;
    let _pause = SavePause::begin(server);
    for e in fs::read_dir(from.join("db")).map_err(fail)? {
        let e = e.map_err(fail)?;
        if e.path().is_file() && e.file_name() != "LOCK" {
            fs::copy(e.path(), to.join("db").join(e.file_name())).map_err(fail)?;
        }
    }
    for f in ["level.dat", "levelname.txt"] {
        if from.join(f).is_file() {
            fs::copy(from.join(f), to.join(f)).map_err(fail)?;
        }
    }
    Ok(())
}

/// Kopya al, Java'ya çevir, işaretleri yaz, çiz. Dakikalar sürebilir.
pub fn draw(server: &ServerProcess, java: &Path, groups: Option<&[String]>, tr: &Translator, log: Log) -> Result<()> {
    let sp = server.profile().path();
    let (dir, chunker, bluemap) = (base(&sp), needed(&sp, 0)?, needed(&sp, 1)?);
    let (snap, new, world) = (dir.join("snapshot"), dir.join("java_world.new"), dir.join("java_world"));
    snapshot(server, &snap)?;
    let _ = fs::remove_dir_all(&new);
    let (from, to) = (snap.to_string_lossy(), new.to_string_lossy());
    let done = run(java, &["-Xmx2G"], &chunker, &["-i", &from, "-f", FORMAT, "-o", &to], &dir, log);
    let _ = fs::remove_dir_all(&snap);
    done?;
    let _ = fs::remove_dir_all(&world);
    fs::rename(&new, &world).map_err(fail)?;
    prepare(&sp, java, false, log)?;
    write_markers(&sp, groups, tr)?;
    run(java, &[], &bluemap, &["-c", &config(&sp).to_string_lossy(), "-r"], &dir.join("bluemap"), log)?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    write_atomic(&dir.join("last.json"), json!({"time": now}).to_string().as_bytes()).map_err(fail)
}

// ------------------------------------------------------------------ yapılar
fn store(server: &Path) -> PathBuf {
    server.join(".spypaper").join("bedrock_structures.json")
}

fn found(server: &Path) -> Vec<Found> {
    let v: Value = read_text(&store(server)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let n = |v: &Value, k: &str| v[k].as_i64();
    let item = |v: &Value| Some(Found { id: v["id"].as_str()?.into(), x: n(v, "x")?, y: n(v, "y")?, z: n(v, "z")? });
    v.as_object().into_iter().flatten().filter_map(|(_, v)| item(v)).collect()
}

/// `locate` yanıtı mı? Öyleyse konsolda gösterilmez.
pub(crate) fn is_answer(line: &str) -> bool {
    let l = line.to_lowercase();
    (position(line).is_some() && (l.contains("nearest") || l.contains("block"))) || failed(&l)
}

fn failed(lower: &str) -> bool {
    ["could not", "unable to", "invalid", "unknown", "syntax error", "not found"].iter().any(|w| lower.contains(w))
        || (lower.contains("no ") && lower.contains("found"))
}

fn position(line: &str) -> Option<(i64, i64, i64)> {
    // y: sayı, ~ ya da (y?)
    static POS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(-?\d+)\s*,\s*([^,]{1,8}?)\s*,\s*(-?\d+)").unwrap());
    let c = POS.captures(line)?;
    Some((c[1].parse().ok()?, c[2].trim().parse().unwrap_or(64), c[3].parse().ok()?))
}

fn near(line: &str) -> Option<(i64, i64, i64)> {
    static AWAY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\((\d+)\s*blocks?\s*away\)").unwrap());
    if failed(&line.to_lowercase()) || AWAY.captures(line).is_some_and(|c| c[1].parse().map_or(true, |d: i64| d > NEAR))
    {
        return None;
    }
    position(line)
}

/// Oyuncuların çevresindeki yapıları sorar ve saklar: Bedrock yapı yerlerini dünya dosyasına yazmaz. `answers`:
/// sunucunun `locate` yanıtları.
pub(crate) fn locate(
    server: &ServerProcess,
    players: &[String],
    groups: &[String],
    answers: &Receiver<String>,
) -> Result<()> {
    let sp = server.profile().path();
    let mut all = found(&sp);
    let wanted = LOCATE.iter().filter(|(g, _)| groups.iter().any(|x| x == g)).flat_map(|(_, ids)| *ids);
    let wanted: Vec<&str> = wanted.copied().collect();
    for p in players {
        let who = if p.contains(' ') { format!("\"{}\"", p.replace('"', "")) } else { p.clone() };
        for id in &wanted {
            while answers.try_recv().is_ok() {}
            if server.send(&format!("execute as {who} at @s run locate structure {id}")).is_err() {
                break;
            }
            let Ok(line) = answers.recv_timeout(Duration::from_millis(2500)) else { continue };
            let Some((x, y, z)) = near(&line) else { continue };
            if !all.iter().any(|f| f.id == *id && (f.x, f.z) == (x, z)) {
                all.push(Found { id: (*id).into(), x, y, z });
            }
            thread::sleep(Duration::from_millis(100));
        }
    }
    let map: serde_json::Map<String, Value> = all
        .iter()
        .map(|f| (format!("{}@{},{}", f.id, f.x, f.z), json!({"id": f.id, "x": f.x, "y": f.y, "z": f.z})))
        .collect();
    fs::create_dir_all(sp.join(".spypaper")).map_err(fail)?;
    write_atomic(&store(&sp), Value::Object(map).to_string().as_bytes()).map_err(fail)
}

fn write_markers(server: &Path, groups: Option<&[String]>, tr: &Translator) -> Result<()> {
    let (cfg, conf) = (config(server), config(server).join("maps").join("overworld.conf"));
    if !conf.is_file() {
        return Ok(());
    }
    let Some(groups) = groups else { return structures::write_markers(&conf, None, tr).map_err(fail) };
    let root = read_text(&cfg.join("webapp.conf")).ok().and_then(|t| conf_value(&t, "webroot"));
    let web = base(server).join("bluemap").join(root.unwrap_or_else(|| "web".into()));
    structures::write_icons(&web).map_err(fail)?;
    let mut all = found(server);
    all.retain(|f| groups.iter().any(|g| g == structures::kind(&f.id).0));
    all.sort();
    structures::write_markers(&conf, Some(&all), tr).map_err(fail)
}

// ------------------------------------------------------------------ web sunucusu
/// Çizilmiş haritayı yayınlayan BlueMap süreci. Spypaper'da aynı anda bir Bedrock haritası açık olur.
#[derive(Clone, Default)]
pub struct MapWeb(Arc<Mutex<Option<(PathBuf, Child)>>>);

impl MapWeb {
    pub fn start(&self, server: &Path, java: &Path) -> Result<()> {
        let mut now = self.0.lock().unwrap();
        if let Some((path, child)) = now.as_mut() {
            if path == server && matches!(child.try_wait(), Ok(None)) {
                return Ok(());
            }
        }
        kill(now.take());
        let jar = needed(server, 1)?;
        let mut cmd = Command::new(java);
        cmd.arg("-jar").arg(jar).arg("-c").arg(config(server)).arg("-w").current_dir(base(server).join("bluemap"));
        cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        *now = Some((server.to_owned(), no_window(&mut cmd).spawn().map_err(fail)?));
        Ok(())
    }

    pub fn stop(&self) {
        kill(self.0.lock().unwrap().take());
    }
}

fn kill(p: Option<(PathBuf, Child)>) {
    if let Some((_, mut c)) = p {
        let _ = c.kill();
        let _ = c.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locate_answers_are_understood() {
        let line = "[2027-01-01 INFO] The nearest minecraft:village is at block 120, (y?), -40 (35 blocks away)";
        assert!(is_answer(line) && near(line) == Some((120, 64, -40)));
        assert_eq!(near("nearest village is at block 120, 70, -40 (500 blocks away)"), None);
        let no = "[INFO] No valid structure found within a reasonable distance";
        assert!(is_answer(no) && near(no).is_none());
        assert!(!is_answer("[INFO] Player connected: Ali, xuid: 1"));
    }

    /// Java yerine, araçların yaptığını taklit eden bir betik: ayar üretir, dünyayı "çevirir", çizer.
    #[cfg(unix)]
    #[test]
    fn a_world_is_converted_marked_and_drawn() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let sp = d.path().join("s");
        let tools = base(&sp).join("tools");
        fs::create_dir_all(&tools).unwrap();
        fs::create_dir_all(sp.join("worlds/Dünya/db")).unwrap();
        fs::write(sp.join("worlds/Dünya/db/000001.ldb"), "x").unwrap();
        fs::write(sp.join("worlds/Dünya/level.dat"), "L").unwrap();
        fs::write(sp.join("server.properties"), "level-name=Dünya\n").unwrap();
        for t in ["chunker-cli-1.9.0.jar", "bluemap-5.9-cli.jar"] {
            fs::write(tools.join(t), "").unwrap();
        }
        let java = d.path().join("java");
        let script = r#"#!/bin/sh
case "$*" in
  *chunker*) while [ "$1" != "-i" ]; do shift; done; cat "$2/level.dat" "$2/db/000001.ldb"; mkdir -p "$6"; echo ok > "$6/level.dat" ;;
  *" -r"*) [ -f "../java_world/level.dat" ] || { echo "dünya yok" >&2; exit 3; }; echo çizildi ;;
  *) while [ "$1" != "-c" ]; do shift; done; mkdir -p "$2/maps"; printf 'accept-download: false\n' > "$2/core.conf"; echo 'port: 8100' > "$2/webserver.conf"
     echo 'webroot: "web"' > "$2/webapp.conf"; printf '# not\nworld: "world"\nname: "O"\n' > "$2/maps/overworld.conf"; exit 1 ;;
esac
"#;
        fs::write(&java, script).unwrap();
        fs::set_permissions(&java, fs::Permissions::from_mode(0o755)).unwrap();
        let p = crate::Settings::open(d.path().join("c.json")).unwrap().add_server(sp.to_str().unwrap(), "B").unwrap();
        let server = ServerProcess::new(p);
        prepare(&sp, &java, true, &mut |_| {}).unwrap();
        let found =
            json!({"a": {"id": "village", "x": 1, "y": 64, "z": 2}, "b": {"id": "mansion", "x": 5, "y": 64, "z": 6}});
        fs::write(store(&sp), found.to_string()).unwrap();
        let mut log = Vec::new();
        draw(&server, &java, Some(&["village".to_owned()]), &Translator::default(), &mut |l| log.push(l.to_owned()))
            .unwrap();
        assert_eq!(log, ["Lx", "çizildi"]);
        let s = status(&sp);
        assert!(s.tools && s.accepted && s.drawn.is_some() && s.port == PORT);
        let conf = read_text(&config(&sp).join("maps/overworld.conf")).unwrap();
        assert!(
            conf.contains(&format!("world: \"{}\"", base(&sp).join("java_world").display()))
                && conf.starts_with("# not\n")
        );
        assert!(conf.contains("village.svg") && !conf.contains("mansion") && conf.matches("marker-sets").count() == 1);
        assert!(
            base(&sp).join("bluemap/web/assets/spypaper/village.svg").is_file() && !base(&sp).join("snapshot").exists()
        );
        fs::remove_dir_all(sp.join("worlds")).unwrap();
        assert!(draw(&server, &java, None, &Translator::default(), &mut |_| {}).is_err());
    }
}
