//! Esplora raporu (core/report.py): bir dönemin kısa özeti (performans, oyuncular, sicil, yedekler, disk). Zamanlanmış
//! görev olarak çalışır; `<sunucu>/.spypaper/reports/` içine yazılır, açıksa Discord'a da gider. Yapay zeka kullanmaz:
//! sayılar Spypaper'ın kendi kayıtlarından çıkar.
use crate::error::{Error, Result, Text};
use crate::logwatch::{Kind, LogEvent};
use crate::perfhist::{summary, worst_moments, Values};
use crate::util::{read_text, write_atomic};
use crate::App;
use chrono::{DateTime, Duration, Local, NaiveDateTime};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

const KEEP: usize = 60;

/// Panelin dilinde hazır metin. Satırın başındaki `[[ad]] ` panelde ikon olur.
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub title: String,
    pub lines: Vec<String>,
}

fn size(bytes: f64) -> String {
    if bytes < 1_073_741_824.0 {
        format!("{:.0} MB", bytes / 1_048_576.0)
    } else {
        format!("{:.1} GB", bytes / 1_073_741_824.0)
    }
}

/// "4G", "4096M" -> MB
fn ram_mb(v: &str) -> Option<f64> {
    let v = v.trim().to_uppercase();
    match v.strip_suffix('G') {
        Some(g) => g.parse::<f64>().ok().map(|g| g * 1024.0),
        None => v.strip_suffix('M').unwrap_or(&v).parse().ok(),
    }
}

/// Klasörün bulunduğu diskteki boş yer; okunamazsa `None`.
fn free(path: &Path) -> Option<u64> {
    let path = fs::canonicalize(path).ok()?;
    let path = PathBuf::from(path.to_string_lossy().trim_start_matches(r"\\?\").to_owned());
    let disks = sysinfo::Disks::new_with_refreshed_list();
    let here = disks.list().iter().filter(|d| path.starts_with(d.mount_point()));
    here.max_by_key(|d| d.mount_point().as_os_str().len()).map(sysinfo::Disk::available_space)
}

pub fn build(app: &App, hours: i64, now: NaiveDateTime) -> Report {
    let since = now - Duration::hours(hours);
    let lang = app.lang();
    let t = |x: Text| lang.text(&x);
    let when = |at: NaiveDateTime| at.format("%d.%m %H:%M").to_string();
    let (mut lines, mut warn): (Vec<String>, Vec<Text>) = Default::default();
    let mut line = |icon: &str, x: Text| lines.push(format!("[[{icon}]] {}", t(x)));

    let samples = app.perf_history.load(hours, now);
    if let Some((min, avg, _)) = summary(&samples, |v| v.tps) {
        let x = Text::new("TPS: ortalama {avg}, en düşük {min}");
        line("trending-up", x.with("avg", format!("{avg:.1}")).with("min", format!("{min:.1}")));
        if avg < 18.0 {
            warn.push(Text::new("Ortalama TPS düşük; sunucu zorlanıyor."));
        }
    } else {
        line("trending-up", Text::new("Bu dönemde performans kaydı yok (sunucu kapalıydı)."));
    }
    let moment = |(at, v): (NaiveDateTime, Values)| {
        let tps = v.tps.filter(|t| *t < 15.0)?;
        let n = v.players.map_or("?".to_owned(), |n| format!("{n:.0}"));
        let x = Text::new("{time}: TPS {tps} ({n} oyuncu)").with("time", when(at));
        Some(format!("   • {}", t(x.with("tps", format!("{tps:.1}")).with("n", n))))
    };
    lines.extend(worst_moments(&samples, 3).into_iter().filter_map(moment));
    let mut line = |icon: &str, x: Text| lines.push(format!("[[{icon}]] {}", t(x)));
    if let Some((_, avg, max)) = summary(&samples, |v| v.ram_mb) {
        let x = Text::new("RAM: ortalama {avg}, en yüksek {max}");
        line("cpu", x.with("avg", size(avg * 1_048_576.0)).with("max", size(max * 1_048_576.0)));
        if ram_mb(&app.profile().text("ram_max")).is_some_and(|limit| max > limit * 0.9) {
            warn.push(Text::new("RAM sınıra yaklaştı; bellek artırmayı düşün."));
        }
    }

    let events: Vec<LogEvent> = {
        let mut logs = app.logs.lock().unwrap();
        logs.since(since.date()).into_iter().filter(|e| e.time >= since).collect()
    };
    let joins: Vec<&LogEvent> = events.iter().filter(|e| e.kind == Kind::Join).collect();
    let players: BTreeSet<&str> = joins.iter().map(|e| &*e.player).filter(|p| !app.bots.is_bot(p)).collect();
    let deaths = events.iter().filter(|e| e.kind == Kind::Death).count();
    let x = Text::new("{n} farklı oyuncu, {j} giriş, {d} ölüm");
    line("users", x.with("n", players.len()).with("j", joins.len()).with("d", deaths));
    if let Some((_, _, max)) = summary(&samples, |v| v.players) {
        lines.push(format!("   • {}", t(Text::new("En kalabalık an: {n} oyuncu").with("n", format!("{max:.0}")))));
    }
    let crashes = fs::read_dir(app.profile().path().join("crash-reports")).into_iter().flatten().flatten();
    let recent = |e: &fs::DirEntry| {
        let time = e.metadata().and_then(|m| m.modified());
        time.is_ok_and(|t| DateTime::<Local>::from(t).naive_local() >= since)
    };
    let crashes = crashes.filter(recent).count();
    if crashes > 0 {
        warn.push(Text::new("{n} çökme raporu oluştu.").with("n", crashes));
    }

    let mut line = |icon: &str, x: Text| lines.push(format!("[[{icon}]] {}", t(x)));
    let from = since.format("%Y-%m-%dT%H:%M:%S").to_string();
    let records = app.sanctions.entries();
    let records = records.iter().filter(|r| r["at"].as_str().unwrap_or("") >= from.as_str()).count();
    if records > 0 {
        line("scale", Text::new("Sicil: {n} yeni kayıt").with("n", records));
    }
    if let Some(last) = app.backups().list().iter().map(|b| DateTime::<Local>::from(b.modified).naive_local()).max() {
        line("save", Text::new("Son yedek: {time}").with("time", when(last)));
        if now - last > Duration::days(2) {
            warn.push(Text::new("İki günden uzun süredir yedek alınmadı."));
        }
    } else {
        warn.push(Text::new("Hiç dünya yedeği yok."));
    }
    if let Some(free) = free(&app.profile().path()) {
        line("hard-drive", Text::new("Boş disk: {size}").with("size", size(free as f64)));
        if free < 5 << 30 {
            warn.push(Text::new("Diskte 5 GB'tan az yer kaldı."));
        }
    }
    lines.push(String::new());
    if warn.is_empty() {
        lines.push(format!("[[circle-check]] {}", lang.t("Her şey yolunda görünüyor.")));
    } else {
        lines.push(format!("[[triangle-alert]] {}", lang.t("Dikkat:")));
        lines.extend(warn.into_iter().map(|w| format!("   • {}", t(w))));
    }
    let title = Text::new("Esplora raporu · {name} · {start} – {end}").with("name", app.profile().name());
    Report { title: t(title.with("start", when(since)).with("end", when(now))), lines }
}

impl Report {
    /// Dosya, Discord ve yapay zeka için: ikon işaretleri olmadan.
    pub fn plain(&self) -> String {
        let one = |l: &String| match l.strip_prefix("[[").and_then(|r| r.split_once("]] ")) {
            Some((_, rest)) => rest.to_owned(),
            None => l.clone(),
        };
        self.lines.iter().map(one).collect::<Vec<_>>().join("\n")
    }
}

fn folder(server: &Path) -> PathBuf {
    server.join(".spypaper").join("reports")
}

/// Kayıtlı raporlar, eskiden yeniye.
fn files(server: &Path) -> Vec<PathBuf> {
    let all = fs::read_dir(folder(server)).into_iter().flatten().flatten().map(|e| e.path());
    let mut all: Vec<PathBuf> = all.filter(|p| p.extension().is_some_and(|x| x == "txt")).collect();
    all.sort();
    all
}

pub fn save(server: &Path, r: &Report, now: NaiveDateTime) -> Result<()> {
    let io = |e: std::io::Error| Error::new("Kaydedilemedi: {e}").with("e", e);
    let file = folder(server).join(now.format("%Y%m%d_%H%M.txt").to_string());
    fs::create_dir_all(folder(server)).map_err(io)?;
    write_atomic(&file, format!("{}\n\n{}\n", r.title, r.plain()).as_bytes()).map_err(io)?;
    let v = json!({"title": r.title, "lines": r.lines});
    write_atomic(&file.with_extension("json"), v.to_string().as_bytes()).map_err(io)?;
    let all = files(server);
    for old in &all[..all.len().saturating_sub(KEEP)] {
        let _ = fs::remove_file(old);
        let _ = fs::remove_file(old.with_extension("json"));
    }
    Ok(())
}

pub fn latest(server: &Path) -> Option<Report> {
    let file = files(server).pop()?;
    let rich = || {
        let v: Value = serde_json::from_str(&read_text(&file.with_extension("json")).ok()?).ok()?;
        let lines = v["lines"].as_array()?.iter().filter_map(|l| l.as_str().map(str::to_owned)).collect();
        Some(Report { title: v["title"].as_str()?.to_owned(), lines })
    };
    rich().or_else(|| {
        let text = read_text(&file).ok()?;
        let mut lines = text.trim_end().lines().map(str::to_owned);
        Some(Report { title: lines.next()?, lines: lines.skip(1).collect() })
    })
}
