//! Spypaper'ın kendisi: panel doğrulamasını kurma, ayar dosyası, güncelleme, açılışta başlatma, kaldırma, Language
//! Wizard ve yasal metinler.
use crate::call::{clean_path, fail, Args, Res};
use crate::{locale_texts, Panel, Session};
use serde_json::{json, Map, Value};
use spypaper_core::ai::{self, Message};
use spypaper_core::auth::{self, Method, PanelAuth};
use spypaper_core::error::Error;
use spypaper_core::{appupdate, autostart, langwizard, uninstall, VERSION};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Doğrulama ayarlarını değiştirirken şifre bu süre boyunca yeniden sorulmaz.
const TRUST: Duration = Duration::from_secs(300);

/// QR kodu (SVG).
pub(crate) fn qr(text: &str) -> Option<String> {
    let svg = qrcode::QrCode::new(text.as_bytes()).ok()?;
    let svg = svg.render::<qrcode::render::svg::Color>().min_dimensions(200, 200).build();
    Some(svg[svg.find("<svg").unwrap_or(0)..].to_owned())
}

// ------------------------------------------------------------------ Panel Doğrulaması
pub(crate) fn lock_info(auth: &PanelAuth, asleep: bool) -> Value {
    let m = auth.methods();
    json!({
        "sleep": asleep,
        "password": m.contains(&Method::Password),
        "totp": m.contains(&Method::Totp),
        "question": if m == [Method::Totp] { None } else { auth.question() },
    })
}

pub fn auth_state(p: &Panel) -> Value {
    let auth = PanelAuth::new(p.settings());
    json!({
        "lock": lock_info(&auth, false),
        "enabled": auth.enabled(),
        "has_question": auth.methods().contains(&Method::Question),
        "on_start": auth.on_start(),
        "on_sleep": auth.on_sleep(),
        "questions": auth::QUESTIONS,
        "min": auth::MIN_PASSWORD,
        "recovery": auth.recovery_left(),
    })
}

/// `do`: password | question | totp | totp_code | remove | when. Doğrulama zaten kuruluysa önce o geçilir:
/// `{"need": kilit bilgisi}` dönerse istek `current` ile yinelenir.
pub fn auth_set(p: &Panel, session: &Mutex<Session>, a: &Args) -> Res {
    let auth = PanelAuth::new(p.settings());
    let was_on = auth.enabled();
    let trusted = session.lock().unwrap().trusted.is_some_and(|t| t.elapsed() < TRUST);
    if was_on && !trusted {
        let c = Args(&a.0["current"]);
        if !c.0.is_object() {
            return Ok(json!({"need": lock_info(&auth, false)}));
        }
        p.guess(|| auth.check(c.text("password"), c.text("answer"), c.text("code")))?;
    }
    let mut out = json!({});
    match a.text("do") {
        // boşluklar şifrenin parçasıdır: kilit ekranı da kırpmadan göndermez, iki tarafta da text() kullanılır
        "password" => auth.set_password(a.text("password"))?,
        "question" => {
            let q = a.text("question");
            if q.is_empty() || a.text("answer").chars().count() < 2 {
                return fail("Bir soru seç ve cevabını yaz.");
            }
            auth.set_question(q, a.text("answer"))?;
        }
        "totp" => {
            let secret = auth::new_secret();
            let uri = auth::otpauth_uri(&secret, "Spypaper");
            out = json!({"secret": secret, "qr": qr(&uri)});
            session.lock().unwrap().totp = secret;
        }
        "totp_code" => {
            let secret = session.lock().unwrap().totp.clone();
            let now = chrono::Utc::now().timestamp().max(0) as u64;
            if secret.is_empty() || !auth::verify_totp(&secret, a.text("code"), now) {
                return fail("Kod tutmadı. Bilgisayarın ve telefonun saati doğru mu?");
            }
            let codes = auth::recovery_codes();
            auth.set_totp(&secret, &codes)?;
            session.lock().unwrap().totp.clear();
            out = json!({"codes": codes});
        }
        "remove" => match a.text("method") {
            "password" => auth.remove(Method::Password)?,
            "question" => auth.remove(Method::Question)?,
            "totp" => auth.remove(Method::Totp)?,
            _ => return fail("Geçersiz değer."),
        },
        "when" => auth.set_when(a.flag("on_start"), a.flag("on_sleep"))?,
        _ => return fail("Bilinmeyen istek."),
    }
    if !was_on && auth.enabled() {
        auth.set_when(true, auth.on_sleep())?; // yeni kurulan doğrulama açılışta da sorulsun
    }
    let mut s = session.lock().unwrap();
    s.trusted = Some(Instant::now());
    s.unlocked = true; // kuran oturum dışarıda kalmasın
    drop(s);
    out["state"] = auth_state(p);
    Ok(out)
}

// ------------------------------------------------------------------ config.json
/// Seçilen klasöre yazar; var olan dosyanın üzerine yazmaz. Yanıt: dosyanın yolu.
pub fn export(p: &Panel, a: &Args) -> Res {
    let folder = PathBuf::from(clean_path(a.text("folder")));
    if !folder.is_dir() {
        return fail("Klasör bulunamadı");
    }
    let names = (1..).map(|n| if n == 1 { String::new() } else { format!(" ({n})") });
    let file = names.into_iter().map(|n| folder.join(format!("spypaper_config{n}.json"))).find(|f| !f.exists());
    let file = file.unwrap_or_default();
    p.settings().export(&file, a.flag("secrets"))?;
    Ok(json!(file))
}

pub fn import(p: &Panel, a: &Args) -> Res {
    if !p.running().is_empty() {
        return fail("İçe aktarmadan önce çalışan sunucuları durdur.");
    }
    for s in p.slots() {
        s.app.server.check_idle()?;
    }
    let n = p.settings().import_text(a.0["text"].as_str().unwrap_or(""))?;
    p.0.slots.lock().unwrap().clear(); // servisler yeni ayarlarla baştan kurulur
    p.0.set_language(p.settings().get("language").as_str().unwrap_or("tr"));
    p.start();
    p.servers_changed();
    Ok(json!(n))
}

// ------------------------------------------------------------------ güncelleme ve program
fn exe() -> Res<PathBuf> {
    Ok(std::env::current_exe().map_err(|e| Error::new("İşlem başarısız: {e}").with("e", e))?)
}

pub fn program(p: &Panel) -> Value {
    let own = p.is_desktop();
    json!({
        "base": p.base(),
        "autostart": if own { exe().ok().map(|e| autostart::enabled(&e)) } else { None },
        "uninstall": own && cfg!(windows),
        "dev": VERSION.contains('-'),
    })
}

pub fn set_autostart(p: &Panel, a: &Args) -> Res {
    if !p.is_desktop() {
        return fail("Bilinmeyen istek.");
    }
    autostart::set(&exe()?, a.flag("on")).map_err(|e| Error::new("İşlem başarısız: {e}").with("e", e))?;
    Ok(program(p))
}

/// Yeni sürüm varsa bilgisi, yoksa null. `quiet`: açılıştaki denetim; atlanan sürümü söylemez.
pub fn update(p: &Panel, a: &Args) -> Res {
    let (quiet, s) = (a.flag("quiet"), p.settings());
    if quiet && (VERSION.contains('-') || s.get("check_updates") == false) {
        return Ok(Value::Null);
    }
    let r = appupdate::check(&p.net())?;
    if !appupdate::is_newer(&r.version, VERSION) || (quiet && s.get("skip_version") == r.version.as_str()) {
        return Ok(Value::Null);
    }
    let mut v = json!(r);
    // geliştirme derlemesi kendini kararlı sürümle değiştirmez
    v["can_install"] = (p.is_desktop() && cfg!(windows) && !r.url.is_empty() && !VERSION.contains('-')).into();
    Ok(v)
}

/// Yeni exe'yi yerine koyar; arayüz ardından programı yeniden başlatır.
pub fn update_install(p: &Panel) -> Res {
    if !p.is_desktop() || !cfg!(windows) || VERSION.contains('-') {
        return fail("Bilinmeyen istek.");
    }
    if !p.running().is_empty() {
        return fail("Güncellemeden önce çalışan sunucuları durdur.");
    }
    Ok(p.job(move |p, job| {
        let net = p.net();
        let r = appupdate::check(&net)?;
        if !appupdate::is_newer(&r.version, VERSION) {
            return fail("Bu sürümde indirilecek exe yok.");
        }
        appupdate::install(&net, &r, &exe()?, &mut |a, b| job.progress(a, b))?;
        Ok(Value::Null)
    }))
}

/// Silme işini başlatır; arayüz ardından programı kapatır.
pub fn remove_program(p: &Panel, a: &Args) -> Res {
    if !p.is_desktop() || !cfg!(windows) {
        return fail("Bilinmeyen istek.");
    }
    let names = p.running();
    if !names.is_empty() {
        return Err(Error::new("Önce çalışan sunucuları durdur: {names}").with("names", names.join(", ")).into());
    }
    let exe = exe()?;
    let _ = autostart::set(&exe, false); // açılış kaydı silinen exe'yi göstermesin
    let fail = |e| Error::new("Kaldırma başlatılamadı: {e}").with("e", e);
    uninstall::launch(p.base(), &exe, !a.flag("all")).map_err(fail)?;
    Ok(Value::Null)
}

// ------------------------------------------------------------------ Language Wizard
/// Çevrilecek metinler: (Türkçe anahtar, İngilizcesi), kaynak sırasıyla.
fn source() -> Vec<(String, String)> {
    let en: Value = crate::assets::locale("en").and_then(|t| serde_json::from_str(t).ok()).unwrap_or_default();
    let all = en.as_object().into_iter().flatten().filter(|(k, _)| !k.starts_with('_'));
    all.map(|(k, v)| (k.clone(), v.as_str().filter(|s| !s.is_empty()).unwrap_or(k).to_owned())).collect()
}

pub fn wizard(p: &Panel, a: &Args) -> Res {
    let code = a.text("code");
    if code.is_empty() {
        let own = |c: &str| locale_texts(p.base(), c).len() > usize::from(crate::assets::locale(c).is_some());
        let mine: Vec<_> = crate::languages(p.base()).into_iter().filter(|(c, _)| own(c)).collect();
        let suggested: Vec<_> = langwizard::SUGGESTED.iter().map(|s| [s.0, s.1]).collect();
        return Ok(json!({"mine": mine, "suggested": suggested, "folder": p.base().join("Languages")}));
    }
    let t = langwizard::load(p.base(), code)?;
    let rows = source().into_iter().map(|(k, en)| json!([k, en, t.get(&k).and_then(Value::as_str).unwrap_or("")]));
    Ok(json!({"name": t.get("_name"), "rows": rows.collect::<Vec<_>>()}))
}

/// `texts`: yalnızca değişenler.
pub fn wizard_save(p: &Panel, a: &Args) -> Res {
    let (code, source) = (a.text("code"), source());
    let mut all: Map<String, Value> = langwizard::load(p.base(), code)?;
    for (k, v) in a.0["texts"].as_object().into_iter().flatten() {
        let Some((_, en)) = source.iter().find(|(x, _)| x == k) else { continue };
        let text = v.as_str().unwrap_or("").trim_end();
        if !langwizard::same_slots(en, text) {
            return fail("Yer tutucular ({…}) kaynaktakiyle aynı olmalı.");
        }
        all.insert(k.clone(), text.into());
    }
    let keys: Vec<String> = source.into_iter().map(|s| s.0).collect();
    let file = langwizard::save(p.base(), code, a.text("name"), &keys, &all)?;
    if p.settings().get("language") == code {
        p.0.set_language(code);
    }
    Ok(json!({"file": file, "languages": crate::languages(p.base())}))
}

/// Metinleri yapay zekâyla çevirir (bir seferde en çok `BATCH`): `{anahtar: çeviri}`.
pub fn wizard_translate(p: &Panel, a: &Args) -> Value {
    let keys: Vec<&str> = a.0["keys"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let items: Vec<(String, String)> =
        source().into_iter().filter(|(k, _)| keys.contains(&k.as_str())).take(langwizard::BATCH).collect();
    let system = langwizard::prompt(a.text("language"));
    p.job(move |p, _| {
        let numbered: Map<String, Value> =
            items.iter().enumerate().map(|(i, (_, en))| (i.to_string(), en.as_str().into())).collect();
        let ask = [Message::user(Value::Object(numbered).to_string())];
        let reply = ai::chat(&p.net(), p.settings(), &system, &ask, 4000)?.0;
        let got = langwizard::read_reply(&items, &reply)?;
        Ok(Value::Object(got.into_iter().map(|(k, v)| (k, v.into())).collect()))
    })
}

// ------------------------------------------------------------------ Lisans ve Gizlilik
pub fn legal(p: &Panel) -> Value {
    let privacy = if p.lang().get().lang() == "tr" {
        include_str!("../../../legal/GIZLILIK.md")
    } else {
        include_str!("../../../legal/PRIVACY_EN.md")
    };
    json!({
        "license": include_str!("../../../../src/legal/LICENSE.txt"),
        "privacy": privacy,
        "third": include_str!("../../../legal/UCUNCU_TARAF.md"),
    })
}

/// Masaüstünde açılabilen klasörler: Spypaper'ın kendisi ve dil dosyaları.
pub fn own_folder(base: &Path, path: &Path) -> bool {
    path == base || path == base.join("Languages")
}
