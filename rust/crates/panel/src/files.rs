//! Yapılandırma ve Dosyalar sayfaları.
use crate::call::{fail, writable, Args, Res};
use crate::slot::Slot;
use serde_json::{json, Value};
use spypaper_core::configs::{self, Kind, Problem, MAX_SIZE};
use spypaper_core::error::Error;
use spypaper_core::explorer::{self, Editor};
use spypaper_core::{Lang, ServerProfile};

pub fn configs(p: &ServerProfile) -> Value {
    json!(configs::list(&p.path()))
}

fn kind(file: &str) -> Kind {
    configs::kind_of(file).unwrap_or(Kind::Text)
}

fn problem(lang: &Lang, file: &str, text: &str) -> Value {
    let show = |p: Problem| json!([p.line, p.col, p.hint.map(|h| lang.text(&h)), p.message]);
    json!(configs::validate(kind(file), text).map(show))
}

/// Metin olan her dosya açılabilir, yalnızca ayar dosyaları değil.
pub fn open(lang: &Lang, p: &ServerProfile, a: &Args) -> Res {
    let (file, root) = (a.text("file"), p.path());
    let f = configs::read(&root, file)?;
    let problem = problem(lang, file, &f.text);
    Ok(json!({"text": f.text, "stamp": f.stamp, "kind": kind(file).as_str(), "problem": problem}))
}

/// Dosyanın kendisi kırpılmaz; baştaki ve sondaki boşluklar da içeriktir.
fn text<'a>(a: &'a Args) -> Res<&'a str> {
    let t = a.0["text"].as_str().unwrap_or("");
    if t.len() as u64 > MAX_SIZE {
        return fail("Dosya çok büyük (en fazla 2 MB).");
    }
    Ok(t)
}

/// `[satır, sütun, açıklama, ileti]` ya da null
pub fn check(lang: &Lang, a: &Args) -> Res {
    Ok(problem(lang, a.text("file"), text(a)?))
}

/// Yeni damga; dosya açıldıktan sonra değiştiyse null. Damga verilmezse bakılmadan üzerine yazılır.
pub fn save(p: &ServerProfile, a: &Args) -> Res {
    writable(p)?;
    Ok(json!(configs::save(&p.path(), a.text("file"), text(a)?, a.text("stamp"))?))
}

/// `[[damga, "02.01.2027 00:15:00"], …]`, yeniden eskiye
pub fn backups(p: &ServerProfile, a: &Args) -> Value {
    let show = |s: &String| {
        let at = |i: usize, n: usize| s.get(i..i + n).unwrap_or("");
        let (day, month, year) = (at(6, 2), at(4, 2), at(0, 4));
        json!([s, format!("{day}.{month}.{year} {}:{}:{}", at(9, 2), at(11, 2), at(13, 2))])
    };
    configs::backups_of(&p.path(), a.text("file")).iter().take(50).map(show).collect()
}

pub fn backup(p: &ServerProfile, a: &Args) -> Res {
    Ok(json!(configs::read_backup(&p.path(), a.text("when"), a.text("file"))?))
}

// ------------------------------------------------------------------ Dosyalar
pub fn list(p: &ServerProfile, a: &Args) -> Res {
    Ok(json!(explorer::list(&p.path(), a.text("dir"))?))
}

/// Kurulu düzenleyiciler: `[[ayardaki ad, görünen ad], …]`; ilki "Otomatik" seçilince kullanılandır.
pub fn editors() -> Value {
    let found = Editor::installed();
    Editor::ALL.iter().filter(|e| found.contains(&e.0)).map(|e| json!([e.1, e.2])).collect()
}

pub fn delete(slot: &Slot, a: &Args) -> Res {
    let p = slot.app.profile();
    writable(p)?;
    if slot.app.server.is_running() {
        return Err(Error::new("Sunucu çalışırken dosya silinemez. Önce sunucuyu durdur.").into());
    }
    explorer::trash(&slot.app.danger(), &p.path(), a.text("file"))?;
    Ok(Value::Null)
}
