//! Gösterge panelinin sayıları ve grafikleri (ui/pages/dashboard.py'nin hesap kısmı). Renk ve biçim arayüzdedir.
use crate::slot::Slot;
use crate::Inner;
use chrono::{DateTime, Datelike, Duration, Local, NaiveDateTime, NaiveTime};
use serde_json::{json, Value};
use spypaper_core::logwatch::{self, Kind, LogEvent};
use spypaper_core::perfhist::{self, Values};
use spypaper_core::App;

const FEED: usize = 60;

fn hours(t: NaiveTime) -> f64 {
    (t - NaiveTime::MIN).num_seconds() as f64 / 3600.0
}

/// Açık kalan oturumlar nereye kadar sayılır: sunucu kapalıysa log'un son satırına kadar.
fn sessions_end(running: bool, now: NaiveDateTime, todays: &[&LogEvent]) -> NaiveDateTime {
    todays.last().filter(|_| !running).map_or(now, |e| e.time)
}

pub fn event_text(p: &Inner, app: &App, e: &LogEvent) -> String {
    let translate = p.settings.get("translate_logs").as_bool().unwrap_or(true);
    if translate && !matches!(e.kind, Kind::Chat | Kind::Cmd) {
        let msg = e.raw.split_once("]: ").map_or(e.text.as_str(), |(_, m)| m);
        let out = app.translator.message(msg);
        if out != msg {
            return out;
        }
    }
    match e.kind {
        Kind::Chat => format!("<{}> {}", e.player, e.text),
        Kind::Cmd => format!("{}: {}", e.player, e.text),
        Kind::Adv => {
            p.lang.get().tf("{player} başarım: {adv}", &[("player", e.player.as_str()), ("adv", e.text.as_str())])
        }
        _ => e.text.clone(),
    }
}

pub fn today(p: &Inner, slot: &Slot) -> Value {
    let now = Local::now().naive_local();
    let day = now.date();
    let app = &slot.app;
    let events = {
        let mut w = app.logs.lock().unwrap();
        w.poll();
        w.events.clone()
    };
    let todays: Vec<&LogEvent> = events.iter().filter(|e| e.time.date() == day).collect();
    let count = |k: Kind| todays.iter().filter(|e| e.kind == k).count();
    // log değil sunucunun kendisi belirler: öldürülen ya da çöken sunucu log'a kapanış yazmaz
    let running = app.server.is_running();
    let (timeline, mut online) = logwatch::online_timeline(&events);
    if !running {
        online.clear();
    }

    // bugün 00:00'dan şimdiye, saat cinsinden
    let before = timeline.iter().take_while(|(t, _)| t.date() < day).last().map_or(0, |(_, n)| *n);
    let mut points = vec![(0.0, before)];
    points.extend(timeline.iter().filter(|(t, _)| t.date() == day).map(|(t, n)| (hours(t.time()), *n)));
    points.push((hours(now.time()), online.len()));
    let peak = points.iter().map(|(_, n)| *n).max();

    let joined: std::collections::HashSet<&str> =
        todays.iter().filter(|e| e.kind == Kind::Join).map(|e| e.player.as_str()).collect();
    // sürecin kendi başlangıcı; okunamazsa log'daki açılış
    let started = || events.iter().rev().find(|e| e.kind == Kind::Start).map(|e| e.time);
    let process = || app.metrics.lock().unwrap().sample(app.server.pid()?);
    let up =
        running.then(|| process().map(|u| DateTime::<Local>::from(u.started).naive_local()).or_else(started)).flatten();

    let shown =
        [Kind::Join, Kind::Leave, Kind::Chat, Kind::Death, Kind::Adv, Kind::Cmd, Kind::Start, Kind::Stop, Kind::Error];
    let feed: Vec<Value> = events
        .iter()
        .rev()
        .filter(|e| shown.contains(&e.kind))
        .take(FEED)
        .map(|e| json!([e.time.format("%H:%M").to_string(), e.kind.as_str(), e.kind.label(), event_text(p, app, e)]))
        .collect();

    let until = sessions_end(running, now, &todays);
    let own: Vec<LogEvent> = todays.iter().map(|e| (*e).clone()).collect();
    let mut top: Vec<(String, f64)> = logwatch::sessions(&own, until).into_iter().collect();
    top.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    top.truncate(5);

    let clock = |t: NaiveDateTime| t.format("%H:%M").to_string();
    json!({
        "online": online.len(),
        "peak": peak,
        "players": joined.len(),
        "joins": count(Kind::Join),
        "deaths": count(Kind::Death),
        "chat": count(Kind::Chat),
        "commands": count(Kind::Cmd),
        "lags": count(Kind::Lag),
        "last_lag": todays.iter().rev().find(|e| e.kind == Kind::Lag).map(|e| clock(e.time)),
        "up_seconds": up.map(|t| (now - t).num_seconds().max(0)),
        "up_since": up.map(clock),
        "timeline": points,
        "hourly": logwatch::hourly_counts(&events, day),
        "feed": feed,
        "top": top,
    })
}

/// Son 7 gün; arşivleri okuduğu için ayrı ve seyrek istenir.
pub fn week(slot: &Slot) -> Value {
    let days = slot.app.logs.lock().unwrap().daily_history(7, Local::now().date_naive());
    let show = |d: &logwatch::Day| {
        json!({"date": d.date.format("%d.%m").to_string(), "weekday": d.date.weekday().num_days_from_monday(),
               "players": d.players, "joins": d.joins, "deaths": d.deaths})
    };
    days.iter().map(show).collect()
}

pub fn usage(slot: &Slot) -> Value {
    let gb = |b: u64| b as f64 / 1_073_741_824.0;
    let u = slot.usage.lock().unwrap();
    json!({
        "points": u.iter().map(|x| json!([x.at, gb(x.ram_bytes)])).collect::<Vec<_>>(),
        "ram": u.back().map(|x| gb(x.ram_bytes)),
        "cpu": u.back().map(|x| x.cpu),
    })
}

/// `key`: tps, mspt, ram (GB), cpu (%), players. Nokta: [aralığın başından dakika, değer].
pub fn perf(slot: &Slot, span: i64, key: &str) -> Value {
    let span = span.clamp(1, 24 * 7);
    let now = Local::now().naive_local();
    let start = now - Duration::hours(span);
    let (perf, pick): (_, fn(&Values) -> Option<f64>) = (
        &slot.app.perf,
        match key {
            "mspt" => |v| v.mspt,
            "ram" => |v| v.ram_mb.map(|m| m / 1024.0),
            "cpu" => |v| v.cpu,
            "players" => |v| v.players,
            _ => |v| v.tps,
        },
    );
    // son 1 saatin TPS/MSPT'si 15 saniyelik canlı ölçümden, gerisi dakikalık geçmişten
    let raw: Vec<(NaiveDateTime, Values)> = if span == 1 && matches!(key, "tps" | "mspt") {
        let all = perf.samples().into_iter().filter(|s| s.time >= start);
        all.map(|s| (s.time, Values { tps: s.tps, mspt: s.mspt, ..Values::default() })).collect()
    } else {
        slot.app.perf_history.load(span, now)
    };
    let values: Vec<(f64, f64)> =
        raw.iter().filter_map(|(t, v)| Some(((*t - start).num_seconds() as f64 / 60.0, pick(v)?))).collect();
    let bucket = (values.len() / 360).max(1); // uzun aralık ortalama alınarak seyreltilir
    let mean = |c: &[(f64, f64)]| (c[c.len() / 2].0, c.iter().map(|x| x.1).sum::<f64>() / c.len() as f64);
    let last = perf.latest();
    json!({
        "status": perf.status().label(),
        "enabled": perf.enabled(),
        "tps": last.and_then(|s| s.tps),
        "mspt": last.and_then(|s| s.mspt),
        "start": start.and_local_timezone(Local).earliest().map(|t| t.timestamp_millis()),
        "minutes": span * 60,
        "points": values.chunks(bucket).map(mean).collect::<Vec<_>>(),
        "summary": perfhist::summary(&raw, pick),
    })
}
