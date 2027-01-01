//! Günlük sayfası: latest.log'un ve eski günlüklerin olayları.
use crate::call::{fail, Args, Res};
use crate::dashboard::event_text;
use crate::slot::Slot;
use crate::Inner;
use serde_json::{json, Value};
use spypaper_core::error::Error;
use spypaper_core::logwatch::{parse_file, Kind, LogEvent};

/// Bir istekte gönderilen en çok olay (en yeniler).
const MAX: usize = 10_000;

pub fn files(slot: &Slot) -> Value {
    let all = slot.app.logs.lock().unwrap().archives();
    all.iter().filter_map(|(p, d)| Some(json!([p.file_name()?.to_str()?, d.format("%d.%m.%Y").to_string()]))).collect()
}

/// `file` boşsa canlı günlük: `gen` ve `after` verilirse yalnızca yeni olaylar döner.
pub fn events(p: &Inner, slot: &Slot, a: &Args) -> Res {
    let app = &slot.app;
    // sıradan satırlar (info) gürültüdür; onlar için Canlı Konsol var
    let rows = |ev: &[LogEvent]| -> Vec<Value> {
        let shown: Vec<&LogEvent> = ev.iter().filter(|e| e.kind != Kind::Info).collect();
        shown[shown.len().saturating_sub(MAX)..]
            .iter()
            .map(|e| {
                let time = e.time.format("%H:%M:%S").to_string();
                json!([time, e.kind.as_str(), e.player, event_text(p, app, e), e.raw])
            })
            .collect()
    };
    let name = a.text("file");
    if name.is_empty() {
        let (generation, total, new) = {
            let mut w = app.logs.lock().unwrap();
            w.poll();
            let same = a.0["gen"].as_u64() == Some(u64::from(w.generation));
            let after = if same { (a.int("after").max(0) as usize).min(w.events.len()) } else { 0 };
            (w.generation, w.events.len(), w.events[after..].to_vec())
        };
        return Ok(json!({"gen": generation, "total": total, "events": rows(&new)}));
    }
    // yalnızca listedeki dosyalar açılır, yol kabul edilmez
    let all = app.logs.lock().unwrap().archives();
    let Some((path, _)) = all.iter().find(|(p, _)| p.file_name().is_some_and(|n| n == name)) else {
        return fail("Dosya bulunamadı.");
    };
    let ev = parse_file(path).map_err(|e| Error::new("Dosya okunamadı: {e}").with("e", e))?;
    Ok(json!({"gen": null, "total": ev.len(), "events": rows(&ev)}))
}
