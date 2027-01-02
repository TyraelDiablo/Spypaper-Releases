//! Discord bildirimleri (core/discord.py): sunucunun olayları, kullanıcının kendi kanalında oluşturduğu webhook'a gider.
//!
//! Adres bir paroladır (bilen herkes o kanala yazabilir); config.json'da şifreli durur ve arayüze verilmez. Gönderim
//! arka planda sırayla yapılır, Discord'un hız sınırına uyulur. Mesajlardaki etiketler (@everyone, rol) çalışmaz.
use crate::error::Text;
use crate::logtrans::LogTranslator;
use crate::logwatch::{self, Kind};
use crate::maintenance::Change;
use crate::net::Net;
use crate::scheduler::local_now;
use crate::secrets::{protect, unprotect};
use crate::server::WeakServer;
use crate::settings::truthy;
use crate::{Error, Lang, Result, ServerProcess, State};
use chrono::{NaiveDateTime, SecondsFormat, Utc};
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::{HashSet, VecDeque};
use std::sync::{Arc, Condvar, LazyLock, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

const QUEUE: usize = 100;
/// Webhook başına yaklaşık 5 istek / 2 saniye sınırının altında kalır.
const PAUSE: Duration = Duration::from_millis(400);
const AGENT: &str = "DiscordBot (https://github.com/TyraelDiablo/Spypaper-Releases, 1) Spypaper";

/// (ayar adı, arayüzdeki ad, varsayılan, mesajın rengi)
pub const EVENTS: [(&str, &str, bool, u32); 11] = [
    ("start", "Sunucu açıldı", true, 0x57F287),
    ("stop", "Sunucu kapandı", true, 0x95A5A6),
    ("crash", "Sunucu çöktü", true, 0xED4245),
    ("join", "Oyuncu girdi", true, 0x3BA55D),
    ("leave", "Oyuncu çıktı", true, 0x747F8D),
    ("death", "Oyuncu öldü", false, 0x992D22),
    ("adv", "Başarımlar", false, 0xFEE75C),
    ("chat", "Sohbet mesajları", false, 0x5865F2),
    ("maintenance", "Bakım başladı / bitti", true, 0xE67E22),
    ("task", "Zamanlanmış görevler", false, 0x3498DB),
    ("report", "Esplora raporları", true, 0x1ABC9C),
];

pub fn valid_url(url: &str) -> bool {
    static URL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"^https://(?:(?:ptb|canary)\.)?discord(?:app)?\.com/api/webhooks/[0-9]{5,25}/[A-Za-z0-9_-]{20,100}/?$",
        )
        .unwrap()
    });
    URL.is_match(url.trim())
}

/// Son gönderimin sonucu.
#[derive(Debug, Clone, Default)]
pub struct Last {
    pub sent: Option<NaiveDateTime>,
    pub error: Option<Error>,
}

#[derive(Default)]
struct Queue {
    waiting: VecDeque<Value>,
    /// Gönderen iş parçacığı çalışıyor mu? Son mesajı gönderirken de doğrudur.
    working: bool,
}

struct Inner {
    server: WeakServer,
    lang: Lang,
    game: LogTranslator,
    queue: Mutex<Queue>,
    more: Condvar,
    last: Mutex<Last>,
    /// Ölüm iletileri için içerideki oyuncular.
    known: Mutex<HashSet<String>>,
    started: Mutex<u64>,
    mirror: OnceLock<String>,
}

#[derive(Clone)]
pub struct Discord(Arc<Inner>);

struct Message {
    kind: &'static str,
    title: String,
    text: String,
    author: String,
}

impl Discord {
    pub fn new(server: &ServerProcess, lang: &Lang, game: &LogTranslator) -> Self {
        let me = Self(Arc::new(Inner {
            server: server.downgrade(),
            lang: lang.clone(),
            game: game.clone(),
            queue: Mutex::default(),
            more: Condvar::new(),
            last: Mutex::default(),
            known: Mutex::default(),
            started: Mutex::default(),
            mirror: OnceLock::new(),
        }));
        let d = me.clone();
        server.on_line(move |line| d.line(line));
        let d = me.clone();
        server.on_state(move |s| d.state(s));
        me
    }

    /// Testler için: istekler Discord yerine bu adrese gider.
    #[doc(hidden)]
    pub fn use_mirror(&self, base: &str) {
        let _ = self.0.mirror.set(base.to_owned());
    }

    // ---- ayarlar
    fn settings(&self) -> Map<String, Value> {
        let s = self.0.server.upgrade();
        s.and_then(|s| s.profile().get("discord").as_object().cloned()).unwrap_or_default()
    }

    pub fn enabled(&self) -> bool {
        self.settings().get("enabled").is_some_and(truthy)
    }

    pub fn has_url(&self) -> bool {
        !self.url().is_empty()
    }

    fn url(&self) -> String {
        unprotect(self.settings().get("url").and_then(Value::as_str).unwrap_or(""))
    }

    /// Olayların açık olup olmadığı, [`EVENTS`] sırasıyla.
    pub fn events(&self) -> [bool; EVENTS.len()] {
        let s = self.settings();
        EVENTS.map(|(k, _, default, _)| s.get("events").and_then(|e| e.get(k)).map_or(default, truthy))
    }

    /// `url` verilmezse kayıtlı adres kalır.
    pub fn save(&self, enabled: bool, events: &Value, url: Option<&str>) -> Result<()> {
        let Some(server) = self.0.server.upgrade() else { return Ok(()) };
        let (mut s, old) = (self.settings(), self.events());
        if let Some(u) = url {
            s.insert("url".into(), protect(check(u)?).into());
        } else if enabled && !self.has_url() {
            return Err(Error::new("Bildirimleri açmak için önce bir webhook adresi yapıştır."));
        }
        let on = EVENTS.iter().zip(old).map(|(e, was)| (e.0.to_owned(), events[e.0].as_bool().unwrap_or(was).into()));
        s.insert("events".into(), Value::Object(on.collect()));
        s.insert("enabled".into(), enabled.into());
        self.0.last.lock().unwrap().error = None;
        server.profile().set("discord", Value::Object(s))
    }

    fn active(&self, kind: &str) -> bool {
        let i = EVENTS.iter().position(|e| e.0 == kind);
        self.enabled() && i.is_some_and(|i| self.events()[i]) && self.has_url()
    }

    pub fn last(&self) -> Last {
        self.0.last.lock().unwrap().clone()
    }

    // ---- olaylar
    fn line(&self, line: &str) {
        let Some((kind, player, text)) = logwatch::event(line, &mut self.0.known.lock().unwrap()) else { return };
        if kind == Kind::Leave {
            self.0.known.lock().unwrap().remove(&player);
        }
        let name = |t: &'static str| Text::new(t).with("name", &player);
        match kind {
            Kind::Start => {
                let Some(run) = self.0.server.upgrade().map(|s| s.run_id()) else { return };
                // her çalıştırmada bir kez
                if std::mem::replace(&mut *self.0.started.lock().unwrap(), run) == run {
                    return;
                }
                let time = logwatch::boot_time(&text).map(|s| Text::new("Açılış {secs} saniye sürdü.").with("secs", s));
                self.event("start", "🟢", &Text::new("Sunucu açıldı"), |d| {
                    time.map_or(String::new(), |t| d.0.lang.text(&t))
                });
            }
            Kind::Join => self.event("join", "➡️", &name("{name} oyuna girdi"), |_| String::new()),
            Kind::Leave => self.event("leave", "⬅️", &name("{name} oyundan çıktı"), |_| String::new()),
            Kind::Death => self.event("death", "☠️", &name("{name} öldü"), |d| d.0.game.message(&text)),
            Kind::Adv => {
                self.event("adv", "🏆", &name("{name} bir başarım kazandı"), |d| {
                    format!("**{}**", d.0.game.title(&text))
                });
            }
            Kind::Chat if self.active("chat") => {
                self.push(&Message { kind: "chat", title: String::new(), text, author: player });
            }
            _ => {}
        }
    }

    fn state(&self, state: State) {
        if state != State::Stopped {
            return;
        }
        self.0.known.lock().unwrap().clear();
        let Some(s) = self.0.server.upgrade() else { return };
        if !s.crashed() {
            return self.event("stop", "⚫", &Text::new("Sunucu kapandı"), |_| String::new());
        }
        self.event("crash", "🔴", &Text::new("Sunucu beklenmedik şekilde kapandı"), |d| {
            let mut t = d.0.lang.t(if truthy(&s.profile().get("auto_restart")) {
                "Çökme bekçisi açık: sunucu birazdan yeniden başlatılacak."
            } else {
                "Sunucuyu yeniden başlatmak için Spypaper'ı kullan."
            });
            if let Some(c) = s.exit_code().filter(|c| *c != 0) {
                t = format!("{t}\n{}", d.0.lang.text(&Text::new("Çıkış kodu: {code}").with("code", c)));
            }
            t
        });
    }

    pub(crate) fn maintenance(&self, c: Change) {
        let title = if c == Change::Started { "Bakım başladı" } else { "Bakım bitti" };
        self.event("maintenance", "🛠️", &Text::new(title), |_| String::new());
    }

    pub(crate) fn task(&self, name: &str, status: &str) {
        let title = Text::new("Zamanlanmış görev: {name}").with("name", name);
        self.event("task", "⏰", &title, |_| status.to_owned());
    }

    pub(crate) fn report(&self, r: &crate::report::Report) {
        if self.active("report") {
            let title = format!("📋 {}", r.title);
            self.push(&Message { kind: "report", title, text: r.plain(), author: String::new() });
        }
    }

    fn event(&self, kind: &'static str, icon: &str, title: &Text, text: impl FnOnce(&Self) -> String) {
        if self.active(kind) {
            let title = format!("{icon} {}", self.0.lang.text(title));
            self.push(&Message { kind, title, text: text(self), author: String::new() });
        }
    }

    // ---- mesaj
    fn payload(&self, m: &Message) -> Value {
        let server = self.0.server.upgrade().map(|s| s.profile().name()).unwrap_or_default();
        let color = EVENTS.iter().find(|e| e.0 == m.kind).map_or(0x5865F2, |e| e.3);
        let mut embed = json!({
            "color": color,
            "footer": {"text": clip(&server, 100)},
            "timestamp": Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
        });
        if !m.title.is_empty() {
            embed["title"] = clip(&m.title, 250).into();
        }
        if !m.text.is_empty() {
            embed["description"] = clip(&m.text, 2000).into();
        }
        if !m.author.is_empty() {
            embed["author"] = json!({"name": clip(&m.author, 250)});
        }
        // Discord, adında kendi adı geçen webhook'u reddeder
        let taken = server.trim().is_empty() || ["discord", "clyde"].iter().any(|w| server.to_lowercase().contains(w));
        let name = if taken { "Spypaper" } else { &server };
        json!({"username": clip(name, 80), "embeds": [embed], "allowed_mentions": {"parse": []}})
    }

    // ---- gönderim
    fn push(&self, m: &Message) {
        let mut q = self.0.queue.lock().unwrap();
        if q.waiting.len() >= QUEUE {
            q.waiting.pop_front(); // sohbet seli: en eski mesaj düşer
        }
        q.waiting.push_back(self.payload(m));
        if !std::mem::replace(&mut q.working, true) {
            let me = self.clone();
            thread::spawn(move || me.work());
        }
    }

    fn work(&self) {
        loop {
            let next = {
                let mut q = self.0.queue.lock().unwrap();
                let next = q.waiting.pop_front();
                q.working = next.is_some();
                next
            };
            let Some(body) = next else { return self.0.more.notify_all() };
            self.record(self.post(&self.url(), &body).err());
            thread::sleep(PAUSE);
        }
    }

    /// Sıradaki mesajlar gidene kadar bekler (program kapanırken "Sunucu kapandı" kaybolmasın).
    pub fn flush(&self, limit: Duration) {
        let q = self.0.queue.lock().unwrap();
        drop(self.0.more.wait_timeout_while(q, limit, |q| q.working));
    }

    fn record(&self, error: Option<Error>) {
        let mut l = self.0.last.lock().unwrap();
        if error.is_none() {
            l.sent = Some(local_now());
        }
        l.error = error;
    }

    fn post(&self, url: &str, body: &Value) -> Result<()> {
        let url = check(url)?;
        let mut net = Net::new("");
        if let Some(m) = self.0.mirror.get() {
            net = net.with_mirror(m);
        }
        let end = Instant::now() + Duration::from_secs(90);
        for _ in 0..3 {
            let (code, answer) = net
                .post_any(url, AGENT, body)
                .map_err(|e| Error::new("Discord'a bağlanılamadı: {error}").with("error", e))?;
            match code {
                200..=299 => return Ok(()),
                429 if Instant::now() < end => {
                    let v: Value = serde_json::from_slice(&answer).unwrap_or_default();
                    let wait = v["retry_after"].as_f64().unwrap_or(1.0);
                    thread::sleep(Duration::from_secs_f64(wait.clamp(0.5, 30.0)));
                }
                429 => break,
                401 | 403 | 404 => {
                    let e = Error::new("Discord webhook'u bulunamadı ya da silinmiş (HTTP {code}).");
                    return Err(e.with("code", code));
                }
                _ => return Err(Error::new("Discord isteği reddetti (HTTP {code}).").with("code", code)),
            }
        }
        Err(Error::new("Discord hız sınırı: mesaj gönderilemedi."))
    }

    /// Deneme mesajını hemen gönderir. `url` boşsa kayıtlı adrese.
    pub fn test(&self, url: &str) -> Result<()> {
        let saved = self.url();
        let url = if url.trim().is_empty() { &saved } else { url };
        if url.is_empty() {
            return Err(Error::new("Önce bir webhook adresi yapıştır."));
        }
        let name = self.0.server.upgrade().map(|s| s.profile().name()).unwrap_or_default();
        let text = Text::new("Bu kanal artık '{server}' sunucusunun bildirimlerini alacak.").with("server", name);
        let title = format!("✅ {}", self.0.lang.t("Spypaper bağlantı testi"));
        let m = Message { kind: "test", title, text: self.0.lang.text(&text), author: String::new() };
        self.post(url, &self.payload(&m))?;
        self.record(None);
        Ok(())
    }
}

fn check(url: &str) -> Result<&str> {
    if !valid_url(url) {
        return Err(Error::new(
            "Bu bir Discord webhook adresine benzemiyor (https://discord.com/api/webhooks/… olmalı).",
        ));
    }
    Ok(url.trim())
}

fn clip(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    text.chars().take(max - 1).chain(['…']).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{i18n::Translator, ServerProfile, Settings};

    fn setup(dir: &std::path::Path) -> (ServerProfile, ServerProcess, Discord) {
        let p = Settings::open(dir.join("config.json")).unwrap().add_server(dir.to_str().unwrap(), "Sunucum").unwrap();
        let lang = Lang::new(Translator::build("tr", &|_| Vec::new()));
        let server = ServerProcess::new(p.clone());
        let d = Discord::new(&server, &lang, &LogTranslator::new(&lang));
        (p, server, d)
    }

    #[test]
    fn messages_match_the_python_version() {
        let all: Value = serde_json::from_str(include_str!("../tests/parity.json")).unwrap();
        let g = &all["discord"];
        let dir = tempfile::tempdir().unwrap();
        let (p, server, d) = setup(dir.path());
        let rows: Vec<Value> = EVENTS.iter().map(|e| json!([e.0, e.1, e.2, e.3])).collect();
        assert_eq!(json!(rows), g["events"]);
        for u in g["urls"].as_array().unwrap() {
            assert_eq!(valid_url(u[0].as_str().unwrap()), u[1], "{u}");
        }
        let (url, on) =
            (g["urls"][0][0].as_str().unwrap(), json!({"death": true, "adv": true, "chat": true, "task": true}));
        assert!(d.save(true, &on, None).is_err() && d.save(true, &on, Some("https://example.com")).is_err());
        d.save(true, &on, Some(url)).unwrap();
        assert!(!p.get("discord").to_string().contains("123456789012345678"), "adres açık yazılmaz");
        assert_eq!(d.url(), url);
        d.0.queue.lock().unwrap().working = true; // göndermeden biriktir
        *d.0.started.lock().unwrap() = 99;
        for l in g["lines"].as_array().unwrap() {
            d.line(l.as_str().unwrap());
        }
        d.maintenance(Change::Started);
        d.maintenance(Change::Ended);
        d.task("Gece", "Durduruldu.");
        d.state(State::Stopped);
        let mut sent: Vec<Value> = d.0.queue.lock().unwrap().waiting.drain(..).collect();
        for m in &mut sent {
            assert!(m["embeds"][0].as_object_mut().unwrap().remove("timestamp").is_some());
        }
        assert_eq!(json!(sent), g["stopped"]);

        d.save(true, &json!({"join": false}), None).unwrap();
        d.line("[10:00:01 INFO]: Ali joined the game");
        d.save(false, &json!({}), None).unwrap();
        d.line("[10:00:01 INFO]: Ali left the game");
        assert!(d.0.queue.lock().unwrap().waiting.is_empty());
        p.set("name", "Discord Sunucum").unwrap();
        assert_eq!(
            d.payload(&Message { kind: "stop", title: "a".into(), text: "b".repeat(3000), author: String::new() })
                ["username"],
            "Spypaper"
        );
        drop(server);
        assert!(d.0.server.upgrade().is_none(), "Discord sunucuyu ayakta tutmaz");
    }
}
