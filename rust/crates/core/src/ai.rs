//! Yapay zeka sağlayıcıları (core/ai.py). Ayarlar config.json'da `ai`: `provider` (anthropic | gemini | openai),
//! `model`, `base_url` (yalnızca OpenAI uyumlu servisler) ve korunmuş `key`.
//!
//! `temperature` gönderilmez: yeni Claude modelleri (Sonnet 5 ve sonrası) bunu 400 hatasıyla reddeder.
use crate::error::{Error, Result};
use crate::net::Net;
use crate::secrets::{protect, unprotect};
use crate::Settings;
use regex::Regex;
use serde_json::{json, Value};
use std::cmp::Reverse;
use std::sync::LazyLock;
use std::time::Duration;

/// (anahtar, ad, varsayılan model)
pub const PROVIDERS: [(&str, &str, &str); 3] = [
    ("anthropic", "Anthropic (Claude)", "claude-sonnet-5-6"),
    ("gemini", "Google Gemini", "gemini-3.8-flash"),
    ("openai", "OpenAI / uyumlu", "gpt-4o-mini"),
];
const OPENAI: &str = "https://api.openai.com/v1";

#[derive(Clone)]
pub struct Config {
    pub provider: &'static str,
    pub name: &'static str,
    pub model: String,
    pub base_url: String,
    key: String,
}

/// Mesaj parçası.
#[derive(Debug, Clone, PartialEq)]
pub enum Part {
    Text(String),
    /// (tür, base64)
    Image(String, String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    /// Kullanıcı mı yazdı, model mi?
    pub user: bool,
    pub parts: Vec<Part>,
}

impl Message {
    pub fn user(text: impl Into<String>) -> Self {
        Self { user: true, parts: vec![Part::Text(text.into())] }
    }
}

/// `suggest`: servis eski modeli kapatıp yenisini önerdiyse.
struct Failed {
    error: Error,
    suggest: Option<String>,
}

impl From<Error> for Failed {
    fn from(error: Error) -> Self {
        Self { error, suggest: None }
    }
}

impl Config {
    pub fn load(s: &Settings) -> Self {
        let v = s.get("ai");
        let text = |k: &str| v[k].as_str().unwrap_or("").to_owned();
        let (provider, name, model) = PROVIDERS.into_iter().find(|p| p.0 == text("provider")).unwrap_or(PROVIDERS[0]);
        let model = Some(text("model")).filter(|m| !m.is_empty()).unwrap_or_else(|| model.to_owned());
        Self { provider, name, model, base_url: text("base_url"), key: unprotect(&text("key")) }
    }

    /// `key` verilmezse kayıtlı anahtar kalır.
    pub fn save(s: &Settings, provider: &str, model: &str, base_url: &str, key: Option<&str>) -> Result<()> {
        let mut v = s.get("ai");
        if !v.is_object() {
            v = json!({});
        }
        if !PROVIDERS.iter().any(|p| p.0 == provider) {
            return Err(Error::new("Geçersiz değer."));
        }
        v["provider"] = provider.into();
        v["model"] = model.trim().into();
        v["base_url"] = base_url.trim().into();
        if let Some(k) = key {
            v["key"] = protect(k.trim()).into();
        }
        s.set("ai", v)
    }

    /// Soru sorulabilir mi? OpenAI uyumlu yerel servisler anahtarsız da çalışır.
    pub fn ready(&self) -> bool {
        !self.key.is_empty() || (self.provider == "openai" && !self.base_url.is_empty())
    }

    /// "sk-ant-…f3c2"
    pub fn masked_key(&self) -> String {
        let n = self.key.chars().count();
        if n <= 14 {
            return "•".repeat(n);
        }
        let part = |skip: usize, take: usize| self.key.chars().skip(skip).take(take).collect::<String>();
        format!("{}…{}", part(0, 7), part(n - 4, 4))
    }

    fn base(&self) -> &str {
        let b = self.base_url.trim_end_matches('/');
        if b.is_empty() {
            OPENAI
        } else {
            b
        }
    }

    fn headers(&self) -> Vec<(&'static str, String)> {
        match self.provider {
            "anthropic" => vec![("x-api-key", self.key.clone()), ("anthropic-version", "2023-06-01".into())],
            "gemini" => vec![("x-goog-api-key", self.key.clone())],
            _ if self.key.is_empty() => Vec::new(),
            _ => vec![("Authorization", format!("Bearer {}", self.key))],
        }
    }

    fn send(&self, net: &Net, method: &str, url: &str, body: Option<&Value>) -> std::result::Result<Value, Failed> {
        let mut headers = self.headers();
        headers.push(("Content-Type", "application/json".into()));
        let headers: Vec<(&str, &str)> = headers.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let body = body.map(Value::to_string).unwrap_or_default();
        let limit = Duration::from_secs(if body.is_empty() { 30 } else { 180 });
        let offline = |e: String| Error::new("Yapay zeka servisine bağlanılamadı: {e}").with("e", e);
        let (code, _, data) = net.send(method, url, &headers, body.as_bytes(), limit).map_err(offline)?;
        let v: Value = serde_json::from_slice(&data).unwrap_or(Value::Null);
        if code < 300 {
            return Ok(v);
        }
        let v = if v.is_array() { &v[0] } else { &v };
        let msg = v["error"]["message"].as_str().or(v["error"].as_str()).or(v["message"].as_str());
        let msg: String = msg.unwrap_or("").chars().take(400).collect();
        static USE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"use (?:models/)?([A-Za-z0-9._\-]+) for").unwrap());
        let suggest = matches!(code, 400 | 404).then(|| USE.captures(&msg).map(|c| c[1].to_owned())).flatten();
        let error = match code {
            401 | 403 => Error::new("API anahtarı geçersiz ya da yetkisiz ({code}).").with("code", code),
            429 => Error::new("İstek sınırına ulaşıldı (429). Biraz sonra tekrar dene."),
            _ => Error::new("Yapay zeka hatası {code}: {msg}").with("code", code).with("msg", msg),
        };
        Err(Failed { error, suggest })
    }

    fn ask(&self, net: &Net, system: &str, messages: &[Message], max: u32) -> std::result::Result<String, Failed> {
        if !self.ready() {
            return Err(Error::new("API anahtarı ayarlanmamış. ☰ menüsünden Yapay Zeka Ayarları'nı aç.").into());
        }
        // düşünen modeller düşünmeyi de bu sınırdan harcar
        let room = (max * 4).max(4096);
        let content = |m: &Message, text: &dyn Fn(&str) -> Value, image: &dyn Fn(&str, &str) -> Value| -> Value {
            let one = |p: &Part| match p {
                Part::Text(s) => text(s),
                Part::Image(kind, data) => image(kind, data),
            };
            m.parts.iter().map(one).collect()
        };
        let plain = |m: &Message| match m.parts.as_slice() {
            [Part::Text(s)] => Some(Value::from(s.as_str())),
            _ => None,
        };
        let block = |s: &str| json!({"type": "text", "text": s});
        let role = |m: &Message, model: &str| if m.user { "user".to_owned() } else { model.to_owned() };
        let empty =
            |why: &Value| Error::new("Yapay zeka boş yanıt verdi ({e}).").with("e", why.as_str().unwrap_or("?"));
        let join = |list: &Value, keep: &dyn Fn(&Value) -> bool| -> String {
            list.as_array().into_iter().flatten().filter(|b| keep(b)).filter_map(|b| b["text"].as_str()).collect()
        };
        let (text, why) = match self.provider {
            "anthropic" => {
                let image = |kind: &str, data: &str| json!({"type": "image", "source": {"type": "base64", "media_type": kind, "data": data}});
                let list: Value = messages
                    .iter()
                    .map(|m| json!({"role": role(m, "assistant"), "content": plain(m).unwrap_or_else(|| content(m, &block, &image))}))
                    .collect();
                let body = json!({"model": self.model, "max_tokens": room, "system": system, "messages": list});
                let v = self.send(net, "POST", "https://api.anthropic.com/v1/messages", Some(&body))?;
                (join(&v["content"], &|b| b["type"] == "text"), v["stop_reason"].clone())
            }
            "gemini" => {
                let image = |kind: &str, data: &str| json!({"inline_data": {"mime_type": kind, "data": data}});
                let list: Value = messages
                    .iter()
                    .map(|m| json!({"role": role(m, "model"), "parts": content(m, &|s| json!({"text": s}), &image)}))
                    .collect();
                let body = json!({"systemInstruction": {"parts": [{"text": system}]}, "contents": list,
                    "generationConfig": {"maxOutputTokens": room}});
                let url =
                    format!("https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent", self.model);
                let v = self.send(net, "POST", &url, Some(&body))?;
                let c = &v["candidates"][0];
                let why = if c.is_null() { &v["promptFeedback"]["blockReason"] } else { &c["finishReason"] };
                (join(&c["content"]["parts"], &|p| p["thought"] != true), why.clone())
            }
            _ => {
                let image = |kind: &str, data: &str| json!({"type": "image_url", "image_url": {"url": format!("data:{kind};base64,{data}")}});
                let mut list = vec![json!({"role": "system", "content": system})];
                list.extend(messages.iter().map(
                    |m| json!({"role": role(m, "assistant"), "content": plain(m).unwrap_or_else(|| content(m, &block, &image))}),
                ));
                let mut body = json!({"model": self.model, "messages": list});
                // OpenAI'nin yeni modelleri max_tokens'ı kabul etmez; uyumlu servisler ise yalnızca onu bilir
                let key = if self.base() == OPENAI { "max_completion_tokens" } else { "max_tokens" };
                body[key] = room.into();
                let v = self.send(net, "POST", &format!("{}/chat/completions", self.base()), Some(&body))?;
                let c = &v["choices"][0];
                if c.is_null() {
                    return Err(Error::new("Beklenmeyen yanıt biçimi.").into());
                }
                (c["message"]["content"].as_str().unwrap_or("").to_owned(), c["finish_reason"].clone())
            }
        };
        let text = text.trim();
        if text.is_empty() {
            return Err(empty(&why).into());
        }
        Ok(text.to_owned())
    }

    /// Bu anahtarla kullanılabilen sohbet modelleri.
    pub fn models(&self, net: &Net) -> Result<Vec<String>> {
        let list = |v: &Value, at: &str, key: &str| -> Vec<String> {
            v[at].as_array().into_iter().flatten().filter_map(|m| m[key].as_str().map(str::to_owned)).collect()
        };
        let get = |url: &str| self.send(net, "GET", url, None).map_err(|f| f.error);
        match self.provider {
            "anthropic" => Ok(list(&get("https://api.anthropic.com/v1/models?limit=100")?, "data", "id")),
            "gemini" => {
                let (mut out, mut page) = (Vec::new(), String::new());
                for _ in 0..5 {
                    let more = if page.is_empty() { String::new() } else { format!("&pageToken={page}") };
                    let url = format!("https://generativelanguage.googleapis.com/v1beta/models?pageSize=200{more}");
                    let v = get(&url)?;
                    let chat = |m: &&Value| {
                        let all = m["supportedGenerationMethods"].as_array();
                        all.is_some_and(|a| a.iter().any(|x| x == "generateContent"))
                    };
                    let name = |m: &Value| m["name"].as_str().map(|n| n.trim_start_matches("models/").to_owned());
                    out.extend(v["models"].as_array().into_iter().flatten().filter(chat).filter_map(name));
                    page = v["nextPageToken"].as_str().unwrap_or("").to_owned();
                    if page.is_empty() {
                        break;
                    }
                }
                // en yeni sürüm önce: gemini-3.8-flash, gemini-3.5-pro…
                let version = |n: &str| {
                    let v: String = n
                        .chars()
                        .skip_while(|c| !c.is_ascii_digit())
                        .take_while(|c| c.is_ascii_digit() || *c == '.')
                        .collect();
                    (v.parse::<f64>().unwrap_or(0.0) * 100.0) as i64
                };
                out.sort_by_key(|n| (Reverse(version(n)), n.contains("exp") || n.contains("preview"), n.clone()));
                Ok(out)
            }
            _ => {
                let mut out = list(&get(&format!("{}/models", self.base()))?, "data", "id");
                out.sort();
                Ok(out)
            }
        }
    }
}

/// Yanıt ve (servis eskisini kapattıysa) geçilen yeni model. Yeni model ayarlara da yazılır.
pub fn chat(net: &Net, s: &Settings, system: &str, messages: &[Message], max: u32) -> Result<(String, Option<String>)> {
    let mut c = Config::load(s);
    let f = match c.ask(net, system, messages, max) {
        Ok(text) => return Ok((text, None)),
        Err(f) => f,
    };
    let Some(new) = f.suggest.filter(|m| *m != c.model) else { return Err(f.error) };
    c.model = new;
    let text = c.ask(net, system, messages, max).map_err(|f| f.error)?;
    Config::save(s, c.provider, &c.model, &c.base_url, None)?;
    Ok((text, Some(c.model)))
}

pub fn test(net: &Net, s: &Settings) -> Result<Option<String>> {
    chat(net, s, "Reply with exactly: OK", &[Message::user("ping")], 50).map(|r| r.1)
}
