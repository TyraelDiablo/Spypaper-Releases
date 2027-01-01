//! Bedrock `server.properties`: her ayarın türü, dosyadaki açıklamalardan ("Allowed values: …") çıkarılır.
use crate::util::read_text;
use regex::Regex;
use serde::Serialize;
use std::path::Path;
use std::sync::LazyLock;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Type {
    Bool,
    Enum { choices: Vec<String> },
    Int { min: i64, max: i64 },
    Float,
    Text,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Entry {
    pub key: String,
    pub value: String,
    /// Mojang'ın İngilizce açıklaması.
    pub comment: String,
    pub allowed: String,
    #[serde(flatten)]
    pub kind: Type,
}

pub fn load(server: &Path) -> Vec<Entry> {
    read_text(&server.join("server.properties")).map(|t| parse(&t)).unwrap_or_default()
}

pub fn parse(text: &str) -> Vec<Entry> {
    const ALLOWED: &str = "Allowed values:";
    let mut out: Vec<Entry> = Vec::new();
    let join = |to: &mut String, s: &str| {
        if !to.is_empty() && !s.is_empty() {
            to.push(' ');
        }
        to.push_str(s);
    };
    for line in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if line.starts_with('#') {
            let Some(e) = out.last_mut() else { continue };
            let c = line.trim_start_matches('#').trim();
            match c.strip_prefix(ALLOWED) {
                Some(a) => join(&mut e.allowed, a.trim()),
                None => join(&mut e.comment, c),
            }
        } else if let Some((k, v)) = line.split_once('=') {
            let (key, value) = (k.trim().to_owned(), v.trim().to_owned());
            out.push(Entry { key, value, comment: String::new(), allowed: String::new(), kind: Type::Text });
        }
    }
    for e in &mut out {
        e.kind = kind(&e.allowed, &e.value);
    }
    out
}

fn kind(allowed: &str, value: &str) -> Type {
    static QUOTED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""([^"]+)""#).unwrap());
    static RANGE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[\s*(-?\d+)\s*,\s*(-?\d+)\s*\]").unwrap());
    static DECIMAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^-?\d+\.\d+$").unwrap());
    let (a, v) = (allowed.to_lowercase(), value.to_lowercase());
    let has = |s: &str| a.contains(s);
    let quoted: Vec<String> = QUOTED.captures_iter(allowed).map(|c| c[1].to_owned()).collect();
    let both = |w: &str| quoted.iter().any(|q| q.eq_ignore_ascii_case(w));
    let bools = both("true") && both("false") && quoted.iter().all(|q| ["true", "false"].contains(&&*q.to_lowercase()));
    if bools || a.replace(' ', "") == "true,false" || (quoted.is_empty() && ["true", "false"].contains(&v.as_str())) {
        return Type::Bool;
    }
    if !quoted.is_empty() && !has("range") && !has("integer") && !has("any") {
        return Type::Enum { choices: quoted };
    }
    if DECIMAL.is_match(value) {
        return Type::Float;
    }
    let range = RANGE.captures(allowed).and_then(|c| Some((c[1].parse().ok()?, c[2].parse().ok()?)));
    if let Some((min, max)) = range {
        let inside = allowed.split('[').nth(1).and_then(|s| s.split(']').next()).unwrap_or("");
        return if inside.contains('.') { Type::Float } else { Type::Int { min, max } };
    }
    if has("integer") && !has("unlimited") && !a.replace(',', "").contains("or 0") {
        return Type::Int { min: i64::from(!a.contains('0') && !has("non-negative")), max: i64::from(i32::MAX) };
    }
    if a.starts_with("0-65535") {
        return Type::Int { min: 0, max: 65535 };
    }
    Type::Text
}
