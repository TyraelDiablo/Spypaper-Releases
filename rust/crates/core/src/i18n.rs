//! Çeviri. Anahtar Türkçe metnin kendisidir; eksik çeviri önce İngilizceye, sonra Türkçeye düşer (ui/i18n.py).
use crate::util::read_text;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

pub const LANGUAGES: [(&str, &str); 16] = [
    ("tr", "Türkçe"),
    ("en", "English"),
    ("de", "Deutsch"),
    ("fr", "Français"),
    ("es", "Español"),
    ("pt_BR", "Português (Brasil)"),
    ("it", "Italiano"),
    ("nl", "Nederlands"),
    ("pl", "Polski"),
    ("ru", "Русский"),
    ("uk", "Українська"),
    ("az", "Azərbaycanca"),
    ("ja", "日本語"),
    ("ko", "한국어"),
    ("zh_CN", "简体中文"),
    ("ar", "العربية"),
];

pub fn is_rtl(lang: &str) -> bool {
    matches!(lang, "ar" | "he" | "fa" | "ur")
}

/// `{ad}` yer tutucularını doldurur. Bilinmeyen yer tutucu olduğu gibi kalır; `{{` ve `}}` tek ayraç olur.
/// `{x:.0f}` biçiminde ondalık basamak sayısı desteklenir.
pub fn format<K: AsRef<str>, V: AsRef<str>>(text: &str, args: &[(K, V)]) -> String {
    let mut out = String::with_capacity(text.len() + 32);
    let mut rest = text;
    while let Some(i) = rest.find(['{', '}']) {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        if tail.starts_with("{{") || tail.starts_with("}}") {
            out.push_str(&tail[..1]);
            rest = &tail[2..];
            continue;
        }
        let end = if tail.starts_with('{') { tail.find('}') } else { None };
        let Some(end) = end else {
            out.push_str(&tail[..1]);
            rest = &tail[1..];
            continue;
        };
        let (name, spec) = tail[1..end].split_once(':').unwrap_or((&tail[1..end], ""));
        match args.iter().find(|(k, _)| k.as_ref() == name) {
            Some((_, v)) => out.push_str(&apply_spec(v.as_ref(), spec)),
            None => out.push_str(&tail[..=end]),
        }
        rest = &tail[end + 1..];
    }
    out.push_str(rest);
    out
}

fn apply_spec(value: &str, spec: &str) -> String {
    let digits = spec.strip_prefix('.').and_then(|s| s.strip_suffix('f')).and_then(|s| s.parse::<usize>().ok());
    match (digits, value.parse::<f64>()) {
        (Some(d), Ok(x)) => std::format!("{x:.d$}"),
        _ => value.to_owned(),
    }
}

#[derive(Debug, Default, Clone)]
pub struct Translator {
    lang: String,
    table: HashMap<String, String>,
    /// Oyuncu iletilerinde panel dilinin yanına eklenen İngilizce.
    english: HashMap<String, String>,
}

impl Translator {
    /// `dirs`: sırayla okunan klasörler; sonraki öncekini ezer.
    pub fn load(lang: &str, dirs: &[PathBuf]) -> Self {
        Self::build(lang, &|code| {
            dirs.iter().filter_map(|d| read_text(&d.join(std::format!("{code}.json"))).ok()).collect()
        })
    }

    /// `texts(kod)`: o dilin JSON dosyalarının içeriği (önce gömülü olan, sonra kullanıcınınki; sonraki öncekini ezer).
    pub fn build(lang: &str, texts: &dyn Fn(&str) -> Vec<String>) -> Self {
        let read = |table: &mut HashMap<String, String>, code: &str| {
            for t in texts(code) {
                merge(table, code, &t);
            }
        };
        let mut english = HashMap::new();
        read(&mut english, "en");
        let mut table = HashMap::new();
        if lang != "tr" {
            table.clone_from(&english);
            if lang != "en" {
                read(&mut table, lang);
            }
        }
        Self { lang: lang.to_owned(), table, english }
    }

    pub fn lang(&self) -> &str {
        &self.lang
    }

    /// Arayüze gönderilen çeviri tablosu (Türkçede boştur: metinler zaten Türkçe).
    pub fn table(&self) -> &HashMap<String, String> {
        &self.table
    }

    pub fn len(&self) -> usize {
        self.table.len()
    }

    pub fn is_empty(&self) -> bool {
        self.table.is_empty()
    }

    pub fn t<'a>(&'a self, text: &'a str) -> &'a str {
        self.table.get(text).map_or(text, String::as_str)
    }

    pub fn tf<K: AsRef<str>, V: AsRef<str>>(&self, text: &str, args: &[(K, V)]) -> String {
        format(self.t(text), args)
    }

    pub fn error(&self, e: &crate::Error) -> String {
        self.tf(e.template, &e.args)
    }

    pub fn english(&self, text: &str) -> Option<&str> {
        self.english.get(text).map(String::as_str)
    }
}

/// Panelin o anki dili; bütün servisler aynı nesneyi paylaşır, dil değişince hepsi birden değişir.
#[derive(Debug, Default, Clone)]
pub struct Lang(Arc<RwLock<Arc<Translator>>>);

impl Lang {
    pub fn new(t: Translator) -> Self {
        Self(Arc::new(RwLock::new(Arc::new(t))))
    }

    pub fn set(&self, t: Translator) {
        *self.0.write().unwrap() = Arc::new(t);
    }

    pub fn get(&self) -> Arc<Translator> {
        self.0.read().unwrap().clone()
    }

    pub fn t(&self, text: &str) -> String {
        self.get().t(text).to_owned()
    }

    pub fn text(&self, m: &crate::error::Text) -> String {
        self.get().error(m)
    }
}

fn merge(table: &mut HashMap<String, String>, code: &str, text: &str) {
    let Ok(serde_json::Value::Object(map)) = serde_json::from_str(text.trim_start_matches('\u{feff}')) else {
        eprintln!("[i18n] okunamadı: {code}.json");
        return;
    };
    for (k, v) in map {
        if let serde_json::Value::String(v) = v {
            if !v.is_empty() && !k.starts_with('_') {
                table.insert(k, v);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders() {
        assert_eq!(format("{n} oyuncu", &[("n", "3")]), "3 oyuncu");
        assert_eq!(format("{x:.0f} {{y}} {yok} } {", &[("x", "12.6")]), "13 {y} {yok} } {");
        // değerin içindeki ayraç yeniden yorumlanmaz
        assert_eq!(format("{a}{b}", &[("a", "{b}"), ("b", "x")]), "{b}x");
    }
}
