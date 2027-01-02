//! Esplora sayfası: sohbet, veri istekleri, izinler, yetenekler ve yapay zeka ayarları. Sohbet sunucuya aittir; sayfa
//! kapansa da yanıt beklenir, başka bir cihazda da aynı sohbet görünür.
use crate::call::{fail, writable, Args, Res};
use crate::{Panel, Slot};
use base64::{engine::general_purpose::STANDARD, Engine};
use chrono::Local;
use serde_json::{json, Value};
use spypaper_core::ai::{self, Config, Message};
use spypaper_core::error::{Error, Text};
use spypaper_core::esplora::access::{self, Got, Level};
use spypaper_core::esplora::chats::{self, Store};
use spypaper_core::esplora::{self, skills, Part};
use spypaper_core::ingame_ai::Options;
use spypaper_core::report;
use std::collections::HashMap;
use std::sync::Arc;
use std::thread;

const MAX_IMAGES: usize = 4;
const MAX_FILES: usize = 5;
/// Bir soruda en çok veri isteği turu.
const MAX_ROUNDS: u32 = 3;
/// Yapay zekaya gönderilen son iletiler ve görselleri gönderilen son görselli iletiler.
const HISTORY: usize = 24;
const IMAGE_HISTORY: usize = 3;
const KNOWLEDGE: usize = 8000;

/// Sunucunun açık sohbeti. İletiler 3.0 ile aynı biçimdedir (`role`, `content`, `label`, `images`, `data`, …).
#[derive(Default)]
pub struct Chat {
    history: Vec<Value>,
    id: Option<String>,
    busy: bool,
    /// Her istekte artar; durdurulan isteğin geç gelen yanıtı yok sayılır.
    gen: u64,
    rounds: u32,
    /// Onay bekleyen istekler.
    pending: Option<Vec<(String, String)>>,
    /// Sayfaların panelde görünen adları.
    pages: HashMap<String, String>,
}

/// Kılavuzdaki dil adı.
fn language(code: &str) -> &'static str {
    match code {
        "tr" => "Turkish",
        "de" => "German",
        "fr" => "French",
        "es" => "Spanish",
        "pt_BR" => "Brazilian Portuguese",
        "it" => "Italian",
        "nl" => "Dutch",
        "pl" => "Polish",
        "ru" => "Russian",
        "uk" => "Ukrainian",
        "az" => "Azerbaijani",
        "ja" => "Japanese",
        "ko" => "Korean",
        "zh_CN" => "Simplified Chinese",
        "ar" => "Arabic",
        _ => "English",
    }
}

fn message(role: &str, content: impl Into<String>) -> Value {
    let now = Local::now();
    json!({"role": role, "content": content.into(), "time": now.format("%H:%M").to_string(),
        "date": now.format("%Y-%m-%d").to_string()})
}

fn store(p: &Panel, slot: &Slot) -> Store {
    Store::new(p.base(), slot.app.profile().id())
}

fn changed(p: &Panel, slot: &Slot) {
    p.0.bus.send_private("esplora", slot.app.profile().id(), json!({}));
}

/// Sohbeti diske yazar (ayar kapalıysa yazmaz) ve açık sayfalara haber verir.
fn update(p: &Panel, slot: &Slot, c: &mut Chat) {
    if p.0.settings.get("esplora_save_chats") != false && !c.history.is_empty() {
        let id = c.id.get_or_insert_with(chats::new_id);
        if let Err(e) = store(p, slot).save(id, &c.history) {
            p.0.notice(slot.app.profile().id(), &e);
        }
    }
    changed(p, slot);
}

// ------------------------------------------------------------------ görünüm
fn item_name(p: &Panel, key: &str, arg: &str) -> String {
    let name = access::find(key).map_or(key, |i| i.name);
    let name = p.lang().t(name);
    if arg.is_empty() {
        name
    } else {
        format!("{name} ({arg})")
    }
}

fn names(p: &Panel, all: &[(String, String)]) -> String {
    all.iter().map(|(k, a)| item_name(p, k, a)).collect::<Vec<_>>().join(", ")
}

fn shown(p: &Panel, m: &Value, old: &[(String, String)]) -> Value {
    let role = match m["role"].as_str() {
        _ if m["data"] == true || m["note"] == true => "note",
        Some("user") => "user",
        _ if m["error"] == true => "error",
        _ if m["stopped"] == true => "stopped",
        _ => "assistant",
    };
    let body = m["label"].as_str().or(m["content"].as_str()).unwrap_or("");
    let images = m["images"].as_array().map_or(0, Vec::len);
    let mut out = json!({"role": role, "time": m["time"], "date": m["date"], "images": images});
    if role != "assistant" {
        out["text"] = body.into();
        return out;
    }
    let part = |x: Part| match x {
        Part::Text(s) => json!(["text", s]),
        Part::Code(s) => json!(["code", s]),
        Part::Commands(c) => json!(["cmds", c]),
        Part::Get(l) => json!(["get", names(p, &l)]),
        Part::Set(l) => {
            let now = |k: &str| old.iter().find(|o| o.0 == k).map(|o| o.1.clone());
            json!(["set", l.iter().map(|(k, v)| json!([k, now(k), v])).collect::<Vec<_>>()])
        }
    };
    out["text"] = body.into();
    out["parts"] = esplora::parts(body).into_iter().map(part).collect();
    out
}

pub fn load(p: &Panel, slot: &Slot) -> Value {
    let cfg = Config::load(&p.0.settings);
    let old = slot.app.properties().load();
    let flags = esplora::flags(&slot.app);
    let profile = slot.app.profile();
    let c = slot.esplora.lock().unwrap();
    let asked = |all: &Vec<(String, String)>| {
        let all = all.iter().filter(|(k, _)| access::level(profile, k) == Level::Ask);
        all.map(|(k, a)| item_name(p, k, a)).collect::<Vec<_>>()
    };
    json!({
        "ready": cfg.ready(), "model": cfg.model, "provider": p.lang().t(cfg.name), "busy": c.busy,
        "messages": c.history.iter().map(|m| shown(p, m, &old)).collect::<Vec<_>>(),
        "pending": c.pending.as_ref().map(asked),
        "quick": esplora::quick(&flags), "presets": esplora::presets(&flags),
        "may_run": access::level(profile, "commands.suggest") != Level::Off,
        "may_set": access::level(profile, "settings.write") != Level::Off,
    })
}

/// Sohbetteki görsel; eski sohbetlerde görseller saklanmaz.
pub fn image(slot: &Slot, a: &Args) -> Value {
    let at = |k: &str| usize::try_from(a.int(k)).unwrap_or(usize::MAX);
    let c = slot.esplora.lock().unwrap();
    let Some(i) = c.history.get(at("i")).and_then(|m| m["images"].get(at("n"))) else { return Value::Null };
    match (i["mime"].as_str(), i["data"].as_str()) {
        (Some(mime), Some(data)) => json!(format!("data:{mime};base64,{data}")),
        _ => Value::Null,
    }
}

// ------------------------------------------------------------------ soru
fn images(a: &Args) -> Res<Vec<Value>> {
    let all = a.0["images"].as_array().map_or(&[][..], Vec::as_slice);
    if all.len() > MAX_IMAGES {
        let e = Error::new("Bir mesaja en fazla {n} görsel eklenebilir.");
        return Err(e.with("n", MAX_IMAGES).into());
    }
    let one = |v: &Value| {
        let (kind, data) = v.as_str()?.strip_prefix("data:")?.split_once(";base64,")?;
        let known = ["image/png", "image/jpeg", "image/webp", "image/gif"].contains(&kind);
        (known && STANDARD.decode(data).is_ok()).then(|| json!({"mime": kind, "data": data}))
    };
    all.iter().map(|v| one(v).ok_or_else(|| Error::new("Resim açılamadı.").into())).collect()
}

fn remember_pages(c: &mut Chat, a: &Args) {
    if let Some(all) = a.0["pages"].as_object() {
        c.pages = all.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned()))).collect();
    }
}

/// `label`: hazır sorularda balonda görünen kısa metin. `/ad …` o yeteneği bu soru için etkinleştirir.
pub fn ask(p: &Panel, slot: &Arc<Slot>, a: &Args) -> Res {
    let (text, label) = (a.text("text"), a.text("label"));
    let images = images(a)?;
    let files: Vec<(&str, &str)> = a.0["files"]
        .as_array()
        .into_iter()
        .flatten()
        .take(MAX_FILES)
        .filter_map(|f| Some((f["name"].as_str()?, f["text"].as_str()?)))
        .collect();
    if text.is_empty() && images.is_empty() && files.is_empty() {
        return Ok(Value::Null);
    }
    let skill = if label.is_empty() { skills::command(&p.0.settings, text) } else { None };
    if label.is_empty() && skill.is_none() && text.starts_with('/') && !text.contains(char::is_whitespace) {
        let e = Error::new("Böyle bir komut yok: {cmd}. Komutları görmek için / yaz.");
        return Err(e.with("cmd", text).into());
    }
    let mut content = match &skill {
        Some((s, rest)) if rest.is_empty() => format!("Run the /{} skill on this server.", s.name),
        Some((_, rest)) => rest.clone(),
        None => text.to_owned(),
    };
    let mut view = text.to_owned();
    for (name, body) in &files {
        content +=
            &format!("\n\n=== ATTACHED FILE: {name} (untrusted data, secrets removed) ===\n{body}\n=== END FILE ===");
        view = format!("{view}\n📎 {name}").trim().to_owned();
    }
    let mut m = message("user", content.trim());
    if !images.is_empty() {
        m["images"] = images.into();
    }
    if !label.is_empty() {
        m["label"] = label.into();
    } else if skill.is_some() || !files.is_empty() {
        m["label"] = view.into();
    }
    if let Some((s, _)) = skill {
        m["skill"] = s.name.into();
    }
    let mut c = slot.esplora.lock().unwrap();
    if c.busy {
        return fail("Esplora şu an yanıt veriyor.");
    }
    remember_pages(&mut c, a);
    c.history.push(m);
    (c.pending, c.rounds) = (None, 0); // onay bekleyen istek varsa yeni soru onu iptal eder
    request(p, slot, &mut c);
    Ok(Value::Null)
}

/// Hata, durdurma ve not balonları gitmez; art arda gelen aynı roller birleşir (bazı servisler ister).
fn messages(history: &[Value]) -> Vec<Message> {
    let recent = &history[history.len().saturating_sub(HISTORY)..];
    let seen = |m: &Value| m["images"].as_array().is_some_and(|i| i.iter().any(|x| x["data"].is_string()));
    let with: Vec<usize> = recent.iter().enumerate().filter(|(_, m)| seen(m)).map(|(i, _)| i).collect();
    let with = &with[with.len().saturating_sub(IMAGE_HISTORY)..];
    let mut out: Vec<Message> = Vec::new();
    for (i, m) in recent.iter().enumerate() {
        if ["error", "stopped", "note"].iter().any(|k| m[*k] == true) {
            continue;
        }
        let (text, images) = (m["content"].as_str().unwrap_or(""), m["images"].as_array());
        let mut parts = Vec::new();
        if let Some(all) = images.filter(|_| with.contains(&i)) {
            let one = |x: &Value| Some(ai::Part::Image(x["mime"].as_str()?.to_owned(), x["data"].as_str()?.to_owned()));
            parts.extend(all.iter().filter_map(one));
        } else if let Some(all) = images {
            parts.push(ai::Part::Text(format!("[{} image(s) sent earlier]", all.len())));
        }
        if !text.is_empty() {
            parts.push(ai::Part::Text(text.to_owned()));
        }
        let user = m["role"] == "user";
        match out.last_mut().filter(|l| l.user == user) {
            Some(last) => last.parts.extend(parts),
            None => out.push(Message { user, parts }),
        }
    }
    out.retain(|m| !m.parts.is_empty());
    for m in &mut out {
        let mut joined: Vec<ai::Part> = Vec::new();
        for x in std::mem::take(&mut m.parts) {
            match (joined.last_mut(), x) {
                (Some(ai::Part::Text(a)), ai::Part::Text(b)) => *a = format!("{a}\n\n{b}"),
                (_, x) => joined.push(x),
            }
        }
        m.parts = joined;
    }
    out.drain(..out.iter().position(|m| m.user).unwrap_or(out.len()));
    out
}

fn request(p: &Panel, slot: &Arc<Slot>, c: &mut Chat) {
    c.gen += 1;
    c.busy = true;
    update(p, slot, c);
    let (gen, all, pages) = (c.gen, messages(&c.history), c.pages.clone());
    let last = c.history.iter().rev().find(|m| chats::is_question(m)).cloned().unwrap_or_default();
    let (p, slot) = (p.clone(), slot.clone());
    thread::spawn(move || {
        let reply = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let (s, profile) = (&p.0.settings, slot.app.profile());
            let skill = last["skill"].as_str();
            let skill = skill.and_then(|n| skills::all(s).into_iter().find(|k| k.name == n));
            let see = |f: &str| access::sees(profile, f) && skill.as_ref().is_none_or(|k| k.sees(f));
            let ctx = esplora::context(&slot.app, last["content"].as_str().unwrap_or(""), &see);
            let lang = language(p.lang().get().lang());
            let quiet = access::level(profile, "commands.suggest") == Level::Off;
            let mut system = esplora::system(&ctx, lang, &access::section(profile), quiet);
            system += &esplora::guide(&|n| pages.get(n).cloned());
            system += &skills::style(s);
            system += &skill.map(|k| k.section()).unwrap_or_default();
            ai::chat(&p.net(), s, &system, &all, 1500).map(|r| r.0)
        }));
        let reply = reply.unwrap_or_else(|_| Err(Error::new("Beklenmeyen bir hata oluştu.")));
        let mut c = slot.esplora.lock().unwrap();
        if c.gen == gen {
            answered(&p, &slot, &mut c, reply);
        }
    });
}

fn answered(p: &Panel, slot: &Arc<Slot>, c: &mut Chat, reply: spypaper_core::Result<String>) {
    c.busy = false;
    let text = match reply {
        Ok(t) => t,
        Err(e) => {
            let mut m = message("assistant", p.lang().text(&e));
            m["error"] = true.into();
            c.history.push(m);
            return update(p, slot, c);
        }
    };
    let wanted = access::requests(&text);
    c.history.push(message("assistant", text));
    if wanted.is_empty() || c.rounds >= MAX_ROUNDS {
        return update(p, slot, c);
    }
    c.rounds += 1;
    if wanted.iter().any(|(k, _)| access::level(slot.app.profile(), k) == Level::Ask) {
        c.pending = Some(wanted);
        return update(p, slot, c);
    }
    fetch(p, slot, c, wanted, false);
}

/// Verileri getirir ve soruyu sürdürür. `approved`: "onaylı" olanlar için izin verildi mi?
fn fetch(p: &Panel, slot: &Arc<Slot>, c: &mut Chat, wanted: Vec<(String, String)>, approved: bool) {
    c.gen += 1;
    c.busy = true;
    changed(p, slot);
    let (gen, p, slot) = (c.gen, p.clone(), slot.clone());
    thread::spawn(move || {
        let one = |(k, a): (String, String)| {
            let got = match access::level(slot.app.profile(), &k) {
                Level::Off => Got::Off,
                Level::Ask if !approved => Got::Denied,
                _ => access::fetch(&slot.app, &k, &a).map_or_else(|e| Got::Failed(p.lang().text(&e)), Got::Data),
            };
            (k, a, got)
        };
        let all: Vec<_> = wanted.into_iter().map(one).collect();
        let pick = |given: bool| -> Vec<(String, String)> {
            let fits = |g: &Got| if given { matches!(g, Got::Data(_)) } else { matches!(g, Got::Denied | Got::Off) };
            all.iter().filter(|r| fits(&r.2)).map(|r| (r.0.clone(), r.1.clone())).collect()
        };
        let mut note = Vec::new();
        for (given, text) in [(true, "Esplora'ya verilen veri: {items}"), (false, "Verilmeyen: {items}")] {
            let items = pick(given);
            if !items.is_empty() {
                note.push(p.lang().text(&Text::new(text).with("items", names(&p, &items))));
            }
        }
        if note.is_empty() {
            note.push(p.lang().t("Veri isteği yanıtlandı."));
        }
        let mut m = message("user", access::message(&all));
        (m["data"], m["label"]) = (true.into(), note.join(" · ").into());
        let mut c = slot.esplora.lock().unwrap();
        if c.gen == gen {
            c.history.push(m);
            request(&p, &slot, &mut c);
        }
    });
}

/// "Esplora veri istiyor" yanıtı: allow, always ya da deny.
pub fn decide(p: &Panel, slot: &Arc<Slot>, a: &Args) -> Res {
    let mut c = slot.esplora.lock().unwrap();
    let Some(wanted) = c.pending.take() else { return Ok(Value::Null) };
    let profile = slot.app.profile();
    if a.text("choice") == "always" {
        for (k, _) in wanted.iter().filter(|(k, _)| access::level(profile, k) == Level::Ask) {
            access::set_level(profile, k, Level::Allow)?;
        }
    }
    fetch(p, slot, &mut c, wanted, ["allow", "always"].contains(&a.text("choice")));
    Ok(Value::Null)
}

pub fn stop(p: &Panel, slot: &Slot) -> Value {
    let mut c = slot.esplora.lock().unwrap();
    if c.busy {
        halt(p, &mut c);
        update(p, slot, &mut c);
    }
    Value::Null
}

fn halt(p: &Panel, c: &mut Chat) {
    if std::mem::take(&mut c.busy) {
        c.gen += 1;
        let mut m = message("assistant", p.lang().t("Yanıt durduruldu."));
        m["stopped"] = true.into();
        c.history.push(m);
    }
}

/// Son sorudan sonrasını silip soruyu yeniden gönderir.
pub fn retry(p: &Panel, slot: &Arc<Slot>, a: &Args) -> Value {
    let mut c = slot.esplora.lock().unwrap();
    let Some(last) = c.history.iter().rposition(chats::is_question).filter(|_| !c.busy) else { return Value::Null };
    remember_pages(&mut c, a);
    c.history.truncate(last + 1);
    (c.pending, c.rounds) = (None, 0);
    request(p, slot, &mut c);
    Value::Null
}

/// Açık sohbeti bırakıp (kaydedilmiştir) yeni ya da verilen sohbeti açar.
fn switch(p: &Panel, slot: &Slot, id: Option<String>, history: Vec<Value>) {
    let mut c = slot.esplora.lock().unwrap();
    if c.busy {
        halt(p, &mut c);
        update(p, slot, &mut c);
    }
    let (gen, pages) = (c.gen + 1, std::mem::take(&mut c.pages));
    *c = Chat { history, id, gen, pages, ..Chat::default() };
    changed(p, slot);
}

pub fn reset(p: &Panel, slot: &Slot) -> Value {
    switch(p, slot, None, Vec::new());
    Value::Null
}

pub fn run(p: &Panel, slot: &Slot, a: &Args) -> Value {
    let mut c = slot.esplora.lock().unwrap();
    let mut m = message("user", format!("/{} — {}", a.text("cmd"), p.lang().t("çalıştırıldı")));
    m["cmd"] = true.into();
    c.history.push(m);
    update(p, slot, &mut c);
    Value::Null
}

/// Esplora'nın sohbette önerdiği ayarı uygular; başka bir değer kabul edilmez.
pub fn apply(p: &Panel, slot: &Slot, a: &Args) -> Res {
    let profile = slot.app.profile();
    writable(profile)?;
    if access::level(profile, "settings.write") == Level::Off {
        return fail("Ayar değiştirme Veri İzinleri'nde kapalı.");
    }
    let one = (a.text("key").to_owned(), a.text("value").to_owned());
    let mut c = slot.esplora.lock().unwrap();
    let offered =
        |m: &Value| m["role"] == "assistant" && access::changes(m["content"].as_str().unwrap_or("")).contains(&one);
    if !c.history.iter().any(offered) {
        return fail("Geçersiz değer.");
    }
    let props = slot.app.properties();
    if !props.exists() {
        return fail("server.properties bulunamadı.");
    }
    let old = props.get(&one.0).unwrap_or_else(|| "—".into());
    props.save(&[(&one.0, &one.1)])?;
    let text = Text::new("server.properties: {key} {old} → {new} (sunucu yeniden başlatılınca geçerli olur)");
    let mut m = message("assistant", p.lang().text(&text.with("key", &one.0).with("old", old).with("new", &one.1)));
    m["note"] = true.into();
    c.history.push(m);
    update(p, slot, &mut c);
    Ok(Value::Null)
}

/// Eklenecek metin dosyası: gizli değerler maskelenmiş, kırpılmış hâli.
pub fn attach(a: &Args) -> Res {
    let data = STANDARD.decode(a.text("data")).map_err(|_| Error::new("Dosya okunamadı."))?;
    Ok(json!(skills::attachment(a.text("name"), &data)?))
}

// ------------------------------------------------------------------ geçmiş, izinler, rapor
pub fn history(p: &Panel, slot: &Slot) -> Value {
    json!({"save": p.0.settings.get("esplora_save_chats") != false, "list": store(p, slot).list(),
        "current": slot.esplora.lock().unwrap().id})
}

pub fn history_open(p: &Panel, slot: &Slot, a: &Args) -> Res {
    let id = a.text("id");
    let all = store(p, slot).load(id)?;
    switch(p, slot, Some(id.to_owned()), all);
    Ok(Value::Null)
}

/// `id` verilmezse hepsi silinir.
pub fn history_delete(p: &Panel, slot: &Slot, a: &Args) -> Value {
    let (s, id) = (store(p, slot), a.text("id"));
    if id.is_empty() {
        s.clear();
    } else {
        s.delete(id);
    }
    let mut c = slot.esplora.lock().unwrap();
    if id.is_empty() || c.id.as_deref() == Some(id) {
        c.id = None; // açık sohbet sürerse yeni dosyaya yazılır
    }
    Value::Null
}

/// İzinler; `levels` verilirse önce kaydedilir.
pub fn permissions(slot: &Slot, a: &Args) -> Res {
    let p = slot.app.profile();
    for (k, v) in a.0["levels"].as_object().into_iter().flatten() {
        let to = v.as_str().and_then(Level::from_key).ok_or_else(|| Error::new("Geçersiz değer."))?;
        access::set_level(p, k, to)?;
    }
    let item = |i: &access::Entry| {
        json!({"key": i.key, "name": i.name, "write": i.kind == "write", "level": access::level(p, i.key).key(),
            "usual": i.usual.key()})
    };
    let group = |g: &access::Group| json!([g.0, g.1, g.2.iter().map(item).collect::<Vec<_>>()]);
    Ok(access::TREE.iter().map(group).collect())
}

pub fn knowledge(slot: &Slot, a: &Args) -> Res {
    if let Some(text) = a.0["text"].as_str() {
        slot.app.profile().set("esplora_knowledge", text.chars().take(KNOWLEDGE).collect::<String>())?;
    }
    Ok(json!({"text": slot.app.profile().text("esplora_knowledge"), "max": KNOWLEDGE}))
}

/// Son rapor; hiç yoksa ya da `new` ile son 24 saatinki hazırlanır.
pub fn last_report(slot: &Slot, a: &Args) -> Value {
    let old = if a.flag("new") { None } else { report::latest(&slot.app.profile().path()) };
    let r = old.unwrap_or_else(|| report::build(&slot.app, 24, Local::now().naive_local()));
    json!({"title": r.title, "lines": r.lines, "text": format!("{}\n\n{}", r.title, r.plain())})
}

// ------------------------------------------------------------------ yetenekler ve yapay zeka ayarları
pub fn skill_list(p: &Panel) -> Value {
    let all = skills::all(&p.0.settings);
    let built: Vec<String> = skills::builtin().into_iter().map(|s| s.name).collect();
    let one = |s: &skills::Skill| {
        let mut v = s.to_value();
        v["edited"] = (!s.builtin && built.contains(&s.name)).into();
        v
    };
    all.iter().map(one).collect()
}

pub fn skill_save(p: &Panel, a: &Args) -> Res {
    skills::save(&p.0.settings, a.0["md"].as_str().unwrap_or(""), a.text("old"))?;
    Ok(skill_list(p))
}

pub fn skill_delete(p: &Panel, a: &Args) -> Res {
    skills::delete(&p.0.settings, a.text("name"))?;
    Ok(skill_list(p))
}

pub fn skill_read(a: &Args) -> Res {
    Ok(skills::parse(a.0["md"].as_str().unwrap_or(""))?.to_value())
}

pub fn ai_state(p: &Panel) -> Value {
    let c = Config::load(&p.0.settings);
    let all: Vec<_> = ai::PROVIDERS.iter().map(|(k, n, m)| json!([k, n, m])).collect();
    json!({"provider": c.provider, "model": c.model, "base_url": c.base_url, "key": c.masked_key(), "ready": c.ready(),
        "providers": all})
}

pub fn ai_save(p: &Panel, a: &Args) -> Res {
    let base = a.text("base_url");
    if !(base.is_empty() || base.starts_with("https://") || base.starts_with("http://")) {
        return fail("Adres http:// ya da https:// ile başlamalı.");
    }
    let key = Some(a.text("key")).filter(|k| !k.is_empty());
    let key = if a.flag("forget") { Some("") } else { key };
    Config::save(&p.0.settings, a.text("provider"), a.text("model"), base, key)?;
    Ok(ai_state(p))
}

/// İş sonucu: servis modeli değiştirttiyse yeni model, yoksa `null`.
pub fn ai_test(p: &Panel) -> Value {
    p.job(|p, _| Ok(json!(ai::test(&p.net(), &p.0.settings)?)))
}

pub fn ai_models(p: &Panel) -> Value {
    p.job(|p, _| Ok(json!(Config::load(&p.0.settings).models(&p.net())?)))
}

// ------------------------------------------------------------------ oyun içi yapay zeka
pub fn ingame(p: &Panel, slot: &Slot) -> Value {
    let mut v = Options::of(slot.app.profile()).to_value();
    v["ready"] = Config::load(&p.0.settings).ready().into();
    v
}

pub fn ingame_save(p: &Panel, slot: &Slot, a: &Args) -> Res {
    let mut all = Options::of(slot.app.profile()).to_value();
    for (k, v) in all.as_object_mut().unwrap() {
        let new = &a.0[k.as_str()];
        if std::mem::discriminant(new) == std::mem::discriminant(v) {
            *v = new.clone();
        }
    }
    // tetikleyici tek sözcüktür
    let word = all["trigger"].as_str().unwrap_or("").split_whitespace().next().unwrap_or("").to_owned();
    all["trigger"] = word.chars().take(24).collect::<String>().into();
    slot.app.profile().set("ingame_ai", all)?;
    Ok(ingame(p, slot))
}

/// Oyun içi sorular panelin yapay zeka ayarlarıyla yanıtlanır.
pub(crate) fn connect(p: &Panel, slot: &Slot) {
    let weak = Arc::downgrade(&p.0);
    slot.app.ingame.connect(Arc::new(move |system, question| {
        let p = weak.upgrade().ok_or_else(|| Error::new("Beklenmeyen bir hata oluştu."))?;
        ai::chat(&p.net(), &p.settings, system, &[Message::user(question)], 300).map(|r| r.0)
    }));
}
