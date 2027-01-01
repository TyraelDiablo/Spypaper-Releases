//! NBT okuyucu: Java'nın büyük uçlu ve Bedrock'un küçük uçlu biçimi. Yalnızca okur.
//! Bozuk dosya çökmeye ya da aşırı belleğe yol açmaz: uzunluklar kalan veriyle, iç içe geçme `DEPTH` ile sınırlıdır.
use flate2::read::MultiGzDecoder;
use std::fs;
use std::io::{self, Read};
use std::path::Path;

/// Minecraft'ın kendi sınırı.
const DEPTH: u32 = 512;
/// Açılmış hâliyle en büyük dosya; oyuncu ve dünya ayar dosyaları bunun çok altındadır.
const LIMIT: u64 = 256 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub enum Tag {
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    Text(String),
    Bytes(Vec<i8>),
    Ints(Vec<i32>),
    Longs(Vec<i64>),
    List(Vec<Tag>),
    Compound(Vec<(String, Tag)>),
}

impl Tag {
    /// Alan; büyük/küçük harf sürümler arasında değişebildiği için tam eşleşme yoksa harf farkı gözetilmez.
    pub fn get(&self, key: &str) -> Option<&Tag> {
        let Tag::Compound(v) = self else { return None };
        let find = |same: &dyn Fn(&str) -> bool| v.iter().find(|(k, _)| same(k)).map(|(_, t)| t);
        find(&|k| k == key).or_else(|| find(&|k| k.eq_ignore_ascii_case(key)))
    }

    pub fn entries(&self) -> &[(String, Tag)] {
        match self {
            Tag::Compound(v) => v,
            _ => &[],
        }
    }

    pub fn list(&self) -> &[Tag] {
        match self {
            Tag::List(v) => v,
            _ => &[],
        }
    }

    pub fn text(&self) -> Option<&str> {
        match self {
            Tag::Text(s) => Some(s),
            _ => None,
        }
    }

    pub fn number(&self) -> Option<f64> {
        Some(match self {
            Tag::Byte(n) => f64::from(*n),
            Tag::Short(n) => f64::from(*n),
            Tag::Int(n) => f64::from(*n),
            Tag::Long(n) => *n as f64,
            Tag::Float(n) => f64::from(*n),
            Tag::Double(n) => *n,
            _ => return None,
        })
    }

    pub fn int(&self) -> Option<i64> {
        match self {
            Tag::Long(n) => Some(*n),
            t => t.number().map(|n| n as i64),
        }
    }
}

fn bad(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("NBT: {what}"))
}

struct Reader<'a> {
    data: &'a [u8],
    little: bool,
}

macro_rules! num {
    ($name:ident, $t:ty) => {
        fn $name(&mut self) -> io::Result<$t> {
            let b = self.take(std::mem::size_of::<$t>())?.try_into().unwrap();
            Ok(if self.little { <$t>::from_le_bytes(b) } else { <$t>::from_be_bytes(b) })
        }
    };
}

impl<'a> Reader<'a> {
    num!(i8, i8);
    num!(i16, i16);
    num!(u16, u16);
    num!(i32, i32);
    num!(i64, i64);
    num!(f32, f32);
    num!(f64, f64);

    fn take(&mut self, n: usize) -> io::Result<&'a [u8]> {
        let (a, b) = self.data.split_at_checked(n).ok_or_else(|| bad("dosya yarım"))?;
        self.data = b;
        Ok(a)
    }

    /// Eleman sayısı; her eleman en az `size` bayt tutar. Negatif uzunluk boş demektir.
    fn len(&mut self, size: usize) -> io::Result<usize> {
        let n = usize::try_from(self.i32()?).unwrap_or(0);
        if n.saturating_mul(size) > self.data.len() {
            return Err(bad("geçersiz uzunluk"));
        }
        Ok(n)
    }

    fn text(&mut self) -> io::Result<String> {
        let n = usize::from(self.u16()?);
        Ok(modified_utf8(self.take(n)?))
    }

    fn tag(&mut self, kind: i8, depth: u32) -> io::Result<Tag> {
        if depth > DEPTH {
            return Err(bad("çok derin"));
        }
        Ok(match kind {
            1 => Tag::Byte(self.i8()?),
            2 => Tag::Short(self.i16()?),
            3 => Tag::Int(self.i32()?),
            4 => Tag::Long(self.i64()?),
            5 => Tag::Float(self.f32()?),
            6 => Tag::Double(self.f64()?),
            7 => {
                let n = self.len(1)?;
                Tag::Bytes(self.take(n)?.iter().map(|b| *b as i8).collect())
            }
            8 => Tag::Text(self.text()?),
            9 => {
                let kind = self.i8()?;
                // boş listenin türü 0 olur; dolu listede 0 türü geçersizdir
                let n = self.len(usize::from(kind != 0))?;
                if kind == 0 {
                    return if n == 0 { Ok(Tag::List(Vec::new())) } else { Err(bad("türsüz liste")) };
                }
                Tag::List((0..n).map(|_| self.tag(kind, depth + 1)).collect::<io::Result<_>>()?)
            }
            10 => {
                let mut v = Vec::new();
                loop {
                    let kind = self.i8()?;
                    if kind == 0 {
                        return Ok(Tag::Compound(v));
                    }
                    let name = self.text()?;
                    v.push((name, self.tag(kind, depth + 1)?));
                }
            }
            11 => Tag::Ints((0..self.len(4)?).map(|_| self.i32()).collect::<io::Result<_>>()?),
            12 => Tag::Longs((0..self.len(8)?).map(|_| self.i64()).collect::<io::Result<_>>()?),
            _ => return Err(bad("bilinmeyen tür")),
        })
    }
}

/// Java'nın "modified UTF-8"i: U+0000 iki bayt, emoji gibi karakterler iki vekil (surrogate) olarak yazılır.
fn modified_utf8(b: &[u8]) -> String {
    if let Ok(s) = std::str::from_utf8(b) {
        return s.to_owned();
    }
    let at = |i: usize| b.get(i).map_or(0, |x| u16::from(*x & 0x3f));
    let (mut units, mut i) = (Vec::with_capacity(b.len()), 0);
    while i < b.len() {
        let c = u16::from(b[i]);
        let (unit, n) = match b[i] {
            0..=0x7f => (c, 1),
            0xc0..=0xdf => (((c & 0x1f) << 6) | at(i + 1), 2),
            0xe0..=0xef => (((c & 0x0f) << 12) | (at(i + 1) << 6) | at(i + 2), 3),
            _ => (0xfffd, 1),
        };
        units.push(unit);
        i += n;
    }
    String::from_utf16_lossy(&units)
}

/// Kök etiket (adı atılır).
pub fn parse(data: &[u8], little: bool) -> io::Result<Tag> {
    let mut r = Reader { data, little };
    let kind = r.i8()?;
    if kind != 10 {
        return Err(bad("kök etiket yok"));
    }
    r.text()?;
    r.tag(kind, 0)
}

/// Küçük uçlu kök bileşikteki sayısal alanları yerinde değiştirir; gerisi bayt bayt aynı kalır. Olmayan alan atlanır.
/// Yollar en çok iki parçalıdır: `["abilities", "build"]`.
pub fn patch_le(data: &[u8], changes: &[(&[&str], i64)]) -> io::Result<Vec<u8>> {
    let mut out = data.to_vec();
    let mut r = Reader { data, little: true };
    if r.i8()? != 10 {
        return Err(bad("kök etiket yok"));
    }
    r.text()?;
    patch(&mut r, &mut out, &mut Vec::new(), changes)?;
    Ok(out)
}

fn patch(r: &mut Reader, out: &mut [u8], path: &mut Vec<String>, changes: &[(&[&str], i64)]) -> io::Result<()> {
    loop {
        let kind = r.i8()?;
        if kind == 0 {
            return Ok(());
        }
        path.push(r.text()?);
        let at = out.len() - r.data.len();
        if kind == 10 && path.len() < 3 {
            patch(r, out, path, changes)?;
        } else {
            r.tag(kind, 0)?;
            if let Some((_, v)) = changes.iter().find(|(p, _)| p.iter().eq(path.iter())) {
                let mut put = |b: &[u8]| out[at..at + b.len()].copy_from_slice(b);
                match kind {
                    1 => put(&(*v as i8).to_le_bytes()),
                    2 => put(&(*v as i16).to_le_bytes()),
                    3 => put(&(*v as i32).to_le_bytes()),
                    4 => put(&v.to_le_bytes()),
                    5 => put(&(*v as f32).to_le_bytes()),
                    6 => put(&(*v as f64).to_le_bytes()),
                    _ => return Err(bad("sayı olmayan alan")),
                }
            }
        }
        path.pop();
    }
}

/// Java NBT dosyası; gzip'li ya da düz.
pub fn read_file(path: &Path) -> io::Result<Tag> {
    read(&fs::read(path)?)
}

pub(crate) fn read(raw: &[u8]) -> io::Result<Tag> {
    if !raw.starts_with(&[0x1f, 0x8b]) {
        return parse(raw, false);
    }
    let mut data = Vec::new();
    MultiGzDecoder::new(raw).take(LIMIT).read_to_end(&mut data)?;
    parse(&data, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn broken_files_are_errors() {
        // {"a": [I; 2147483647 eleman]}: uzunluk yalan
        let lie = [10, 0, 0, 11, 0, 1, b'a', 0x7f, 0xff, 0xff, 0xff, 0, 0, 0, 1];
        assert!(parse(&lie, false).is_err());
        assert!(parse(&[], false).is_err());
        assert!(parse(&[10, 0, 0], false).is_err());
        assert!(parse(&[10, 0, 0, 9, 0, 1, b'l', 0, 0x7f, 0xff, 0xff, 0xff, 0], false).is_err());
        // iç içe 100 bin liste yığını taşırmaz
        let mut deep = vec![10, 0, 0, 9, 0, 0];
        (0..100_000).for_each(|_| deep.extend([9, 0, 0, 0, 1]));
        assert!(parse(&deep, false).is_err());
    }

    #[test]
    fn both_byte_orders_and_java_text() {
        let be = [
            10, 0, 0, 3, 0, 1, b'n', 0, 0, 1, 2, 8, 0, 1, b's', 0, 8, 0xc0, 0x80, 0xed, 0xa0, 0xbd, 0xed, 0xb8, 0x80, 0,
        ];
        let t = parse(&be, false).unwrap();
        assert_eq!(t.get("N").unwrap().int(), Some(258));
        assert_eq!(t.get("s").unwrap().text(), Some("\0😀"));
        let le = [10, 0, 0, 3, 1, 0, b'n', 2, 1, 0, 0, 0];
        assert_eq!(parse(&le, true).unwrap().get("n").unwrap().int(), Some(258));
    }
}
