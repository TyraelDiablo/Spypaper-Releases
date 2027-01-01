//! Panel doğrulaması: şifre, güvenlik sorusu, kimlik doğrulama uygulaması (core/auth.py). Ayar: `panel_auth`.
//!
//! Şifre ve uygulama kuruluysa ikisi de istenir. Güvenlik sorusu şifrenin yerine geçer ("Şifremi unuttum"); tek başına
//! yalnızca başka yöntem yoksa sorulur. Uygulama kodu yerine tek kullanımlık kurtarma kodu yazılabilir.
use crate::error::{Error, Result};
use crate::safemode::{hash_pin, verify_pin};
use crate::secrets::{protect, unprotect};
use crate::settings::truthy;
use crate::util::random_bytes;
use crate::Settings;
use data_encoding::BASE32_NOPAD;
use hmac::{Hmac, Mac};
use serde_json::{json, Map, Value};
use sha1::Sha1;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use unicode_normalization::UnicodeNormalization;

pub const MIN_PASSWORD: usize = 8;
pub const QUESTIONS: [&str; 5] = [
    "İlk evcil hayvanının adı neydi?",
    "Doğduğun şehir neresi?",
    "İlk okulunun adı neydi?",
    "En sevdiğin Minecraft bloğu hangisi?",
    "Çocukken en sevdiğin oyun neydi?",
];
const ISSUER: &str = "Spypaper";
const PERIOD: u64 = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Password,
    Question,
    Totp,
}

impl Method {
    fn key(self) -> &'static str {
        match self {
            Method::Password => "password",
            Method::Question => "question",
            Method::Totp => "totp",
        }
    }
}

pub struct PanelAuth {
    settings: Settings,
    /// Kurtarma kodu aynı anda iki yerden kullanılamasın.
    lock: Mutex<()>,
}

impl PanelAuth {
    pub fn new(settings: &Settings) -> Self {
        Self { settings: settings.clone(), lock: Mutex::default() }
    }

    fn config(&self) -> Map<String, Value> {
        match self.settings.get("panel_auth") {
            Value::Object(m) => m,
            _ => Map::new(),
        }
    }

    fn put(&self, key: &str, value: Value) -> Result<()> {
        let mut c = self.config();
        c.insert(key.to_owned(), value);
        self.settings.set("panel_auth", Value::Object(c))
    }

    pub fn methods(&self) -> Vec<Method> {
        let c = self.config();
        let on = |m: &Method| c.get(m.key()).is_some_and(truthy);
        [Method::Password, Method::Question, Method::Totp].into_iter().filter(on).collect()
    }

    pub fn enabled(&self) -> bool {
        !self.methods().is_empty()
    }

    /// Ekranda sorulacak güvenlik sorusu.
    pub fn question(&self) -> Option<String> {
        self.config().get("question")?.get("q")?.as_str().map(str::to_owned)
    }

    pub fn on_start(&self) -> bool {
        self.config().get("on_start").is_some_and(truthy)
    }

    pub fn on_sleep(&self) -> bool {
        self.config().get("on_sleep").is_none_or(truthy)
    }

    pub fn set_when(&self, on_start: bool, on_sleep: bool) -> Result<()> {
        self.put("on_start", on_start.into())?;
        self.put("on_sleep", on_sleep.into())
    }

    pub fn set_password(&self, password: &str) -> Result<()> {
        if password.chars().count() < MIN_PASSWORD {
            return Err(Error::new("Şifre en az {n} karakter olmalı.").with("n", MIN_PASSWORD));
        }
        if !password.chars().any(char::is_alphabetic) || !password.chars().any(char::is_numeric) {
            return Err(Error::new("Şifrede en az bir harf ve bir rakam olmalı."));
        }
        self.put("password", hash_pin(password).into())
    }

    pub fn set_question(&self, question: &str, answer: &str) -> Result<()> {
        self.put("question", json!({"q": question, "a": hash_pin(&normalize_answer(answer))}))
    }

    /// Uygulama bağlanır; `codes` kullanıcıya gösterilen kurtarma kodlarıdır, yalnızca özetleri saklanır.
    pub fn set_totp(&self, secret: &str, codes: &[String]) -> Result<()> {
        let hashes: Vec<String> = codes.iter().map(|c| hash_pin(&normalize_code(c))).collect();
        self.put("totp", json!({"secret": protect(secret), "recovery": hashes}))
    }

    pub fn remove(&self, method: Method) -> Result<()> {
        self.put(method.key(), if method == Method::Password { "".into() } else { json!({}) })
    }

    pub fn recovery_left(&self) -> usize {
        self.config().get("totp").and_then(|t| t["recovery"].as_array().map(Vec::len)).unwrap_or(0)
    }

    /// Kullanılmayan alanlar boş bırakılır. Kurtarma kodu `code` alanına yazılabilir ve kullanılınca silinir.
    pub fn check(&self, password: &str, answer: &str, code: &str) -> Result<()> {
        self.check_at(password, answer, code, unix_now())
    }

    #[doc(hidden)]
    pub fn check_at(&self, password: &str, answer: &str, code: &str, now: u64) -> Result<()> {
        let c = self.config();
        let part = |k: &str| c.get(k).filter(|v| truthy(v));
        let (stored, question, totp) = (part("password"), part("question"), part("totp"));
        let answer_ok =
            || question.and_then(|q| q["a"].as_str()).is_some_and(|a| verify_pin(&normalize_answer(answer), a));
        if let Some(stored) = stored {
            let ok = if password.is_empty() {
                !answer.is_empty() && answer_ok()
            } else {
                verify_pin(password, stored.as_str().unwrap_or(""))
            };
            if !ok {
                return Err(Error::new("Şifre ya da güvenlik sorusunun cevabı yanlış."));
            }
        } else if question.is_some() && totp.is_none() && !answer_ok() {
            return Err(Error::new("Güvenlik sorusunun cevabı yanlış."));
        }
        if let Some(t) = totp {
            let secret = unprotect(t["secret"].as_str().unwrap_or(""));
            if !verify_totp(&secret, code, now) && !self.use_recovery(code)? {
                return Err(Error::new("Doğrulama kodu yanlış."));
            }
        }
        Ok(())
    }

    fn use_recovery(&self, code: &str) -> Result<bool> {
        let code = normalize_code(code);
        if code.is_empty() || is_six_digits(&code) {
            return Ok(false);
        }
        let _one = self.lock.lock().unwrap();
        let mut totp = self.config().remove("totp").unwrap_or_default();
        let Some(list) = totp["recovery"].as_array_mut() else { return Ok(false) };
        let Some(i) = list.iter().position(|h| h.as_str().is_some_and(|h| verify_pin(&code, h))) else {
            return Ok(false);
        };
        list.remove(i);
        self.put("totp", totp)?;
        Ok(true)
    }
}

/// Büyük/küçük harf, boşluk ve ı/i farkı cevabı yanlış yapmaz. Python'daki NFKC + casefold ile aynı sonuç.
fn normalize_answer(a: &str) -> String {
    let mut s = String::new();
    for c in a.nfkc() {
        // dize düzeyinde to_lowercase sondaki Σ'yı ς yapar; harf harf yapılınca σ olur
        for l in c.to_lowercase() {
            match l {
                'ß' => s.push_str("ss"),
                'ς' => s.push('σ'),
                'ı' => s.push('i'),
                l => s.push(l),
            }
        }
    }
    s.replace("i\u{307}", "i").split_whitespace().collect::<Vec<_>>().join(" ")
}

fn normalize_code(c: &str) -> String {
    c.chars().filter(|c| !c.is_whitespace() && *c != '-').collect::<String>().to_uppercase()
}

fn is_six_digits(s: &str) -> bool {
    s.len() == 6 && s.bytes().all(|b| b.is_ascii_digit())
}

fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

// ------------------------------------------------------------------ TOTP (RFC 6238)
pub fn new_secret() -> String {
    BASE32_NOPAD.encode(&random_bytes::<20>())
}

/// Python'daki gibi 8 kod, "ABCD-EFGH".
pub fn recovery_codes() -> Vec<String> {
    let one = || {
        let c = BASE32_NOPAD.encode(&random_bytes::<5>());
        format!("{}-{}", &c[..4], &c[4..])
    };
    (0..8).map(|_| one()).collect()
}

pub fn totp(secret: &str, unix: u64) -> Option<String> {
    let clean: String = secret.chars().filter(|c| !c.is_whitespace() && *c != '=').collect();
    let key = BASE32_NOPAD.decode(clean.to_uppercase().as_bytes()).ok()?;
    let mut mac = Hmac::<Sha1>::new_from_slice(&key).ok()?;
    mac.update(&(unix / PERIOD).to_be_bytes());
    let h = mac.finalize().into_bytes();
    let at = usize::from(h[19] & 15);
    let n = u32::from_be_bytes([h[at], h[at + 1], h[at + 2], h[at + 3]]) & 0x7fff_ffff;
    Some(format!("{:06}", n % 1_000_000))
}

/// Telefonun saati biraz kaymış olabilir: bir önceki ve sonraki kod da geçer.
pub fn verify_totp(secret: &str, code: &str, now: u64) -> bool {
    let code: String = code.chars().filter(|c| !c.is_whitespace()).collect();
    if secret.is_empty() || !is_six_digits(&code) {
        return false;
    }
    let same =
        |t: u64| totp(secret, t).is_some_and(|c| c.bytes().zip(code.bytes()).fold(0, |d, (a, b)| d | (a ^ b)) == 0);
    // hepsine bakılır: süre, hangisinin tuttuğunu ele vermesin
    [now.saturating_sub(PERIOD), now, now + PERIOD].into_iter().fold(false, |ok, t| same(t) | ok)
}

/// Karekodun içeriği. `account`ta bağlama zamanı olur: telefondaki eski kayıtla karışmasın.
pub fn otpauth_uri(secret: &str, account: &str) -> String {
    let mut label = String::new();
    for b in format!("{ISSUER}:{account}").bytes() {
        if b.is_ascii_alphanumeric() || b"_.-~/".contains(&b) {
            label.push(char::from(b));
        } else {
            label.push_str(&format!("%{b:02X}"));
        }
    }
    format!("otpauth://totp/{label}?secret={secret}&issuer={ISSUER}&digits=6&period={PERIOD}")
}

/// Art arda yanlış denemelerde bekleme: 5 yanlıştan sonra 30 saniye, sonra katlanarak (en çok 15 dakika).
#[derive(Debug, Default)]
pub struct Limiter {
    fails: u32,
    until: Option<Instant>,
}

impl Limiter {
    pub fn wait(&self, now: Instant) -> Duration {
        self.until.map_or(Duration::ZERO, |u| u.saturating_duration_since(now))
    }

    pub fn failed(&mut self, now: Instant) {
        self.fails += 1;
        if self.fails >= 5 {
            let secs = 30u64.saturating_mul(1 << (self.fails - 5).min(10));
            self.until = Some(now + Duration::from_secs(secs.min(900)));
        }
    }

    pub fn ok(&mut self) {
        *self = Self::default();
    }
}
