//! Zamanlanmış Görevler sayfası. Görevleri çekirdek yürütür; burada listelenir, denetlenip kaydedilir.
use crate::call::{fail, writable, Args, Res};
use crate::slot::Slot;
use chrono::NaiveDateTime;
use serde_json::{json, Value};
use spypaper_core::error::{Error, Text};
use spypaper_core::safemode;
use spypaper_core::scheduler::{local_now, presets, Action, Task};

const MAX_COMMANDS: usize = 20_000;

/// "Bugün 04:00", "Yarın 04:00" ya da "31.12 04:00"
fn when(slot: &Slot, t: NaiveDateTime, now: NaiveDateTime) -> String {
    let time = t.format("%H:%M");
    let text = match (t.date() - now.date()).num_days() {
        0 => "Bugün {time}",
        1 => "Yarın {time}",
        _ => return t.format("%d.%m %H:%M").to_string(),
    };
    slot.app.lang().text(&Text::new(text).with("time", time))
}

pub fn list(slot: &Slot) -> Value {
    let (sch, lang, now) = (&slot.app.scheduler, slot.app.lang(), local_now());
    let row = |t: &Task| {
        let result = sch.result(&t.id);
        let last = match &result {
            Some((at, s)) => format!("{} · {}", when(slot, *at, now), lang.text(s)),
            None => NaiveDateTime::parse_from_str(&t.last_run, "%Y-%m-%dT%H:%M:%S")
                .map_or_else(|_| lang.t("Henüz çalışmadı"), |at| when(slot, at, now)),
        };
        let next = t.next_run(now).map(|n| when(slot, n, now));
        json!({"task": t.to_value(), "title": sch.title(t), "next": next, "last": last})
    };
    // rapor, Esplora sayfasıyla birlikte gelecek
    let presets = presets().into_iter().filter(|(_, t)| t.action != Action::Report).map(|(name, mut t)| {
        t.message = lang.t(&t.message);
        json!([name, t.to_value()])
    });
    json!({
        "tasks": sch.tasks().iter().map(row).collect::<Vec<_>>(),
        "presets": presets.collect::<Vec<_>>(),
        "blank": Task::new(Action::Restart).to_value(),
        "actions": Action::ALL.iter().map(|(_, key, label)| json!([key, label])).collect::<Vec<_>>(),
    })
}

fn find(slot: &Slot, a: &Args) -> Res<Task> {
    let t = slot.app.scheduler.tasks().into_iter().find(|t| t.id == a.text("id"));
    t.ok_or_else(|| Error::new("Görev bulunamadı.").into())
}

/// Kaydeder ve yeni listeyi döndürür. Tehlikeli komut varsa önce sorulur: `{"risky": [komutlar]}`
pub fn save(slot: &Slot, a: &Args) -> Res {
    writable(slot.app.profile())?;
    let every = a.0["task"]["every"].as_i64().unwrap_or(0);
    let mut t = Task::from_value(&a.0["task"]);
    if !t.interval && t.days.is_empty() {
        return fail("En az bir gün seç.");
    }
    if t.interval && every < 5 {
        return fail("Aralık en az 5 dakika olmalı.");
    }
    if t.interval && every > 24 * 60 {
        return fail("Aralık en fazla 24 saat olabilir. Daha seyrek görevler için 'Belirli günlerde ve saatte' seç.");
    }
    if t.action == Action::Announce && t.message.trim().is_empty() {
        return fail("Duyuru için bir mesaj yaz.");
    }
    if t.action == Action::Command {
        if t.command.trim().is_empty() {
            return fail("En az bir komut yaz.");
        }
        if t.command.len() > MAX_COMMANDS {
            return fail("Dosya çok büyük.");
        }
        let risky: Vec<&str> = t.command.lines().map(str::trim).filter(|c| safemode::is_dangerous(c)).collect();
        if !risky.is_empty() && !a.flag("confirmed") {
            return Ok(json!({"risky": risky}));
        }
    }
    // pencere açıkken görev çalışmış olabilir
    if let Some(old) = slot.app.scheduler.tasks().into_iter().find(|o| o.id == t.id) {
        t.last_run = old.last_run;
    }
    slot.app.scheduler.upsert(t)?;
    Ok(list(slot))
}

pub fn toggle(slot: &Slot, a: &Args) -> Res {
    writable(slot.app.profile())?;
    let mut t = find(slot, a)?;
    t.enabled = a.flag("on");
    slot.app.scheduler.upsert(t)?;
    Ok(list(slot))
}

pub fn remove(slot: &Slot, a: &Args) -> Res {
    writable(slot.app.profile())?;
    slot.app.scheduler.remove(&find(slot, a)?.id)?;
    Ok(list(slot))
}

/// Görevi şimdi çalıştırır: `{"status": metin, "list": …}`
pub fn run(slot: &Slot, a: &Args) -> Res {
    writable(slot.app.profile())?;
    let status = slot.app.scheduler.run(&find(slot, a)?, local_now());
    Ok(json!({"status": slot.app.lang().text(&status), "list": list(slot)}))
}
