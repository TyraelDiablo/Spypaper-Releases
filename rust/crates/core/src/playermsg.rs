//! Oyunculara giden Spypaper iletileri, olabildiğince oyuncunun kendi dilinde (core/playermsg.py).
//!
//! SpypaperMessages eklentisi kuruluysa metni eklenti oyuncunun diline göre seçer. Değilse uyarılar Minecraft'ın
//! çeviri bileşeniyle ("translate" + "fallback") gider: kaynak paketi yüklüyse oyuncunun, değilse panelin dilinde.
use crate::i18n::Lang;
use crate::ServerProcess;
use regex::Regex;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::LazyLock;

pub const JAR: &str = "SpypaperMessages.jar";

/// (anahtar, Türkçe kaynak metin). Anahtarlar eklentideki ve kaynak paketindekilerle aynıdır.
pub const MESSAGES: [(&str, &str); 15] = [
    ("guard.op_kick", "İzinsiz yönetici yetkisi algılandı."),
    ("guard.verify_kick", "Doğrulama başarısız: sunucunun kaynak paketi indirilmedi. Paketi kabul edip tekrar bağlan."),
    ("maint.kick", "Sunucu bakımda. Lütfen daha sonra tekrar dene."),
    ("maint.warn.600", "Sunucu 10 dakika içinde bakıma girecek."),
    ("maint.warn.300", "Sunucu 5 dakika içinde bakıma girecek."),
    ("maint.warn.60", "Sunucu 1 dakika içinde bakıma girecek."),
    ("maint.warn.10", "Sunucu 10 saniye içinde bakıma girecek!"),
    ("restart.warn.600", "Sunucu 10 dakika içinde yeniden başlatılacak."),
    ("restart.warn.300", "Sunucu 5 dakika içinde yeniden başlatılacak."),
    ("restart.warn.60", "Sunucu 1 dakika içinde yeniden başlatılacak."),
    ("restart.warn.10", "Sunucu 10 saniye içinde yeniden başlatılıyor!"),
    ("stop.warn.600", "Sunucu 10 dakika içinde kapanacak."),
    ("stop.warn.300", "Sunucu 5 dakika içinde kapanacak."),
    ("stop.warn.60", "Sunucu 1 dakika içinde kapanacak."),
    ("stop.warn.10", "Sunucu 10 saniye içinde kapanıyor!"),
];

static LOCALE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[SpypaperMessages\] locale (\w{1,16}) ([A-Za-z_]+)").unwrap());

/// `warn("restart", 60)` -> Türkçe kaynak metin.
pub fn warning(what: &str, seconds: u32) -> &'static str {
    let key = format!("{what}.warn.{seconds}");
    MESSAGES.iter().find(|(k, _)| *k == key).expect("tanımlı uyarı").1
}

fn key(text: &str) -> Option<String> {
    MESSAGES.iter().find(|(_, t)| *t == text).map(|(k, _)| format!("spypaper.{k}"))
}

/// `tellraw @a` gövdesi.
pub fn tellraw(text: &str, lang: &Lang) -> Value {
    let shown = lang.t(text);
    let mut body = match key(text) {
        Some(k) => json!({ "translate": k, "fallback": shown }),
        None => json!({ "text": shown }),
    };
    body["color"] = "yellow".into();
    json!([{ "text": "[!] ", "color": "red", "bold": true }, body])
}

pub fn plugin_installed(server_path: &Path) -> bool {
    server_path.join("plugins").join(JAR).exists()
}

/// Bütün oyunculara uyarı (geri sayım vb.). Sunucu kapalıysa bir şey yapmaz.
pub fn announce(server: &ServerProcess, text: &str, lang: &Lang) {
    let cmd = if server.is_bedrock() {
        let body = json!({ "rawtext": [{ "text": format!("§c§l[!] §r§e{}", lang.t(text)) }] });
        format!("tellraw @a {body}")
    } else {
        match key(text) {
            Some(k) if plugin_installed(&server.profile().path()) => format!("spypaper-say {k} {}", lang.t(text)),
            _ => format!("tellraw @a {}", tellraw(text, lang)),
        }
    };
    let _ = server.send(&cmd);
}

/// Oyuncuyu atar: eklenti varsa oyuncunun dilinde, yoksa panel dili + İngilizce.
pub fn kick(server: &ServerProcess, name: &str, text: &str, lang: &Lang) {
    // Bedrock oyuncu adlarında boşluk olabilir
    let name = if name.contains(' ') { format!("\"{}\"", name.replace('"', "")) } else { name.to_owned() };
    let tr = lang.get();
    let local = tr.t(text);
    let cmd = match (key(text), tr.english(text)) {
        (Some(k), _) if plugin_installed(&server.profile().path()) => format!("spypaper-kick {name} {k} {local}"),
        (_, Some(en)) if en != local => format!("kick {name} {local} / {en}"),
        _ => format!("kick {name} {local}"),
    };
    let _ = server.send(&cmd);
}

/// Eklentinin bildirdiği (oyuncu, oyun dili).
pub fn parse_locale(line: &str) -> Option<(String, String)> {
    LOCALE.captures(line).map(|c| (c[1].to_owned(), c[2].to_lowercase()))
}
