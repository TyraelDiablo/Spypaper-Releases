//! Programa gömülü dosyalar: web arayüzü (rust/ui) ve çeviriler (src/locales).
use include_dir::{include_dir, Dir};

pub static UI: Dir = include_dir!("$CARGO_MANIFEST_DIR/../../ui");
static LOCALES: Dir = include_dir!("$CARGO_MANIFEST_DIR/../../../src/locales");

pub fn locale(code: &str) -> Option<&'static str> {
    LOCALES.get_file(format!("{code}.json"))?.contents_utf8()
}

/// (içerik, MIME türü). `path` başında `/` olmadan, ör. "pages/console.js"; boşsa index.html.
pub fn file(path: &str) -> Option<(&'static [u8], &'static str)> {
    let path = if path.is_empty() { "index.html" } else { path };
    let f = UI.get_file(path)?;
    let mime = match path.rsplit('.').next().unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "svg" => "image/svg+xml",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    };
    Some((f.contents(), mime))
}
