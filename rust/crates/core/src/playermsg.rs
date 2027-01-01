//! Oyunculara giden Spypaper iletileri, olabildiğince oyuncunun kendi dilinde (core/playermsg.py).
//!
//! SpypaperMessages eklentisi kuruluysa metni eklenti oyuncunun diline göre seçer. Değilse uyarılar Minecraft'ın
//! çeviri bileşeniyle ("translate" + "fallback") gider: kaynak paketi yüklüyse oyuncunun, değilse panelin dilinde.
use crate::i18n::{Lang, Translator};
use crate::util::write_atomic;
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

/// Panel dili -> Minecraft'ın dil dosyaları (aynı çeviri birkaç bölgeye yazılır).
const LOCALES: [(&str, &[&str]); 16] = [
    ("tr", &["tr_tr"]),
    ("en", &["en_us", "en_gb", "en_ca", "en_au", "en_nz"]),
    ("de", &["de_de", "de_at", "de_ch"]),
    ("fr", &["fr_fr", "fr_ca"]),
    ("es", &["es_es", "es_mx", "es_ar", "es_cl", "es_ec", "es_uy", "es_ve"]),
    ("pt_BR", &["pt_br", "pt_pt"]),
    ("it", &["it_it"]),
    ("nl", &["nl_nl", "nl_be"]),
    ("pl", &["pl_pl"]),
    ("ru", &["ru_ru"]),
    ("uk", &["uk_ua"]),
    ("az", &["az_az"]),
    ("ja", &["ja_jp"]),
    ("ko", &["ko_kr"]),
    ("zh_CN", &["zh_cn"]),
    ("ar", &["ar_sa"]),
];

/// Spypaper'ın kendi eklentisi (kaynağı: `plugins/`); bot motoru da içindedir.
static PLUGIN: &[u8] = include_bytes!("../../../../src/ui/assets/plugins/SpypaperMessages.jar");

/// Minecraft dil kodu -> çeviri. `codes`: Türkçe dışındaki diller; yerleşik olmayanlar (Language Wizard'la yapılanlar)
/// aynı bölgede yerleşik olandan üstündür.
fn by_locale(codes: &[String], texts: &dyn Fn(&str) -> Vec<String>) -> std::collections::BTreeMap<String, Translator> {
    let mut out: std::collections::BTreeMap<String, Translator> = std::collections::BTreeMap::new();
    let built_in = |c: &str| LOCALES.iter().find(|(l, _)| *l == c).map(|(_, f)| *f);
    let (own, other): (Vec<&str>, Vec<&str>) =
        std::iter::once("tr").chain(codes.iter().map(String::as_str)).partition(|c| built_in(c).is_some());
    for c in own.into_iter().chain(other) {
        let t = Translator::build(c, texts);
        match built_in(c) {
            Some(files) => out.extend(files.iter().map(|f| ((*f).to_owned(), t.clone()))),
            None => drop(out.insert(c.to_lowercase(), t)),
        }
    }
    out
}

/// Eklentinin okuduğu tablo: dil, anahtar, metin.
fn table(codes: &[String], texts: &dyn Fn(&str) -> Vec<String>) -> String {
    let plain = |s: &str| s.replace(['\n', '\t'], " ");
    let line = |(loc, t): (&String, &Translator)| {
        MESSAGES.iter().map(|(k, tr)| format!("{loc}\tspypaper.{k}\t{}\n", plain(t.t(tr)))).collect::<String>()
    };
    by_locale(codes, texts).iter().map(line).collect()
}

/// Kaynak paketine giren dil dosyaları: eklenti yoksa uyarıları oyuncunun oyunu bunlardan çevirir.
pub fn pack_files(codes: &[String], texts: &dyn Fn(&str) -> Vec<String>) -> Vec<(String, Vec<u8>)> {
    let file = |(loc, t): (String, Translator)| {
        let all: serde_json::Map<String, Value> =
            MESSAGES.iter().map(|(k, tr)| (format!("spypaper.{k}"), t.t(tr).into())).collect();
        (format!("assets/spypaper/lang/{loc}.json"), Value::Object(all).to_string().into_bytes())
    };
    by_locale(codes, texts).into_iter().map(file).collect()
}

/// Eklentiyi kurar ya da bu sürümdekine yeniler; metinlerini de yazar. Sunucu kapalıyken çağrılır.
pub fn install_plugin(server: &Path, codes: &[String], texts: &dyn Fn(&str) -> Vec<String>) -> std::io::Result<()> {
    let (jar, folder) = (server.join("plugins").join(JAR), server.join("plugins").join("SpypaperMessages"));
    std::fs::create_dir_all(&folder)?;
    if std::fs::read(&jar).ok().as_deref() != Some(PLUGIN) {
        write_atomic(&jar, PLUGIN)?;
    }
    write_atomic(&folder.join("messages.tsv"), table(codes, texts).as_bytes())
}

pub fn remove_plugin(server: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(server.join("plugins").join(JAR)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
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
