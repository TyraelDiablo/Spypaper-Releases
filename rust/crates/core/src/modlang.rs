//! Mod ve eklenti dil dosyaları (core/modtrans.py): jar'ların içindeki İngilizce dosyaları bulur, çeviriyi jar'ın içine
//! hedef dilin dosyası olarak yazar.
//!
//! Aranan düzenler: `assets/<ad>/lang/en_us.json` (modlar), `lang/en.yml`, `messages/en_US.json` (eklentiler),
//! `locales/locale.json` + `locale_de.json`, `messages_en.yml`. Eklentiler dosyayı ilk açılışta `plugins/<Ad>/` altına
//! çıkarıp oradan okur; o klasör varsa çeviri oraya da yazılır.
use crate::content::fail;
use crate::error::{Error, Result};
use crate::util::write_atomic;
use libyaml_safer::{Encoding, EventData, Parser, ScalarStyle};
use regex::Regex;
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

type Jar = ZipArchive<fs::File>;
/// Düz dil tablosu: anahtar -> metin (sıralı).
pub type Texts = Map<String, Value>;

/// Dil dosyası en çok bu kadar büyük olabilir.
const MAX: u64 = 16 * 1024 * 1024;

macro_rules! re {
    ($name:ident, $text:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($text).unwrap());
    };
}
re!(MC, r"(?i)^assets/([^/]+)/lang/(en_us)\.json$");
re!(DIR, r"(?i)(^|/)(lang|langs|language|languages|locale|locales|messages|i18n|translations?|l10n)(/|$)");
re!(EN, r"(?i)^en([_-](us|gb))?$");
re!(EN_END, r"(?i)^(.+?)([_-])(en(?:[_-](?:us|gb))?)$");
re!(OTHER, r"(?i)^[a-z]{2}([_-][a-z]{2})?$");
re!(
    NOT_TEXT,
    r"(?x)^(?:|~|null|Null|NULL|=|yes|Yes|YES|no|No|NO|true|True|TRUE|false|False|FALSE|on|On|ON|off|Off|OFF
    |[-+]?0b[0-1_]+|[-+]?0[0-7_]+|[-+]?(?:0|[1-9][0-9_]*)|[-+]?0x[0-9a-fA-F_]+|[-+]?[1-9][0-9_]*(?::[0-5]?[0-9])+
    |[-+]?(?:[0-9][0-9_]*)\.[0-9_]*(?:[eE][-+][0-9]+)?|\.[0-9][0-9_]*(?:[eE][-+][0-9]+)?
    |[-+]?[0-9][0-9_]*(?::[0-5]?[0-9])+\.[0-9_]*|[-+]?\.(?:inf|Inf|INF)|\.(?:nan|NaN|NAN)
    |[0-9]{4}-[0-9]{1,2}-[0-9]{1,2}(?:(?:[Tt]|[\ \t]+)[0-9]{1,2}:[0-9]{2}:[0-9]{2}.*)?)$"
);
const BASE: [&str; 7] = ["locale", "messages", "message", "lang", "language", "strings", "translations"];

#[derive(Debug, Clone, PartialEq)]
enum Node {
    Text(String),
    /// Sayı, evet/hayır, boş: dosyada yazdığı gibi kalır.
    Raw(String),
    List(Vec<Node>),
    Map(Vec<(String, Node)>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Json,
    Yaml,
}

impl Format {
    fn of(name: &str) -> Option<Self> {
        match name.rsplit_once('.')?.1.to_ascii_lowercase().as_str() {
            "json" => Some(Self::Json),
            "yml" | "yaml" => Some(Self::Yaml),
            _ => None,
        }
    }
}

/// Jar'daki bir İngilizce dosya ve çevirisinin yeri.
#[derive(Debug, Clone)]
pub struct LangFile {
    pub en: String,
    pub target: String,
    pub format: Format,
    /// Minecraft dil dosyası: boş satırlar yazılmaz, oyun İngilizcesini gösterir.
    pub mc: bool,
    pub label: String,
}

#[derive(Debug, Clone)]
pub struct Mod {
    pub path: PathBuf,
    pub name: String,
    /// Eklentinin plugin.yml'deki adı.
    plugin: String,
    pub files: Vec<LangFile>,
    pub total: usize,
    pub missing: usize,
    pub error: String,
}

// ------------------------------------------------------------------ biçimler
fn from_json(v: Value) -> Node {
    match v {
        Value::String(s) => Node::Text(s),
        Value::Array(a) => Node::List(a.into_iter().map(from_json).collect()),
        Value::Object(o) => Node::Map(o.into_iter().map(|(k, v)| (k, from_json(v))).collect()),
        v => Node::Raw(v.to_string()),
    }
}

fn json(text: &str) -> Result<Node> {
    // bazı modlar yorum ve sondaki virgül içerir
    re!(NOTE, r"(?m)^\s*//[^\n]*");
    re!(COMMA, r",(\s*[}\]])");
    let v = serde_json::from_str(text)
        .or_else(|_| serde_json::from_str(&COMMA.replace_all(&NOTE.replace_all(text, ""), "$1")));
    v.map(from_json).map_err(fail)
}

fn yaml(text: &str) -> Result<Node> {
    enum Open {
        Map(Vec<(String, Node)>, Option<String>),
        List(Vec<Node>),
    }
    let mut bytes = text.as_bytes();
    let mut parser = Parser::new();
    parser.set_input_string(&mut bytes);
    parser.set_encoding(Encoding::Utf8);
    let mut anchors: HashMap<String, Node> = HashMap::new();
    let mut open: Vec<(Open, Option<String>)> = Vec::new();
    let mut copied = 0;
    loop {
        let (node, anchor) = match parser.parse().map_err(fail)?.data {
            EventData::StreamEnd => return Ok(Node::Map(Vec::new())),
            EventData::Scalar { anchor, value, style, tag, .. } => {
                let text = tag.as_deref() == Some("tag:yaml.org,2002:str");
                let raw = style == ScalarStyle::Plain && !text && NOT_TEXT.is_match(&value);
                (if raw { Node::Raw(value) } else { Node::Text(value) }, anchor)
            }
            EventData::Alias { anchor } => {
                copied += 1;
                if copied > 2000 {
                    return Err(fail(format!("{copied} aliases")));
                }
                let n = anchors.get(&anchor).ok_or_else(|| fail(format!("undefined alias '{anchor}'")))?;
                (n.clone(), None)
            }
            EventData::SequenceStart { anchor, .. } => {
                open.push((Open::List(Vec::new()), anchor));
                continue;
            }
            EventData::MappingStart { anchor, .. } => {
                open.push((Open::Map(Vec::new(), None), anchor));
                continue;
            }
            EventData::SequenceEnd | EventData::MappingEnd => match open.pop() {
                Some((Open::Map(m, _), a)) => (Node::Map(m), a),
                Some((Open::List(l), a)) => (Node::List(l), a),
                None => return Ok(Node::Map(Vec::new())),
            },
            _ => continue,
        };
        if let Some(a) = anchor {
            anchors.insert(a, node.clone());
        }
        match open.last_mut() {
            None => return Ok(node), // ilk belge yeter
            Some((Open::List(l), _)) => l.push(node),
            Some((Open::Map(m, key), _)) => match (key.take(), node) {
                (None, Node::Text(k) | Node::Raw(k)) => *key = Some(k),
                (None, _) => *key = Some(String::new()),
                (Some(k), Node::Map(from)) if k == "<<" => {
                    let old: HashSet<String> = m.iter().map(|(k, _)| k.clone()).collect();
                    m.extend(from.into_iter().filter(|(k, _)| !old.contains(k)));
                }
                (Some(k), node) => match m.iter_mut().find(|(o, _)| *o == k) {
                    Some((_, v)) => *v = node,
                    None => m.push((k, node)),
                },
            },
        }
    }
}

fn parse(data: &[u8], format: Format) -> Result<Node> {
    let text = String::from_utf8_lossy(data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data));
    match format {
        Format::Json => json(&text),
        Format::Yaml => yaml(&text),
    }
}

fn to_json(n: &Node) -> Value {
    match n {
        Node::Text(s) => s.as_str().into(),
        Node::Raw(s) => serde_json::from_str(s).unwrap_or(Value::Null),
        Node::List(l) => l.iter().map(to_json).collect(),
        Node::Map(m) => Value::Object(m.iter().map(|(k, v)| (k.clone(), to_json(v))).collect()),
    }
}

/// Metinler çift tırnaklı yazılır: JSON metni geçerli bir YAML metnidir.
fn to_yaml(n: &Node, depth: usize, out: &mut String) {
    re!(PLAIN, r"^[A-Za-z_][A-Za-z0-9_.-]*$");
    let quoted = |s: &str| Value::from(s).to_string();
    let pad = "  ".repeat(depth);
    match n {
        Node::Text(s) => *out += &format!(" {}\n", quoted(s)),
        Node::Raw(s) => *out += &format!(" {s}\n"),
        Node::List(l) if l.is_empty() => *out += " []\n",
        Node::Map(m) if m.is_empty() => *out += " {}\n",
        Node::List(l) => {
            out.push('\n');
            for x in l {
                *out += &format!("{pad}-");
                to_yaml(x, depth + 1, out);
            }
        }
        Node::Map(m) => {
            out.push('\n');
            for (k, v) in m {
                let plain = PLAIN.is_match(k) && !NOT_TEXT.is_match(k);
                let number = !k.is_empty() && k.bytes().all(|b| b.is_ascii_digit());
                *out += &format!("{pad}{}:", if plain || number { k.clone() } else { quoted(k) });
                to_yaml(v, depth + 1, out);
            }
        }
    }
}

fn write(n: &Node, format: Format) -> Vec<u8> {
    match format {
        Format::Json => serde_json::to_vec_pretty(&to_json(n)).expect("dil dosyası JSON'u"),
        Format::Yaml => {
            let mut out = String::new();
            to_yaml(n, 0, &mut out);
            out.trim_start_matches('\n').to_owned().into_bytes()
        }
    }
}

/// Bütün metinleri gezer; `visit(anahtar, metin)` yeni metin döndürürse yerine yazılır. Metin listesi tek metin sayılır.
fn walk(n: &mut Node, key: &str, visit: &mut dyn FnMut(&str, &str) -> Option<String>) {
    let Node::Map(m) = n else { return };
    for (k, v) in m {
        let key = if key.is_empty() { k.clone() } else { format!("{key}.{k}") };
        match v {
            Node::Text(s) => {
                if let Some(new) = visit(&key, s) {
                    *s = new;
                }
            }
            Node::List(l) if !l.is_empty() && l.iter().all(|x| matches!(x, Node::Text(_))) => {
                let lines: Vec<&str> =
                    l.iter().filter_map(|x| if let Node::Text(s) = x { Some(&**s) } else { None }).collect();
                if let Some(new) = visit(&key, &lines.join("\n")) {
                    *l = new.split('\n').map(|s| Node::Text(s.to_owned())).collect();
                }
            }
            Node::Map(_) => walk(v, &key, visit),
            _ => {}
        }
    }
}

fn texts(mut n: Node) -> Texts {
    let mut out = Texts::new();
    walk(&mut n, "", &mut |k, v| {
        out.insert(k.to_owned(), v.into());
        None
    });
    out
}

fn filled<'a>(t: &'a Texts, key: &str) -> Option<&'a str> {
    t.get(key).and_then(Value::as_str).filter(|s| !s.is_empty())
}

// ------------------------------------------------------------------ dosya adları
/// Hedef kodunu İngilizce adın yazımına uydurur: en_US -> tr_TR, en-us -> tr-tr, en -> tr.
fn styled(code: &str, like: &str) -> String {
    let (a, b) = code.split_once('_').unwrap_or((code, code));
    let Some((sep, rest)) = like.get(2..3).zip(like.get(3..)) else {
        return if matches!(a, "pt" | "zh") { code.to_owned() } else { a.to_owned() };
    };
    let upper = rest.chars().any(char::is_uppercase) && !rest.chars().any(char::is_lowercase);
    format!("{a}{sep}{}", if upper { b.to_uppercase() } else { b.to_owned() })
}

/// İngilizce dosyanın yolundan çevirisinin yolu; dil dosyası değilse `None`. `near`: aynı klasördeki adlar.
fn target(path: &str, lang: &str, near: &[&str]) -> Option<String> {
    let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
    let pre = if folder.is_empty() { String::new() } else { format!("{folder}/") };
    if MC.is_match(path) {
        return Some(format!("{pre}{}.json", styled(lang, &name[..5])));
    }
    Format::of(name)?;
    let (stem, ext) = name.rsplit_once('.')?;
    let in_dir = DIR.is_match(&format!("{folder}/"));
    let same_ext = |s: &str| s.rsplit_once('.').filter(|(_, e)| *e == ext).map(|(a, _)| a.to_owned());
    if EN.is_match(stem) {
        let other = |s: &&str| same_ext(s).is_some_and(|a| OTHER.is_match(&a) && !a.to_lowercase().starts_with("en"));
        return (in_dir || near.iter().any(other)).then(|| format!("{pre}{}.{ext}", styled(lang, stem)));
    }
    if let Some(m) = EN_END.captures(stem) {
        if in_dir || BASE.contains(&m[1].to_lowercase().as_str()) {
            return Some(format!("{pre}{}{}{}.{ext}", &m[1], &m[2], styled(lang, &m[3])));
        }
    }
    if BASE.contains(&stem.to_lowercase().as_str()) {
        // locale.json + locale_de.json, locale_pt_BR.json … -> locale_tr.json
        let head = format!("{}_", stem.to_lowercase());
        let codes: Vec<String> = near
            .iter()
            .filter_map(|s| same_ext(s))
            .filter(|s| s.to_lowercase().starts_with(&head))
            .filter_map(|s| s.get(head.len()..).map(str::to_owned))
            .collect();
        let like = codes.iter().find(|c| c.len() == 2).or(codes.first())?;
        return Some(format!("{pre}{stem}_{}.{ext}", styled(lang, like)));
    }
    None
}

// ------------------------------------------------------------------ jar
fn open(path: &Path) -> Result<Jar> {
    ZipArchive::new(fs::File::open(path).map_err(fail)?).map_err(fail)
}

fn entry(z: &mut Jar, name: &str) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    z.by_name(name).map_err(fail)?.take(MAX).read_to_end(&mut out).map_err(fail)?;
    Ok(out)
}

/// (görünen ad, eklentiyse plugin.yml'deki adı)
fn names(z: &mut Jar, fallback: &str) -> (String, String) {
    re!(DISPLAY, r#"displayName\s*=\s*"([^"]+)""#);
    re!(NAME, r#"(?m)^name:\s*['"]?([^'"\r\n]+)"#);
    let mut read = |n: &str| entry(z, n).ok().map(|d| String::from_utf8_lossy(&d).into_owned());
    for (file, at) in [("fabric.mod.json", "/name"), ("quilt.mod.json", "/quilt_loader/metadata/name")] {
        if let Some(t) = read(file) {
            let v: Value = serde_json::from_str(&t).unwrap_or_default();
            return (v.pointer(at).and_then(Value::as_str).unwrap_or(fallback).to_owned(), String::new());
        }
    }
    for file in ["META-INF/mods.toml", "META-INF/neoforge.mods.toml"] {
        if let Some(n) = read(file).and_then(|t| Some(DISPLAY.captures(&t)?[1].to_owned())) {
            return (n, String::new());
        }
    }
    for file in ["paper-plugin.yml", "plugin.yml", "bungee.yml"] {
        if let Some(n) = read(file).and_then(|t| Some(NAME.captures(&t)?[1].trim().to_owned())) {
            return (n.clone(), n);
        }
    }
    (fallback.to_owned(), String::new())
}

/// Yol parçaları düz adlardan mı oluşuyor ("..", "/" ve sürücü adı yok)?
fn inside(rel: &str) -> bool {
    Path::new(rel).components().all(|c| matches!(c, Component::Normal(_)))
}

impl Mod {
    pub fn jar(&self) -> String {
        self.path.file_name().unwrap_or_default().to_string_lossy().into_owned()
    }

    /// Dil dosyaları; okunamayan jar'da yalnızca `error` dolu olur.
    pub fn read(path: &Path, lang: &str) -> Self {
        let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let mut m = Self {
            path: path.to_owned(),
            name: stem.clone(),
            plugin: String::new(),
            files: Vec::new(),
            total: 0,
            missing: 0,
            error: String::new(),
        };
        if let Err(e) = m.find(&stem, lang) {
            m.error = e.to_string();
        }
        m
    }

    fn find(&mut self, stem: &str, lang: &str) -> Result<()> {
        let mut z = open(&self.path)?;
        (self.name, self.plugin) = names(&mut z, stem);
        let mut all: Vec<String> =
            z.file_names().filter(|n| !n.ends_with('/') && !n.starts_with("META-INF/")).map(str::to_owned).collect();
        all.sort();
        let mut near: HashMap<&str, Vec<&str>> = HashMap::new();
        for n in &all {
            let (d, f) = n.rsplit_once('/').unwrap_or(("", n));
            near.entry(d).or_default().push(f);
        }
        for n in &all {
            let (d, f) = n.rsplit_once('/').unwrap_or(("", n));
            let Some(target) = target(n, lang, &near[d]).filter(|t| t != n) else { continue };
            let Some(format) = Format::of(f) else { continue };
            let Ok(en) = entry(&mut z, n).and_then(|d| parse(&d, format)).map(texts) else { continue };
            if en.len() < 2 {
                continue; // dil dosyası değil (ör. tek ayarlı yapılandırma)
            }
            let mc = MC.captures(n);
            let label = mc.as_ref().map_or(n.as_str(), |c| c.get(1).unwrap().as_str()).to_owned();
            let file = LangFile { en: n.clone(), target, format, mc: mc.is_some(), label };
            let have = self.have(&mut z, &file);
            self.total += en.len();
            self.missing += en.iter().filter(|(k, v)| *v != "" && filled(&have, k).is_none()).count();
            self.files.push(file);
        }
        Ok(())
    }

    /// Eklentinin `plugins/<Ad>/` altına çıkardığı kopyanın yeri (klasörü varsa).
    pub fn copy(&self, f: &LangFile) -> Option<PathBuf> {
        let (folder, name) = f.target.rsplit_once('/').unwrap_or(("", &f.target));
        if self.plugin.is_empty() || self.plugin.contains(['/', '\\']) || !inside(&self.plugin) || !inside(folder) {
            return None;
        }
        let d = self.path.parent()?.join(&self.plugin).join(folder);
        d.is_dir().then(|| d.join(name))
    }

    /// Şu anki çeviri: önce eklentinin kopyası, yoksa jar'daki dosya.
    fn have(&self, z: &mut Jar, f: &LangFile) -> Texts {
        let own = self.copy(f).and_then(|p| fs::read(p).ok()).and_then(|d| parse(&d, f.format).ok());
        own.or_else(|| parse(&entry(z, &f.target).ok()?, f.format).ok()).map(texts).unwrap_or_default()
    }

    /// (İngilizce, çeviri)
    pub fn load(&self, f: &LangFile) -> Result<(Texts, Texts)> {
        let mut z = open(&self.path)?;
        let en = texts(parse(&entry(&mut z, &f.en)?, f.format)?);
        Ok((en, self.have(&mut z, f)))
    }

    /// Yazılacak dosya ve çevrilmiş satır sayısı. Eklentilerde boş satırlara İngilizcesi yazılır: çoğu eklenti eksik
    /// anahtarda hata verir.
    fn build(&self, z: &mut Jar, f: &LangFile, new: &Texts) -> Result<(Vec<u8>, usize)> {
        let mut root = parse(&entry(z, &f.en)?, f.format)?;
        let mut n = 0;
        if f.mc {
            let en = texts(root);
            let mut out: Texts = en.keys().filter_map(|k| Some((k.clone(), filled(new, k)?.into()))).collect();
            n = out.len();
            let have = self.have(z, f); // İngilizce dosyada olmayan eski çeviriler kaybolmasın
            out.extend(have.into_iter().filter(|(k, v)| !en.contains_key(k) && *v != ""));
            return Ok((write(&from_json(Value::Object(out)), f.format), n));
        }
        walk(&mut root, "", &mut |k, _| {
            let t = filled(new, k).map(str::to_owned);
            n += usize::from(t.is_some());
            t
        });
        Ok((write(&root, f.format), n))
    }

    fn backups(&self) -> PathBuf {
        let server = self.path.parent().and_then(Path::parent).unwrap_or(Path::new(""));
        server.join("backups").join("mods").join("orijinal")
    }

    /// Çeviriyi jar'ın içine (ve eklentinin kopyası varsa oraya da) yazar; çevrilmiş satır sayısını döndürür.
    pub fn save(&self, f: &LangFile, new: &Texts) -> Result<usize> {
        let io = |e: std::io::Error| fail(e);
        let mut z = open(&self.path)?;
        let (data, n) = self.build(&mut z, f, new)?;
        let backup = self.backups().join(self.jar());
        fs::create_dir_all(self.backups()).map_err(io)?;
        if !backup.exists() {
            fs::copy(&self.path, &backup).map_err(io)?;
        }
        let tmp = self.path.with_extension("jar.tmp");
        let done = (|| {
            let mut out = ZipWriter::new(fs::File::create(&tmp).map_err(io)?);
            for i in 0..z.len() {
                let e = z.by_index_raw(i).map_err(fail)?;
                if e.name() != f.target {
                    out.raw_copy_file(e).map_err(fail)?;
                }
            }
            out.start_file(&*f.target, SimpleFileOptions::default()).map_err(fail)?;
            out.write_all(&data).map_err(io)?;
            out.finish().map_err(fail)?.sync_all().map_err(io)?;
            drop(z);
            fs::rename(&tmp, &self.path).map_err(io)
        })();
        if done.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        done?;
        if let Some(copy) = self.copy(f) {
            let old = self.backups().join(&self.plugin);
            let old = old.join(copy.file_name().unwrap_or_default());
            if copy.exists() && !old.exists() {
                fs::create_dir_all(old.parent().unwrap_or(&old)).map_err(io)?;
                fs::copy(&copy, old).map_err(io)?;
            }
            write_atomic(&copy, &data).map_err(io)?;
        }
        Ok(n)
    }

    /// İngilizceyi ve çeviriyi `<folder>/<jar>/<dosya>/` altına düz JSON olarak çıkarır; yapılmış çalışmanın üstüne yazmaz.
    pub fn export(&self, f: &LangFile, folder: &Path) -> Result<PathBuf> {
        let (en, have) = self.load(f)?;
        let stem = self.path.file_stem().unwrap_or_default();
        let out = folder.join(stem).join(f.label.replace(['/', '\\', ':'], "_"));
        fs::create_dir_all(&out).map_err(fail)?;
        let file = |p: &str| {
            let name = p.rsplit('/').next().unwrap_or(p);
            out.join(format!("{}.json", name.rsplit_once('.').map_or(name, |n| n.0)))
        };
        let write = |to: &Path, t: &Texts| fs::write(to, serde_json::to_vec_pretty(t).expect("düz JSON")).map_err(fail);
        write(&file(&f.en), &en)?;
        let target = file(&f.target);
        if !target.exists() {
            let all = en.keys().map(|k| (k.clone(), filled(&have, k).unwrap_or("").into())).collect();
            write(&target, &all)?;
        }
        Ok(out)
    }

    /// İlk değişiklikten önceki jar'ı geri koyar; yedek yoksa `false`.
    pub fn restore(&self) -> Result<bool> {
        let b = self.backups().join(self.jar());
        if !b.is_file() {
            return Ok(false);
        }
        let tmp = self.path.with_extension("jar.tmp");
        fs::copy(b, &tmp).and_then(|_| fs::rename(&tmp, &self.path)).map_err(fail)?;
        Ok(true)
    }
}

/// Klasörlerdeki, dil dosyası olan jar'lar.
pub fn scan(folders: &[PathBuf], lang: &str) -> Vec<Mod> {
    let mut all: Vec<PathBuf> = Vec::new();
    for d in folders {
        let jar = |p: &PathBuf| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("jar")) && !all.contains(p);
        let mut v: Vec<PathBuf> =
            fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).filter(jar).collect();
        v.sort_by_key(|p| p.to_string_lossy().to_lowercase());
        all.extend(v);
    }
    all.iter().map(|p| Mod::read(p, lang)).filter(|m| !m.files.is_empty() || !m.error.is_empty()).collect()
}

/// Dışarıda hazırlanmış çeviri dosyası (JSON ya da YAML).
pub fn read_file(name: &str, text: &str) -> Result<Texts> {
    let format = Format::of(name).ok_or_else(|| Error::new("Dosya okunamadı."))?;
    parse(text.as_bytes(), format).map(texts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yaml_survives_a_round_trip() {
        let t = "a: \"x: #1\"\nn: 5\nyes: on\nbos:\n1: bir\nl:\n- a\n- 'b'\n\"ç d\": {e: f, g: []}\nk: &k {m: \"1\"}\nz: {<<: *k, o: |\n    iki\n    satır\n  }\n";
        let t = t.replace("z: {<<: *k, o: |\n    iki\n    satır\n  }\n", "z:\n  <<: *k\n  o: |\n    iki\n    satır\n");
        let n = yaml(&t).unwrap();
        assert_eq!(yaml(&String::from_utf8(write(&n, Format::Yaml)).unwrap()).unwrap(), n);
        let keys: Vec<String> = texts(n).into_iter().map(|(k, _)| k).collect();
        assert_eq!(keys, ["a", "1", "l", "ç d.e", "k.m", "z.m", "z.o"]);
        assert!(yaml("a: [").is_err() && yaml("a: *yok").is_err());
        assert_eq!(yaml("").unwrap(), Node::Map(vec![]));
    }

    #[test]
    fn a_jar_cannot_name_a_folder_outside() {
        let d = tempfile::tempdir().unwrap();
        let m = |plugin: &str| Mod {
            path: d.path().join("plugins/x.jar"),
            plugin: plugin.into(),
            ..Mod::read(Path::new("x"), "tr_tr")
        };
        fs::create_dir_all(d.path().join("plugins/Ad/lang")).unwrap();
        fs::create_dir_all(d.path().join("lang")).unwrap();
        let f = |t: &str| LangFile {
            en: String::new(),
            target: t.into(),
            format: Format::Yaml,
            mc: false,
            label: String::new(),
        };
        assert!(m("Ad").copy(&f("lang/tr.yml")).is_some());
        for (p, t) in
            [("..", "lang/tr.yml"), ("Ad/..", "lang/tr.yml"), ("Ad", "../../lang/tr.yml"), ("", "lang/tr.yml")]
        {
            assert_eq!(m(p).copy(&f(t)), None, "{p} {t}");
        }
    }
}
