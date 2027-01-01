//! Language Wizard (core/langwizard.py): kullanıcı Spypaper'ı kendi diline çevirir. Çeviri Languages/<dil>_<ÜLKE>.json
//! dosyasındadır: anahtar Türkçe kaynak metin, değer çeviri; `_name` dilin adı.
use crate::error::{Error, Result};
use crate::util::{read_text, write_atomic};
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// (kod, dilin kendi adı, İngilizce adı)
pub const SUGGESTED: [(&str, &str, &str); 35] = [
    ("de_AT", "Deutsch (Österreich)", "German (Austria)"),
    ("de_CH", "Deutsch (Schweiz)", "Swiss German"),
    ("pt_PT", "Português (Portugal)", "European Portuguese"),
    ("es_MX", "Español (México)", "Mexican Spanish"),
    ("fr_CA", "Français (Canada)", "Canadian French"),
    ("en_GB", "English (UK)", "British English"),
    ("sv_SE", "Svenska", "Swedish"),
    ("nb_NO", "Norsk bokmål", "Norwegian Bokmål"),
    ("da_DK", "Dansk", "Danish"),
    ("fi_FI", "Suomi", "Finnish"),
    ("cs_CZ", "Čeština", "Czech"),
    ("sk_SK", "Slovenčina", "Slovak"),
    ("hu_HU", "Magyar", "Hungarian"),
    ("ro_RO", "Română", "Romanian"),
    ("bg_BG", "Български", "Bulgarian"),
    ("el_GR", "Ελληνικά", "Greek"),
    ("sr_RS", "Српски", "Serbian"),
    ("hr_HR", "Hrvatski", "Croatian"),
    ("lt_LT", "Lietuvių", "Lithuanian"),
    ("lv_LV", "Latviešu", "Latvian"),
    ("et_EE", "Eesti", "Estonian"),
    ("he_IL", "עברית", "Hebrew"),
    ("fa_IR", "فارسی", "Persian"),
    ("hi_IN", "हिन्दी", "Hindi"),
    ("id_ID", "Bahasa Indonesia", "Indonesian"),
    ("ms_MY", "Bahasa Melayu", "Malay"),
    ("th_TH", "ไทย", "Thai"),
    ("vi_VN", "Tiếng Việt", "Vietnamese"),
    ("zh_TW", "繁體中文", "Traditional Chinese"),
    ("kk_KZ", "Қазақ тілі", "Kazakh"),
    ("uz_UZ", "Oʻzbekcha", "Uzbek"),
    ("ka_GE", "ქართული", "Georgian"),
    ("ca_ES", "Català", "Catalan"),
    ("eu_ES", "Euskara", "Basque"),
    ("gl_ES", "Galego", "Galician"),
];

pub fn valid_code(code: &str) -> bool {
    static CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-z]{2,3}(?:_[A-Z]{2}|_[A-Z][a-z]{3})?$").unwrap());
    CODE.is_match(code)
}

fn file(base: &Path, code: &str) -> Result<PathBuf> {
    if !valid_code(code) {
        return Err(Error::new("Dil kodu dil_ÜLKE biçiminde olmalı, ör. de_AT, pt_PT ya da yalnızca fi."));
    }
    Ok(base.join("Languages").join(format!("{code}.json")))
}

/// Kullanıcının dil dosyası; yoksa boş.
pub fn load(base: &Path, code: &str) -> Result<Map<String, Value>> {
    let p = file(base, code)?;
    if !p.exists() {
        return Ok(Map::new());
    }
    let text = read_text(&p).map_err(|e| Error::new("Dosya okunamadı: {e}").with("e", e))?;
    match serde_json::from_str(&text) {
        Ok(Value::Object(m)) => Ok(m),
        Ok(_) => Ok(Map::new()),
        Err(e) => Err(Error::new("Dil dosyası bozuk (JSON hatası): {error}").with("error", e)),
    }
}

/// `source`: kaynak sırasıyla anahtarlar. Çevrilmemiş metinler boş kalır; dosya elle de doldurulabilir.
pub fn save(base: &Path, code: &str, name: &str, source: &[String], texts: &Map<String, Value>) -> Result<PathBuf> {
    let p = file(base, code)?;
    let mut out = Map::new();
    out.insert("_name".into(), if name.is_empty() { code } else { name }.into());
    out.insert("_code".into(), code.into());
    out.insert("_source".into(), "en".into());
    for k in source {
        out.insert(k.clone(), texts.get(k).filter(|v| v.is_string()).cloned().unwrap_or(json!("")));
    }
    let fail = |e: std::io::Error| Error::new("Kaydedilemedi: {e}").with("e", e);
    fs::create_dir_all(base.join("Languages")).map_err(fail)?;
    write_atomic(&p, &serde_json::to_vec_pretty(&out).unwrap_or_default()).map_err(fail)?;
    Ok(p)
}

/// Yer tutucular ({n}, {name}…) korunmuş mu?
pub fn same_slots(source: &str, text: &str) -> bool {
    static SLOT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{[a-zA-Z_][a-zA-Z0-9_]*\}").unwrap());
    let of = |s: &str| SLOT.find_iter(s).map(|m| m.as_str().to_owned()).collect::<BTreeSet<_>>();
    text.is_empty() || of(source) == of(text)
}

/// Bir kerede yapay zekâya gönderilen metin.
pub const BATCH: usize = 40;

pub fn prompt(language: &str) -> String {
    format!(
        "Translate every value of the JSON object into {language}. Do not question anything, do not explain, do not add \
         notes. This is the user interface of Spypaper, a Minecraft server management panel; use the usual Minecraft \
         terms of that language. Keep {{placeholders}}, \\n line breaks, %s, URLs, file names, commands and emoji exactly \
         as they are. Keep the same keys. Reply with the JSON object only."
    )
}

/// Yapay zekânın numaralı yanıtı; yer tutucusu bozulanlar alınmaz. `items`: (anahtar, İngilizcesi)
pub fn read_reply(items: &[(String, String)], reply: &str) -> Result<Vec<(String, String)>> {
    let bad = || Error::new("Yapay zekâ yanıtı okunamadı.");
    let (a, b) = (reply.find('{').ok_or_else(bad)?, reply.rfind('}').ok_or_else(bad)?);
    let got: Value = reply.get(a..=b).and_then(|t| serde_json::from_str(t).ok()).ok_or_else(bad)?;
    let one = |(i, (k, en)): (usize, &(String, String))| {
        let v = got[i.to_string()].as_str()?;
        (!v.trim().is_empty() && same_slots(en, v)).then(|| (k.clone(), v.to_owned()))
    };
    Ok(items.iter().enumerate().filter_map(one).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translations_are_kept_in_order_and_checked() {
        let d = tempfile::tempdir().unwrap();
        let source = ["{n} oyuncu".to_owned(), "Aç".to_owned()];
        let mut t = load(d.path(), "fi").unwrap();
        t.insert("Aç".into(), "Avaa".into());
        t.insert("eski".into(), "x".into());
        let p = save(d.path(), "fi", "Suomi", &source, &t).unwrap();
        assert!(fs::read_to_string(p).unwrap().find("{n} oyuncu") < Some(200));
        assert_eq!(
            Value::Object(load(d.path(), "fi").unwrap()),
            json!({"_name": "Suomi", "_code": "fi", "_source": "en", "{n} oyuncu": "", "Aç": "Avaa"})
        );
        for bad in ["../x", "FI", "fi_f", ""] {
            assert!(load(d.path(), bad).is_err(), "{bad}");
        }
        assert!(SUGGESTED.iter().all(|s| valid_code(s.0)));
        let items = [("a".to_owned(), "{n} players".to_owned()), ("b".to_owned(), "Open".to_owned())];
        let r = read_reply(&items, "```json\n{\"0\": \"pelaajaa\", \"1\": \"Avaa\"}\n```").unwrap();
        assert_eq!(r, [("b".to_owned(), "Avaa".to_owned())]);
        assert!(read_reply(&items, "olmaz").is_err());
    }
}
