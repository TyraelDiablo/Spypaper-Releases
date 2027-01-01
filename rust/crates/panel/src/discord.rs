//! Discord sayfası. Webhook adresi bir paroladır; arayüze hiç verilmez, yalnızca kayıtlı olup olmadığı söylenir.
use crate::call::{writable, Args, Res};
use crate::slot::Slot;
use crate::Panel;
use serde_json::{json, Value};
use spypaper_core::discord::EVENTS;
use std::sync::Arc;

pub fn load(slot: &Slot) -> Value {
    let (d, lang) = (&slot.app.discord, slot.app.lang());
    let last = d.last();
    json!({
        "enabled": d.enabled(),
        "has_url": d.has_url(),
        "events": EVENTS.iter().zip(d.events()).map(|(e, on)| json!([e.0, e.1, on])).collect::<Vec<_>>(),
        "sent": last.sent.map(|t| t.format("%H:%M:%S").to_string()),
        "error": last.error.map(|e| lang.text(&e)),
    })
}

pub fn save(slot: &Slot, a: &Args) -> Res {
    writable(slot.app.profile())?;
    let url = Some(a.text("url")).filter(|u| !u.is_empty());
    slot.app.discord.save(a.flag("enabled"), &a.0["events"], url)?;
    Ok(load(slot))
}

/// Deneme mesajı gönderir; adres verilmezse kayıtlı olana.
pub fn test(p: &Panel, slot: &Arc<Slot>, a: &Args) -> Value {
    let (slot, url) = (slot.clone(), a.text("url").to_owned());
    p.job(move |_, _| {
        slot.app.discord.test(&url)?;
        Ok(Value::Null)
    })
}
