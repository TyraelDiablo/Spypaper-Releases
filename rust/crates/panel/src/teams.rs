//! Takımlar sayfası.
use crate::call::{fail, run_commands, writable, Args, Res};
use crate::slot::Slot;
use serde_json::{json, Value};
use spypaper_core::error::Error;
use spypaper_core::teams::{self, Options, COLLISION, COLORS, VISIBILITY};

pub fn list(slot: &Slot) -> Value {
    let mut players: Vec<String> = slot.app.players().names().into_values().collect();
    players.sort_by_key(|n| n.to_lowercase());
    players.dedup();
    json!({
        "teams": teams::read(&slot.app.profile().path()),
        "players": players,
        "colors": COLORS,
        "visibility": VISIBILITY,
        "collision": COLLISION,
    })
}

/// `do`: add | modify | empty | remove | join | leave. Yanıt `run_commands`ınkidir.
pub fn act(slot: &Slot, a: &Args) -> Res {
    writable(slot.app.profile())?;
    let (team, player) = (a.text("team"), a.text("player"));
    let commands = match a.text("do") {
        "add" => {
            let all = teams::read(&slot.app.profile().path());
            if all.iter().any(|t| t.name.eq_ignore_ascii_case(team)) {
                return Err(Error::new("'{name}' adında bir takım zaten var.").with("name", team).into());
            }
            vec![teams::add(team)?]
        }
        "modify" => {
            let options = |k: &str| serde_json::from_value::<Options>(a.0[k].clone());
            let (Ok(old), Ok(new)) = (options("old"), options("new")) else { return fail("Geçersiz değer.") };
            teams::modify(team, &old, &new)?
        }
        "empty" => vec![teams::empty(team)?],
        "remove" => vec![teams::remove(team)?],
        "join" => vec![teams::join(team, player)?],
        "leave" => vec![teams::leave(player)?],
        _ => return fail("Bilinmeyen istek."),
    };
    let r = run_commands(slot, &commands, a.flag("confirmed"))?;
    if r["sent"] == true {
        slot.app.server.send("save-all")?; // takımlar dosyaya dünya kaydedilince yazılır
    }
    Ok(r)
}
