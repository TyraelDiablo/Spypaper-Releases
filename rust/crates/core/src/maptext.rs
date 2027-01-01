//! Hazır haritaların içindeki yazılar (tabelalar, veri paketi mesajları) kurulurken panel diline çevrilir
//! (core/maptext.py). Çeviriler zip'te, level.dat'ın yanındaki `spypaper_texts.json`dadır:
//! `{"source": "tr", "texts": {"Bölüm #/#": {"en": "Stage #/#", …}}}`. `#` sayı yerine geçer; `$(ad)` gibi
//! değişkenleri ya da `#` sayısı tutmayan çeviri atlanır.
use crate::util::{read_text, write_atomic};
use flate2::{read::ZlibDecoder, write::ZlibEncoder, Compression};
use regex::{Captures, Regex};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::ops::Range;
use std::path::Path;
use std::sync::LazyLock;
use walkdir::WalkDir;

pub const FILE: &str = "spypaper_texts.json";

static VAR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\$\([A-Za-z0-9_]+\)").unwrap());
static NUM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d+").unwrap());
static CMD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"("?\btext"?\s*:\s*|\bset value )("(?:[^"\\]|\\.)*")"#).unwrap());

/// Haritanın kendi dilindeki metin -> istenen dil.
pub struct Table(HashMap<String, String>);

impl Table {
    pub fn new(data: &Value, lang: &str) -> Self {
        let lang = lang.to_lowercase().replace('-', "_");
        let mut all = HashMap::new();
        if lang == data["source"].as_str().unwrap_or("").to_lowercase() {
            return Self(all);
        }
        let vars = |s: &str| {
            let mut v: Vec<String> = VAR.find_iter(s).map(|m| m.as_str().to_owned()).collect();
            v.sort();
            (v, s.matches('#').count())
        };
        for (src, tr) in data["texts"].as_object().into_iter().flatten() {
            let Some(tr) = tr.as_object() else { continue };
            let find =
                |l: &str| tr.iter().find(|(k, v)| k.to_lowercase() == l && *v != "").and_then(|(_, v)| v.as_str());
            let v = find(&lang).or_else(|| find(lang.split('_').next().unwrap_or(""))).or_else(|| find("en"));
            if let Some(v) = v.filter(|v| vars(v) == vars(src)) {
                all.insert(src.clone(), v.to_owned());
            }
        }
        Self(all)
    }

    /// Önce aynen, sonra sayılar `#` sayılarak, sonra baştaki ve sondaki boşluklar korunarak aranır.
    pub fn get(&self, s: &str) -> Option<String> {
        if let Some(v) = self.0.get(s) {
            return Some(v.clone());
        }
        let nums: Vec<&str> = NUM.find_iter(s).map(|m| m.as_str()).collect();
        if !nums.is_empty() && !s.contains('#') {
            if let Some(v) = self.0.get(&*NUM.replace_all(s, "#")) {
                let mut left = nums.into_iter();
                return Some(v.split('#').enumerate().fold(String::new(), |out, (i, part)| {
                    out + if i == 0 { "" } else { left.next().unwrap_or("#") } + part
                }));
            }
        }
        let core = s.trim();
        if core.is_empty() || core == s {
            return None;
        }
        let at = s.len() - s.trim_start().len();
        self.get(core).map(|v| format!("{}{v}{}", &s[..at], &s[at + core.len()..]))
    }
}

/// `.mcfunction` içindeki `"text":"…"` ve `set value "…"` metinleri.
pub fn function(text: &str, t: &Table) -> String {
    let one = |c: &Captures| {
        let new = serde_json::from_str::<String>(&c[2]).ok().and_then(|s| t.get(&s));
        new.map_or_else(|| c[0].to_owned(), |v| format!("{}{}", &c[1], Value::from(v)))
    };
    CMD.replace_all(text, one).into_owned()
}

// ------------------------------------------------------------------ NBT: yalnızca metinler değişir, gerisi aynı kalır
/// Java'nın UTF-8'i: dört baytlık karakterler iki parçada yazılır.
fn java_utf8(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    for c in s.chars() {
        if (c as u32) < 0x10000 {
            out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
        } else {
            for u in c.encode_utf16(&mut [0; 2]) {
                out.extend([0xe0 | (*u >> 12) as u8, 0x80 | (*u >> 6 & 0x3f) as u8, 0x80 | (*u & 0x3f) as u8]);
            }
        }
    }
    out
}

struct Walk<'a> {
    data: &'a [u8],
    at: usize,
    table: &'a Table,
    edits: Vec<(Range<usize>, Vec<u8>)>,
}

impl Walk<'_> {
    fn take(&mut self, n: usize) -> Option<&[u8]> {
        let r = self.data.get(self.at..self.at.checked_add(n)?)?;
        self.at += n;
        Some(r)
    }

    fn short(&mut self) -> Option<usize> {
        self.take(2).map(|b| usize::from(u16::from_be_bytes([b[0], b[1]])))
    }

    fn count(&mut self) -> Option<usize> {
        self.take(4).map(|b| i32::from_be_bytes([b[0], b[1], b[2], b[3]]).max(0) as usize)
    }

    fn name(&mut self) -> Option<String> {
        let n = self.short()?;
        self.take(n).map(|b| String::from_utf8_lossy(b).into_owned())
    }

    fn tag(&mut self, kind: u8, name: &str, depth: u32) -> Option<()> {
        let fixed = |k: u8| [0, 1, 2, 4, 8, 4, 8].get(usize::from(k)).copied().filter(|n| *n > 0);
        if let Some(n) = fixed(kind) {
            return self.take(n).map(|_| ());
        }
        match kind {
            7 | 11 | 12 => {
                let n = self.count()?.checked_mul(if kind == 7 {
                    1
                } else if kind == 11 {
                    4
                } else {
                    8
                })?;
                self.take(n).map(|_| ())
            }
            8 => {
                let start = self.at;
                let n = self.short()?;
                let text = std::str::from_utf8(self.take(n)?).ok().map(str::to_owned);
                let wanted = text.filter(|_| name == "text" || name == "messages");
                if let Some(v) = wanted.and_then(|s| self.table.get(&s)).map(|v| java_utf8(&v)) {
                    let mut new = u16::try_from(v.len()).ok()?.to_be_bytes().to_vec();
                    new.extend(v);
                    self.edits.push((start..self.at, new));
                }
                Some(())
            }
            9 => {
                let inner = self.take(1)?[0];
                let n = self.count()?;
                if let Some(size) = fixed(inner) {
                    return self.take(size.checked_mul(n)?).map(|_| ());
                }
                if depth == 0 || (inner == 0 && n > 0) {
                    return None;
                }
                (0..n).try_for_each(|_| self.tag(inner, name, depth - 1))
            }
            10 => loop {
                let t = self.take(1)?[0];
                if t == 0 {
                    return Some(());
                }
                if depth == 0 {
                    return None;
                }
                let name = self.name()?;
                self.tag(t, &name, depth - 1)?;
            },
            _ => None,
        }
    }
}

/// Değişiklik yoksa `None`; veri bozuksa da dokunulmaz.
pub fn nbt(data: &[u8], table: &Table) -> Option<Vec<u8>> {
    let mut w = Walk { data, at: 0, table, edits: Vec::new() };
    let kind = w.take(1)?[0];
    w.name()?;
    w.tag(kind, "", 512)?;
    if w.edits.is_empty() {
        return None;
    }
    let (mut out, mut last) = (Vec::with_capacity(data.len()), 0);
    for (r, new) in w.edits {
        out.extend_from_slice(&data[last..r.start]);
        out.extend(new);
        last = r.end;
    }
    out.extend_from_slice(&data[last..]);
    Some(out)
}

/// Bölge dosyası (.mca); değişen parça yoksa ya da dosya beklenen biçimde değilse `None`.
pub fn region(data: &[u8], table: &Table) -> Option<Vec<u8>> {
    let mut chunks: Vec<(usize, Vec<u8>)> = Vec::new();
    let mut changed = false;
    for i in 0..1024 {
        let h = data.get(i * 4..i * 4 + 4)?;
        let at = (usize::from(h[0]) << 16 | usize::from(h[1]) << 8 | usize::from(h[2])) * 4096;
        if at == 0 {
            continue;
        }
        let n = u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?) as usize;
        let mut raw = data.get(at..at.checked_add(4)?.checked_add(n)?)?.to_vec();
        if raw.get(4) == Some(&2) {
            let mut all = Vec::new();
            ZlibDecoder::new(&raw[5..]).take(256 << 20).read_to_end(&mut all).ok()?;
            if let Some(new) = nbt(&all, table) {
                let mut z = ZlibEncoder::new(Vec::new(), Compression::default());
                let body = z.write_all(&new).and_then(|()| z.finish()).ok()?;
                raw = ((body.len() + 1) as u32).to_be_bytes().to_vec();
                raw.push(2);
                raw.extend(body);
                changed = true;
            }
        }
        chunks.push((i, raw));
    }
    if !changed {
        return None;
    }
    let mut head = vec![0; 4096];
    let (mut body, mut sector) = (Vec::new(), 2usize);
    for (i, raw) in chunks {
        let n = raw.len().div_ceil(4096);
        head[i * 4..i * 4 + 3].copy_from_slice(&(sector as u32).to_be_bytes()[1..]);
        head[i * 4 + 3] = u8::try_from(n).ok()?;
        body.extend(raw);
        body.resize((sector - 2 + n) * 4096, 0);
        sector += n;
    }
    head.extend_from_slice(data.get(4096..8192)?);
    head.extend(body);
    Some(head)
}

/// Dünya klasörünü çevirir; değişen dosya sayısı. Okunamayan dosya aynen kalır.
pub fn apply(world: &Path, lang: &str) -> usize {
    let file = world.join(FILE);
    let Ok(text) = read_text(&file) else { return 0 };
    let _ = fs::remove_file(&file);
    let table = Table::new(&serde_json::from_str(&text).unwrap_or_default(), lang);
    if table.0.is_empty() {
        return 0;
    }
    let change = |p: &Path| -> Option<Vec<u8>> {
        let ext = p.extension()?.to_str()?;
        let folder = p.parent()?.file_name()?.to_str()?;
        if ext == "mcfunction" {
            let old = String::from_utf8(fs::read(p).ok()?).ok()?;
            return Some(function(&old, &table)).filter(|n| *n != old).map(String::into_bytes);
        }
        (ext == "mca" && matches!(folder, "region" | "entities")).then(|| region(&fs::read(p).ok()?, &table)).flatten()
    };
    let files = WalkDir::new(world).into_iter().flatten().filter(|e| e.file_type().is_file());
    files.filter_map(|e| write_atomic(e.path(), &change(e.path())?).ok()).count()
}
