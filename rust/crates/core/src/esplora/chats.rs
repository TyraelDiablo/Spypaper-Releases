//! Kayıtlı sohbetler (core/esplora_chats.py): config.json'un yanında `esplora_chats/<sunucu>/<sohbet>.json`. Görseller
//! diske yazılmaz. Sunucu başına en çok 100 sohbet tutulur.
use crate::error::{Error, Result};
use crate::util::{random_bytes, read_text, write_atomic};
use chrono::Local;
use regex::Regex;
use serde_json::{json, Map, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

const MAX: usize = 100;
const TITLE: usize = 60;

pub struct Store(PathBuf);

pub fn new_id() -> String {
    let r = random_bytes::<2>();
    format!("{}{:02x}{:02x}", Local::now().format("%Y%m%d-%H%M%S-"), r[0], r[1])
}

/// Kullanıcının kendi yazdığı soru mu (veri, komut ya da not değil)?
pub fn is_question(m: &Value) -> bool {
    m["role"] == "user" && ["data", "cmd", "note"].iter().all(|k| m[*k] != true)
}

pub fn title(messages: &[Value]) -> String {
    let Some(m) = messages.iter().find(|m| is_question(m)) else { return String::new() };
    let text = m["label"].as_str().or(m["content"].as_str()).unwrap_or("").trim();
    if text.is_empty() && m["images"].is_array() {
        return "[görsel]".into();
    }
    let line = text.lines().next().unwrap_or("");
    if line.chars().count() <= TITLE {
        return line.to_owned();
    }
    line.chars().take(TITLE - 1).collect::<String>().trim_end().to_owned() + "…"
}

impl Store {
    pub fn new(base: &Path, server: &str) -> Self {
        let keep = |c: char| if c.is_ascii_alphanumeric() || "_.-".contains(c) { c } else { '_' };
        let name: String = server.chars().map(keep).take(64).collect();
        let name = if name.trim_matches('.').is_empty() { "sunucu".to_owned() } else { name };
        Self(base.join("esplora_chats").join(name))
    }

    fn file(&self, id: &str) -> Result<PathBuf> {
        static ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[0-9]{8}-[0-9]{6}-[0-9a-f]{4}$").unwrap());
        if !ID.is_match(id) {
            return Err(Error::new("Dosya bulunamadı."));
        }
        Ok(self.0.join(format!("{id}.json")))
    }

    fn read(path: &Path) -> Option<Value> {
        let v: Value = serde_json::from_str(&read_text(path).ok()?).ok()?;
        v["messages"].is_array().then_some(v)
    }

    pub fn save(&self, id: &str, messages: &[Value]) -> Result<()> {
        let title = title(messages);
        if title.is_empty() {
            return Ok(());
        }
        let io = |e: std::io::Error| Error::new("Kaydedilemedi: {e}").with("e", e);
        let (file, now) = (self.file(id)?, Local::now());
        fs::create_dir_all(&self.0).map_err(io)?;
        let stamp = now.format("%Y-%m-%dT%H:%M:%S").to_string();
        let created = Self::read(&file).and_then(|v| v["created"].as_str().map(str::to_owned));
        let clean = |m: &Value| {
            let mut m = m.as_object().cloned().unwrap_or_else(Map::new);
            if let Some(Value::Array(all)) = m.get_mut("images") {
                all.iter_mut().for_each(|i| *i = json!({"mime": i["mime"], "omitted": true}));
            }
            m.entry("date").or_insert_with(|| now.format("%Y-%m-%d").to_string().into());
            Value::Object(m)
        };
        let all: Vec<Value> = messages.iter().map(clean).collect();
        let v = json!({"id": id, "title": title, "created": created.unwrap_or_else(|| stamp.clone()), "updated": stamp, "messages": all});
        write_atomic(&file, v.to_string().as_bytes()).map_err(io)?;
        for old in self.list().iter().skip(MAX).filter_map(|c| c["id"].as_str()) {
            self.delete(old);
        }
        Ok(())
    }

    /// `[{"id", "title", "updated", "count"}, …]`, en yeni önce.
    pub fn list(&self) -> Vec<Value> {
        let files = fs::read_dir(&self.0).into_iter().flatten().flatten().map(|e| e.path());
        let one = |p: PathBuf| {
            let id = p.file_name()?.to_str()?.strip_suffix(".json")?.to_owned();
            self.file(&id).ok()?;
            let v = Self::read(&p)?;
            let all = v["messages"].as_array()?;
            let count = all.iter().filter(|m| is_question(m)).count();
            Some(json!({"id": id, "title": v["title"], "updated": v["updated"], "count": count}))
        };
        let mut out: Vec<Value> = files.filter_map(one).collect();
        let key =
            |v: &Value| (v["updated"].as_str().unwrap_or("").to_owned(), v["id"].as_str().unwrap_or("").to_owned());
        out.sort_by_key(|v| std::cmp::Reverse(key(v)));
        out
    }

    pub fn load(&self, id: &str) -> Result<Vec<Value>> {
        let v = Self::read(&self.file(id)?).ok_or_else(|| Error::new("Dosya bulunamadı."))?;
        Ok(v["messages"].as_array().cloned().unwrap_or_default())
    }

    pub fn delete(&self, id: &str) {
        if let Ok(f) = self.file(id) {
            let _ = fs::remove_file(f);
        }
    }

    pub fn clear(&self) {
        for c in self.list() {
            self.delete(c["id"].as_str().unwrap_or(""));
        }
    }
}
