//! Yapılandırma editörünün dosya işleri (core/configedit.py): ayar dosyalarını bulma, okuma, yedekleyip kaydetme ve
//! biçim denetimi. İçerik yeniden biçimlendirilmez; yorumlar, sıra, satır sonu ve kodlama olduğu gibi kalır.
use crate::error::Text;
use crate::scheduler::local_now;
use crate::util::write_atomic;
use crate::{Error, Result};
use libyaml_safer::{Encoding, EventData, Mark, Parser, ScalarStyle};
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::UNIX_EPOCH;

pub const MAX_SIZE: u64 = 2 * 1024 * 1024;
const MAX_FILES: usize = 2000;
const MAX_DEPTH: usize = 4;
const KEEP_BACKUPS: usize = 50;
const SKIP: [&str; 27] = [
    "logs",
    "backups",
    "libraries",
    "cache",
    "crash-reports",
    "versions",
    "node_modules",
    "web",
    "bluemap",
    "dynmap",
    "spypaper_guard",
    "debug",
    "local",
    "spark",
    "data",
    "datapacks",
    "playerdata",
    "stats",
    "advancements",
    "region",
    "entities",
    "poi",
    "DIM-1",
    "DIM1",
    "java",
    "spypaper_deleted_players",
    "spypaper_deleted_files",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Yaml,
    Toml,
    Json,
    Properties,
    /// Biçimi denetlenmez.
    Text,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Yaml => "yaml",
            Kind::Toml => "toml",
            Kind::Json => "json",
            Kind::Properties => "properties",
            Kind::Text => "text",
        }
    }
}

/// Ayar dosyası değilse `None`.
pub fn kind_of(name: &str) -> Option<Kind> {
    Some(match name.rsplit_once('.')?.1.to_lowercase().as_str() {
        "yml" | "yaml" => Kind::Yaml,
        "toml" => Kind::Toml,
        "json" | "mcmeta" => Kind::Json,
        "properties" => Kind::Properties,
        "json5" | "conf" | "cfg" | "ini" | "txt" | "hocon" | "snbt" | "lang" => Kind::Text,
        _ => return None,
    })
}

/// Sunucu klasörünün içindeki var olan bir yol; dışını gösteriyorsa (`..`, kısayol) hata.
pub fn inside(root: &Path, rel: &str) -> Result<PathBuf> {
    let outside = || Error::new("Bu konum sunucu klasörünün dışında: {path}").with("path", rel);
    let missing = |e: std::io::Error| Error::new("Dosya açılamadı: {error}").with("error", e);
    if !Path::new(rel).components().all(|c| matches!(c, std::path::Component::Normal(_))) {
        return Err(outside());
    }
    let path = rel.split('/').fold(root.to_owned(), |p, part| p.join(part)); // Windows'ta hep \ olsun
    let (r, p) = (root.canonicalize().map_err(missing)?, path.canonicalize().map_err(missing)?);
    if p == r || !p.starts_with(&r) {
        return Err(outside());
    }
    Ok(path)
}

fn names(dir: &Path) -> Vec<(String, bool)> {
    let read = fs::read_dir(dir).into_iter().flatten().flatten();
    // klasör kısayollarına girilmez
    let mut v: Vec<(String, bool)> =
        read.filter_map(|e| Some((e.file_name().into_string().ok()?, e.file_type().ok()?.is_dir()))).collect();
    v.sort();
    v
}

/// Sunucu klasöründeki ayar dosyaları (`/` ile): önce kök, sonra config, diğerleri, plugins ve mods.
pub fn list(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    walk(root, "", 0, &mut out);
    let order = |p: &str| match p.split_once('/').map(|x| x.0) {
        None => 0,
        Some("config") => 1,
        Some("plugins") => 3,
        Some("mods") => 4,
        Some("defaultconfigs") => 5,
        Some(_) => 2,
    };
    out.sort_by_cached_key(|p| (order(p), p.to_lowercase()));
    out
}

fn walk(dir: &Path, rel: &str, depth: usize, out: &mut Vec<String>) {
    for (name, is_dir) in names(dir) {
        if out.len() >= MAX_FILES {
            return;
        }
        let (path, here) = (dir.join(&name), format!("{rel}{name}"));
        if !is_dir {
            if kind_of(&name).is_some() && fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() <= MAX_SIZE) {
                out.push(here);
            }
        } else if path.join("level.dat").is_file() {
            // dünya klasörünün yalnızca kendisindeki paper-world.yml gibi ayarlar
            let yaml = names(&path).into_iter().filter(|(n, d)| !d && kind_of(n) == Some(Kind::Yaml));
            out.extend(yaml.map(|(n, _)| format!("{here}/{n}")));
        } else if depth < MAX_DEPTH && !SKIP.contains(&name.as_str()) && !name.starts_with('.') {
            walk(&path, &format!("{here}/"), depth + 1, out);
        }
    }
}

// ------------------------------------------------------------------ okuma / yazma
pub struct File {
    pub text: String,
    /// Dosyanın o anki hâlini tanıtan damga: kaydederken başka bir program araya girmiş mi diye bakılır.
    pub stamp: String,
}

struct Format {
    crlf: bool,
    bom: bool,
    latin1: bool,
}

fn stamp(path: &Path) -> std::io::Result<String> {
    let m = fs::metadata(path)?;
    let t = m.modified()?.duration_since(UNIX_EPOCH).unwrap_or_default();
    Ok(format!("{}.{:09}-{}", t.as_secs(), t.subsec_nanos(), m.len()))
}

fn decode(raw: &[u8]) -> (String, Format) {
    let bom = raw.starts_with(b"\xef\xbb\xbf");
    let body = if bom { &raw[3..] } else { raw };
    let (text, latin1) = match std::str::from_utf8(body) {
        Ok(t) => (t.to_owned(), false),
        Err(_) => (body.iter().map(|b| char::from(*b)).collect(), true),
    };
    (text.replace("\r\n", "\n"), Format { crlf: text.contains("\r\n"), bom, latin1 })
}

fn load(path: &Path) -> Result<Vec<u8>> {
    let fail = |e: std::io::Error| Error::new("Dosya açılamadı: {error}").with("error", e);
    let mut raw = Vec::new();
    fs::File::open(path).and_then(|f| f.take(MAX_SIZE + 1).read_to_end(&mut raw)).map_err(fail)?;
    if raw.len() as u64 > MAX_SIZE {
        return Err(Error::new("Dosya çok büyük (en fazla 2 MB)."));
    }
    if raw[..raw.len().min(4096)].contains(&0) {
        return Err(Error::new("Bu dosya metin değil."));
    }
    Ok(raw)
}

pub fn read(root: &Path, rel: &str) -> Result<File> {
    let path = inside(root, rel)?;
    let stamp = stamp(&path).unwrap_or_default();
    Ok(File { text: decode(&load(&path)?).0, stamp })
}

/// Kaydeder; eski hâli `backups/configs/<tarih>/` altına kopyalanır. `seen` dosyanın açıldığı andaki damgadır: dosya o
/// zamandan beri değiştiyse yazmaz ve `None` döner. Boşsa bakılmaz. Yeni damgayı döndürür.
pub fn save(root: &Path, rel: &str, text: &str, seen: &str) -> Result<Option<String>> {
    let path = inside(root, rel)?;
    let fail = |e: std::io::Error| Error::new("Kaydedilemedi: {error}").with("error", e);
    if !seen.is_empty() && stamp(&path).map_err(fail)? != seen {
        return Ok(None);
    }
    let (_, f) = decode(&load(&path)?);
    backup(root, &path, rel).map_err(fail)?;
    let mut text = text.replace("\r\n", "\n");
    if f.crlf {
        text = text.replace('\n', "\r\n");
    }
    let bytes = if f.latin1 && text.chars().all(|c| u32::from(c) < 256) {
        text.chars().map(|c| c as u8).collect()
    } else {
        [if f.bom { &b"\xef\xbb\xbf"[..] } else { b"" }, text.as_bytes()].concat()
    };
    write_atomic(&path, &bytes).map_err(fail)?;
    stamp(&path).map(Some).map_err(fail)
}

fn backup_root(root: &Path) -> PathBuf {
    root.join("backups").join("configs")
}

fn backup(root: &Path, path: &Path, rel: &str) -> std::io::Result<()> {
    let base = backup_root(root);
    let dest = base.join(local_now().format("%Y%m%d_%H%M%S").to_string()).join(rel);
    if !dest.exists() {
        fs::create_dir_all(dest.parent().unwrap())?;
        fs::copy(path, dest)?;
    }
    let dirs: Vec<String> = names(&base).into_iter().filter(|(_, d)| *d).map(|(n, _)| n).collect();
    for d in &dirs[..dirs.len().saturating_sub(KEEP_BACKUPS)] {
        let _ = fs::remove_dir_all(base.join(d));
    }
    Ok(())
}

/// Dosyanın yedeklerinin zamanları ("20270102_001500"), yeniden eskiye.
pub fn backups_of(root: &Path, rel: &str) -> Vec<String> {
    let base = backup_root(root);
    let mut v: Vec<String> =
        names(&base).into_iter().map(|(n, _)| n).filter(|n| base.join(n).join(rel).is_file()).collect();
    v.reverse();
    v
}

pub fn read_backup(root: &Path, when: &str, rel: &str) -> Result<String> {
    Ok(read(root, &format!("backups/configs/{}/{rel}", when.replace(['/', '\\'], "")))?.text)
}

// ------------------------------------------------------------------ denetim
#[derive(Debug, Clone, PartialEq)]
pub struct Problem {
    /// 1'den başlar; 0: bilinmiyor.
    pub line: usize,
    pub col: usize,
    /// Okuyucunun İngilizce iletisi.
    pub message: String,
    pub hint: Option<Text>,
}

/// Biçim hatası; yoksa `None`.
pub fn validate(kind: Kind, text: &str) -> Option<Problem> {
    match kind {
        Kind::Yaml => yaml(text).err(),
        Kind::Toml => toml_problem(text),
        Kind::Json => json(text),
        Kind::Properties | Kind::Text => None,
    }
}

const TAB: &str = "YAML'da sekme (Tab) kullanılamaz; girintide boşluk kullan.";

fn hint(message: &str) -> Option<Text> {
    let has = |w: &str| message.contains(w);
    let t = if has("tab character") {
        TAB
    } else if has("expected ',' or ']'") {
        "Köşeli parantez [ ] kapanmamış ya da öğeler arasında virgül eksik."
    } else if has("expected ',' or '}'") {
        "Süslü parantez { } kapanmamış ya da öğeler arasında virgül eksik."
    } else if has("did not find expected key") || has("expected '-' indicator") {
        "Girinti hatalı: bu satır üstündekilerle aynı hizada değil."
    } else if has("mapping values are not allowed") {
        "Bu satırda fazladan ':' var ya da girinti hatalı. Değer ':' içeriyorsa tırnak içine al."
    } else if has("could not find expected ':'") {
        "Bir anahtarın ':' işareti eksik ya da girinti hatalı."
    } else if has("quoted scalar") && has("unexpected end") {
        "Açılan tırnak kapanmamış."
    } else if has("unexpected end of stream") || has("expected node content") {
        "Dosya beklenmedik yerde bitti: kapanmamış tırnak ya da parantez olabilir."
    } else {
        return None;
    };
    Some(Text::new(t))
}

/// YAML 1.1'de metin olmayan (sayı, true/yes/null…) yalın değer.
static NOT_TEXT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(?:[-+]?[0-9][0-9_,.:xabcdef]*|true|false|yes|no|on|off|null|~)$").unwrap());

fn yaml(text: &str) -> std::result::Result<(), Problem> {
    let (chars, mut bytes) = (Lines::new(text), text.as_bytes());
    let mut parser = Parser::new();
    parser.set_input_string(&mut bytes);
    parser.set_encoding(Encoding::Utf8);
    let at = |m: Mark, message: String, hint: Option<Text>| Problem {
        line: m.line as usize + 1,
        col: m.column as usize + 1,
        message,
        hint,
    };
    /// Açık bir eşleme (anahtarları ve satırları) ya da dizi.
    enum Open {
        Map { seen: HashMap<(bool, String), u64>, key: bool },
        List,
    }
    let (mut open, mut scalars): (Vec<Open>, Vec<(Mark, Mark)>) = Default::default();
    let (mut anchors, mut docs) = (HashSet::new(), 0);
    loop {
        let e = match parser.parse() {
            Ok(e) => e,
            Err(e) => {
                let message = [e.context().unwrap_or(""), e.problem()].join(" ").trim().to_owned();
                let m = e.problem_mark().unwrap_or_default();
                let bad = chars.at(m).filter(|_| message.ends_with("cannot start any token"));
                let hint = match bad {
                    Some('\t') => Some(Text::new(TAB)),
                    Some(c) => Some(Text::new("'{c}' ile başlayan değeri tırnak içine al.").with("c", c)),
                    None => hint(&message),
                };
                return Err(at(m, message, hint));
            }
        };
        // eşlemede sıradaki öğe anahtar mı?
        let key = match open.last_mut() {
            Some(Open::Map { key, .. }) if !matches!(e.data, EventData::MappingEnd) => std::mem::replace(key, !*key),
            _ => false,
        };
        let (anchor, tag) = match &e.data {
            EventData::Scalar { anchor, tag, .. }
            | EventData::SequenceStart { anchor, tag, .. }
            | EventData::MappingStart { anchor, tag, .. } => (anchor.as_ref(), tag.as_ref()),
            _ => (None, None),
        };
        anchors.extend(anchor.cloned());
        if let Some(t) = tag.filter(|t| t.len() > 1 && !t.starts_with("tag:yaml.org,2002:")) {
            return Err(at(e.start_mark, format!("could not determine a constructor for the tag '{t}'"), None));
        }
        match e.data {
            EventData::StreamEnd => break,
            EventData::DocumentStart { .. } => {
                docs += 1;
                if docs > 1 {
                    let m = "expected a single document in the stream but found another document";
                    return Err(at(e.start_mark, m.into(), None));
                }
            }
            EventData::Alias { anchor } if !anchors.contains(&anchor) => {
                let hint = Text::new("Tanımsız bir takma ad (*) kullanılmış.");
                return Err(at(e.start_mark, format!("found undefined alias '{anchor}'"), Some(hint)));
            }
            EventData::Scalar { value, style, .. } => {
                let plain = style == ScalarStyle::Plain;
                if let (true, Some(Open::Map { seen, .. })) = (key && value != "<<", open.last_mut()) {
                    let id = (plain && NOT_TEXT.is_match(&value), value.clone());
                    if let Some(first) = seen.insert(id, e.start_mark.line) {
                        let hint = Text::new("Aynı anahtar iki kez yazılmış: {key} (ilki {line}. satırda).");
                        let hint = hint.with("key", &value).with("line", first + 1);
                        let m = format!("duplicate key '{value}' (first at line {})", first + 1);
                        return Err(at(e.start_mark, m, Some(hint)));
                    }
                }
                scalars.push((e.start_mark, e.end_mark));
            }
            EventData::SequenceStart { .. } => open.push(Open::List),
            EventData::MappingStart { .. } => open.push(Open::Map { seen: HashMap::new(), key: true }),
            EventData::SequenceEnd | EventData::MappingEnd => {
                open.pop();
            }
            _ => {}
        }
    }
    // libyaml satır içindeki sekmeleri hoş görür; sunucuların kullandığı SnakeYAML görmez
    match chars.stray_tab(&scalars) {
        Some((line, col)) => {
            let message = "found character '\\t' that cannot start any token".into();
            Err(Problem { line: line + 1, col: col + 1, message, hint: Some(Text::new(TAB)) })
        }
        None => Ok(()),
    }
}

struct Lines<'a>(Vec<&'a str>);

impl<'a> Lines<'a> {
    fn new(text: &'a str) -> Self {
        Self(text.split('\n').collect())
    }

    fn at(&self, m: Mark) -> Option<char> {
        self.0.get(m.line as usize)?.chars().nth(m.column as usize)
    }

    /// Değerlerin ve yorumların dışındaki ilk sekme.
    fn stray_tab(&self, scalars: &[(Mark, Mark)]) -> Option<(usize, usize)> {
        let mut from = 0;
        for (n, line) in self.0.iter().enumerate().filter(|(_, l)| l.contains('\t')) {
            while scalars.get(from).is_some_and(|s| (s.1.line as usize) < n) {
                from += 1;
            }
            let here = (n as u64, 0u64);
            let mut blank = true; // önceki karakter boşluk ya da satır başı
            for (col, c) in line.chars().enumerate() {
                let p = (here.0, col as u64);
                let near = scalars[from..].iter().take_while(|s| s.0.line as usize <= n);
                let quoted = near.into_iter().any(|(a, b)| (a.line, a.column) <= p && p < (b.line, b.column));
                if !quoted && c == '#' && blank {
                    break;
                }
                if !quoted && c == '\t' {
                    return Some((n, col));
                }
                blank = c == ' ' || c == '\t';
            }
        }
        None
    }
}

fn toml_problem(text: &str) -> Option<Problem> {
    let e = toml::from_str::<toml::Table>(text).err()?;
    let at = e.span().map(|s| s.start.min(text.len()));
    let before = at.map(|i| &text[..(0..=i).rev().find(|i| text.is_char_boundary(*i)).unwrap_or(0)]);
    let (line, col) = before.map_or((0, 0), |b| {
        let last = b.rsplit('\n').next().unwrap_or("");
        (b.matches('\n').count() + 1, last.chars().count() + 1)
    });
    let message = e.message().replace('\n', ", ");
    let hint = if message.contains("duplicate key") {
        Some("Aynı anahtar ya da tablo iki kez tanımlanmış.")
    } else if message.contains("value") || message.contains("string") {
        Some("Değer geçersiz ya da eksik (metinler tırnak içinde yazılır).")
    } else {
        None
    };
    Some(Problem { line, col, message, hint: hint.map(Text::new) })
}

fn json(text: &str) -> Option<Problem> {
    if text.trim().is_empty() {
        return None;
    }
    let e = serde_json::from_str::<serde::de::IgnoredAny>(text).err()?;
    let full = e.to_string();
    let message = full.split(" at line ").next().unwrap_or(&full).to_owned();
    let hint = if message.contains("trailing comma") || message.contains("key must be a string") {
        Some("JSON'da son öğeden sonra virgül olamaz ve anahtarlar çift tırnakla yazılır.")
    } else if message.starts_with("expected `,`") {
        Some("JSON'da öğeler arasında virgül eksik.")
    } else if message.contains("EOF") {
        Some("Dosya beklenmedik yerde bitti: kapanmamış tırnak ya da parantez olabilir.")
    } else if message.contains("expected value") || message.contains("expected ident") {
        Some("Değer geçersiz ya da eksik (metinler tırnak içinde yazılır).")
    } else {
        None
    };
    // satır sonunda fark edilen hata o satırındır
    let (line, col) = match (e.line(), e.column()) {
        (l, 0) if l > 1 => (l - 1, text.split('\n').nth(l - 2).map_or(0, |t| t.chars().count()).max(1)),
        (l, c) => (l, c.max(1)),
    };
    Some(Problem { line, col, message, hint: hint.map(Text::new) })
}
