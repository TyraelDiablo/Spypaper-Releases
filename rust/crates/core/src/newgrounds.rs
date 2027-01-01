//! Newgrounds Audio Portal: verilen kimlikteki parçanın adı, sanatçısı ve MP3'ü. Hakları sanatçısına aittir; indirmeyi
//! kapattığı parça indirilemez.
use crate::error::{Error, Result};
use crate::net::Net;
use regex::Regex;
use serde_json::Value;
use std::time::Duration;

const LIMIT: Duration = Duration::from_secs(120);

#[derive(Debug, PartialEq, Eq)]
pub struct Song {
    pub title: String,
    pub artist: String,
    pub data: Vec<u8>,
}

fn unescape(s: &str) -> String {
    let mut out = s.to_owned();
    for (a, b) in [("&quot;", "\""), ("&#039;", "'"), ("&#39;", "'"), ("&lt;", "<"), ("&gt;", ">"), ("&amp;", "&")] {
        out = out.replace(a, b);
    }
    out.trim().to_owned()
}

/// (başlık, sanatçı, MP3 adresi)
fn parse(page: &str) -> (String, String, String) {
    let find = |r: &str| Regex::new(r).ok().and_then(|r| r.captures(page).map(|c| c[1].to_owned()));
    let url = find(r#"(https?:\\?/\\?/audio\.ngfiles\.com\\?/[^"'\s<>]+?\.mp3[^"'\s<>]*)"#).unwrap_or_default();
    let url = url.replace("\\/", "/").split('\\').next().unwrap_or("").replacen("http://", "https://", 1);
    let title = find(r#"<meta\s+property="og:title"\s+content="([^"]*)""#).unwrap_or_default();
    let artist = find(r#""artist"\s*:\s*"([^"]{1,80})""#)
        .map(|a| {
            serde_json::from_str::<Value>(&format!("\"{a}\""))
                .ok()
                .and_then(|v| v.as_str().map(str::to_owned))
                .unwrap_or(a)
        })
        .or_else(|| find(r#"class="item-details-main"[^>]*>\s*<h4>\s*<a[^>]*>([^<]{1,80})</a>"#))
        .unwrap_or_default();
    (unescape(&title), unescape(&artist), url)
}

pub fn fetch(net: &Net, id: &str) -> Result<Song> {
    if !(1..=9).contains(&id.len()) || !id.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Error::new("Newgrounds ID yalnızca rakamlardan oluşur."));
    }
    fn far(e: impl std::fmt::Display) -> Error {
        Error::new("Newgrounds'a ulaşılamadı: {e}").with("e", e)
    }
    let page = net.text(&format!("https://www.newgrounds.com/audio/listen/{id}")).map_err(far)?;
    let (title, artist, url) = parse(&page);
    if url.is_empty() {
        let text = "Bu parça indirilemiyor (sanatçı indirmeyi kapatmış olabilir). Ses dosyasını elle seçebilirsin.";
        return Err(Error::new(text));
    }
    if !url.starts_with("https://audio.ngfiles.com/") {
        return Err(Error::new("Güvenilmeyen indirme adresi: {url}").with("url", url));
    }
    let data = net.bytes(&url, LIMIT).map_err(far)?;
    Ok(Song { title: if title.is_empty() { format!("Newgrounds #{id}") } else { title }, artist, data })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_player_data_is_read() {
        let page = r#"<meta property="og:title" content="Ates &amp; Buz"><script>{"url":"https:\/\/audio.ngfiles.com\/1\/2_a.mp3?f1","artist":"Ay\u015fe"}"#;
        assert_eq!(parse(page), ("Ates & Buz".into(), "Ayşe".into(), "https://audio.ngfiles.com/1/2_a.mp3?f1".into()));
        assert_eq!(parse("x").2, "");
        assert!(fetch(&Net::new(""), "12a").is_err());
    }
}
