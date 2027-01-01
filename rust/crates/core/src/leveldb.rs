//! Bedrock dünyasının veritabanı (Mojang'ın LevelDB'si, `worlds/<dünya>/db`): okuma ve tek anahtar yazma.
//!
//! Kilit alınmaz; okuma çalışan sunucuda da güvenlidir (tablolar hiç değişmez, günlüğün yarım kalan sonu atlanır) ama en
//! son kaydedilen hâli görür. `put` yalnızca sunucu kapalıyken kullanılır. Tabloların yalnızca aranan aralığa düşen
//! blokları okunur: dünya kaç GB olursa olsun oyuncular hızlıca bulunur.
use flate2::read::{DeflateDecoder, ZlibDecoder};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const BLOCK: usize = 32768;
const HEADER: usize = 7;
const MAGIC: u64 = 0xdb47_7524_8b80_fb57;
/// Açılmış hâliyle en büyük blok; bozuk dosya belleği doldurmasın.
const MAX_BLOCK: u64 = 256 * 1024 * 1024;

fn bad(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("LevelDB: {what}"))
}

// ------------------------------------------------------------------ sayılar
struct Cursor<'a>(&'a [u8]);

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> io::Result<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n).ok_or_else(|| bad("yarım kayıt"))?;
        self.0 = b;
        Ok(a)
    }

    fn varint(&mut self) -> io::Result<u64> {
        let mut out = 0u64;
        for shift in (0..64).step_by(7) {
            let b = self.take(1)?[0];
            out |= u64::from(b & 0x7f) << shift;
            if b & 0x80 == 0 {
                return Ok(out);
            }
        }
        Err(bad("geçersiz sayı"))
    }

    fn size(&mut self) -> io::Result<usize> {
        usize::try_from(self.varint()?).map_err(|_| bad("geçersiz uzunluk"))
    }

    /// Uzunluğu başında yazan bayt dizisi.
    fn slice(&mut self) -> io::Result<&'a [u8]> {
        let n = self.size()?;
        self.take(n)
    }

    fn u64(&mut self) -> io::Result<u64> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }

    fn u32(&mut self) -> io::Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
}

fn put_varint(out: &mut Vec<u8>, mut n: usize) {
    while n >= 0x80 {
        out.push(n as u8 | 0x80);
        n >>= 7;
    }
    out.push(n as u8);
}

/// CRC-32C; LevelDB'nin "maskelenmiş" biçimi.
fn checksum(parts: &[&[u8]]) -> u32 {
    let mut crc = !0u32;
    for b in parts.iter().flat_map(|p| p.iter()) {
        crc ^= u32::from(*b);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0x82f6_3b78 & (crc & 1).wrapping_neg());
        }
    }
    (!crc).rotate_right(15).wrapping_add(0xa282_ead8)
}

// ------------------------------------------------------------------ günlük (.log ve MANIFEST)
/// Mantıksal kayıtlar ve son sağlam kaydın bittiği yer.
fn records(data: &[u8]) -> (Vec<Vec<u8>>, usize) {
    let (mut out, mut part, mut pos, mut good) = (Vec::new(), None::<Vec<u8>>, 0, 0);
    while pos + HEADER <= data.len() {
        let left = BLOCK - pos % BLOCK;
        if left < HEADER {
            pos += left;
            continue;
        }
        let size = usize::from(u16::from_le_bytes([data[pos + 4], data[pos + 5]]));
        let kind = data[pos + 6];
        if kind == 0 && size == 0 {
            pos += left; // bloğun kalanı boş
            continue;
        }
        let end = pos + HEADER + size;
        if end > data.len() || HEADER + size > left {
            break;
        }
        let body = &data[pos + HEADER..end];
        let sum = u32::from_le_bytes(data[pos..pos + 4].try_into().unwrap());
        if sum != checksum(&[&[kind], body]) {
            pos += left; // LevelDB de bozuk bloğun kalanını atlar
            part = None;
            continue;
        }
        (pos, good) = (end, end);
        match (kind, &mut part) {
            (1, _) => out.push(body.to_vec()),
            (2, _) => part = Some(body.to_vec()),
            (3, Some(p)) => p.extend(body),
            (4, Some(_)) => out.extend(part.take().map(|mut p| {
                p.extend(body);
                p
            })),
            _ => {}
        }
    }
    (out, good)
}

type Found = BTreeMap<Vec<u8>, (u64, Option<Vec<u8>>)>;

fn add(found: &mut Found, key: &[u8], seq: u64, value: Option<&[u8]>) {
    match found.get_mut(key) {
        Some(old) if old.0 > seq => {}
        Some(old) => *old = (seq, value.map(<[u8]>::to_vec)),
        None => {
            found.insert(key.to_vec(), (seq, value.map(<[u8]>::to_vec)));
        }
    }
}

/// Bir yazma grubunu işler; son sıra numarası.
fn apply(batch: &[u8], found: &mut Found) -> io::Result<u64> {
    let mut c = Cursor(batch);
    let (first, count) = (c.u64()?, c.u32()?);
    for i in 0..u64::from(count) {
        let kind = c.take(1)?[0];
        let key = c.slice()?;
        let value = if kind == 1 { Some(c.slice()?) } else { None };
        add(found, key, first + i, value);
    }
    Ok(first + u64::from(count.max(1)) - 1)
}

#[derive(Default)]
struct Manifest {
    log: Option<u64>,
    last_seq: u64,
    /// Geçerli tabloların numaraları; okunamadıysa yok.
    tables: Option<BTreeSet<u64>>,
}

fn manifest(dir: &Path) -> Manifest {
    read_manifest(dir).unwrap_or_default()
}

fn read_manifest(dir: &Path) -> io::Result<Manifest> {
    let name = fs::read_to_string(dir.join("CURRENT"))?;
    let name = name.trim();
    if name.contains(['/', '\\']) {
        return Err(bad("CURRENT"));
    }
    let (mut m, mut tables) = (Manifest::default(), BTreeSet::new());
    for rec in records(&fs::read(dir.join(name))?).0 {
        let mut c = Cursor(&rec);
        while !c.0.is_empty() {
            match c.varint()? {
                1 => drop(c.slice()?),
                2 => m.log = Some(c.varint()?),
                4 => m.last_seq = m.last_seq.max(c.varint()?),
                3 | 9 => drop(c.varint()?),
                5 => {
                    c.varint()?;
                    c.slice()?;
                }
                6 => {
                    c.varint()?;
                    tables.remove(&c.varint()?);
                }
                7 => {
                    c.varint()?;
                    tables.insert(c.varint()?);
                    c.varint()?;
                    c.slice()?;
                    c.slice()?;
                }
                _ => return Err(bad("MANIFEST")),
            }
        }
    }
    m.tables = Some(tables);
    Ok(m)
}

/// Klasördeki numaralı dosyalar, eskiden yeniye.
fn numbered(dir: &Path, ext: &[&str]) -> io::Result<BTreeMap<u64, PathBuf>> {
    let mut out = BTreeMap::new();
    for e in fs::read_dir(dir)? {
        let path = e?.path();
        let ok = path.extension().is_some_and(|x| ext.iter().any(|e| x == *e));
        if let Some(n) = path.file_stem().and_then(|s| s.to_str()?.parse().ok()).filter(|_| ok) {
            out.insert(n, path);
        }
    }
    Ok(out)
}

// ------------------------------------------------------------------ tablo (.ldb)
struct Table {
    file: File,
    /// (bloktaki en büyük anahtar, yer, boyut)
    index: Vec<(Vec<u8>, u64, usize)>,
}

fn block(file: &mut File, at: u64, size: usize) -> io::Result<Vec<u8>> {
    if size as u64 > MAX_BLOCK {
        return Err(bad("blok çok büyük"));
    }
    file.seek(SeekFrom::Start(at))?;
    let mut raw = vec![0; size + 1];
    file.read_exact(&mut raw)?;
    let kind = raw.pop().unwrap_or(0);
    let mut out = Vec::new();
    match kind {
        0 => return Ok(raw),
        2 => drop(ZlibDecoder::new(&raw[..]).take(MAX_BLOCK).read_to_end(&mut out)?),
        4 => drop(DeflateDecoder::new(&raw[..]).take(MAX_BLOCK).read_to_end(&mut out)?),
        _ => return Err(bad("desteklenmeyen sıkıştırma")),
    }
    Ok(out)
}

fn entries(block: &[u8], mut f: impl FnMut(&[u8], &[u8]) -> io::Result<()>) -> io::Result<()> {
    let n = block.len().checked_sub(4).ok_or_else(|| bad("boş blok"))?;
    let restarts = u32::from_le_bytes(block[n..].try_into().unwrap()) as usize;
    let end = n.checked_sub(restarts.saturating_mul(4)).ok_or_else(|| bad("bozuk blok"))?;
    let (mut c, mut key) = (Cursor(&block[..end]), Vec::new());
    while !c.0.is_empty() {
        let (shared, rest, value) = (c.size()?, c.size()?, c.size()?);
        if shared > key.len() {
            return Err(bad("bozuk anahtar"));
        }
        key.truncate(shared);
        key.extend(c.take(rest)?);
        f(&key, c.take(value)?)?;
    }
    Ok(())
}

/// İç anahtar = kullanıcı anahtarı + 8 bayt (sıra numarası ve tür).
fn split(ikey: &[u8]) -> io::Result<(&[u8], u64, bool)> {
    let n = ikey.len().checked_sub(8).ok_or_else(|| bad("kısa anahtar"))?;
    let tag = u64::from_le_bytes(ikey[n..].try_into().unwrap());
    Ok((&ikey[..n], tag >> 8, tag & 0xff == 1))
}

impl Table {
    fn open(path: &Path) -> io::Result<Self> {
        let mut file = File::open(path)?;
        file.seek(SeekFrom::End(-48))?;
        let mut foot = [0; 48];
        file.read_exact(&mut foot)?;
        if u64::from_le_bytes(foot[40..].try_into().unwrap()) != MAGIC {
            return Err(bad("tablo imzası yok"));
        }
        let mut c = Cursor(&foot);
        c.varint()?;
        c.varint()?;
        let (at, size) = (c.varint()?, c.size()?);
        let (raw, mut index) = (block(&mut file, at, size)?, Vec::new());
        entries(&raw, |key, handle| {
            let mut c = Cursor(handle);
            index.push((split(key)?.0.to_vec(), c.varint()?, c.size()?));
            Ok(())
        })?;
        Ok(Self { file, index })
    }

    fn scan(&mut self, prefix: &[u8], skip: &[u8], found: &mut Found) -> io::Result<()> {
        let first = self.index.partition_point(|(last, ..)| last.as_slice() < prefix);
        for i in first..self.index.len() {
            let (_, at, size) = self.index[i];
            let before = i.checked_sub(1).map(|j| self.index[j].0.as_slice());
            if before.is_some_and(|k| k > prefix && !k.starts_with(prefix)) {
                break;
            }
            // blok bütünüyle atlanacak aralıktaysa okunmaz
            let inside = |k: &[u8]| !skip.is_empty() && k.starts_with(skip);
            if before.is_some_and(inside) && inside(&self.index[i].0) {
                continue;
            }
            entries(&block(&mut self.file, at, size)?, |ikey, value| {
                let (key, seq, live) = split(ikey)?;
                if key.starts_with(prefix) && !inside(key) {
                    add(found, key, seq, live.then_some(value));
                }
                Ok(())
            })?;
        }
        Ok(())
    }
}

// ------------------------------------------------------------------ dışarıya
pub struct LevelDb {
    tables: Vec<Table>,
    logs: Found,
}

impl LevelDb {
    pub fn open(dir: &Path) -> io::Result<Self> {
        // sunucu çalışırken tablolar birleştirilip silinebilir: liste yeniden okunur
        let mut last = Self::try_open(dir);
        for _ in 0..3 {
            if last.as_ref().is_err_and(|e| e.kind() == io::ErrorKind::NotFound) {
                last = Self::try_open(dir);
            }
        }
        last
    }

    fn try_open(dir: &Path) -> io::Result<Self> {
        let m = manifest(dir);
        let mut tables = Vec::new();
        for (n, path) in numbered(dir, &["ldb", "sst"])? {
            if m.tables.as_ref().is_none_or(|t| t.contains(&n)) {
                tables.push(Table::open(&path)?);
            }
        }
        let mut logs = Found::new();
        for (n, path) in numbered(dir, &["log"])? {
            if m.log.is_none_or(|min| n >= min) {
                for rec in records(&fs::read(path)?).0 {
                    if apply(&rec, &mut logs).is_err() {
                        break;
                    }
                }
            }
        }
        Ok(Self { tables, logs })
    }

    /// `prefix` ile başlayan kayıtlar; `skip` ile başlayanlar (boş değilse) atlanır.
    pub fn scan(&mut self, prefix: &[u8], skip: &[u8]) -> io::Result<BTreeMap<Vec<u8>, Vec<u8>>> {
        let mut found = Found::new();
        for t in &mut self.tables {
            t.scan(prefix, skip, &mut found)?;
        }
        for (k, (seq, v)) in self.logs.range(prefix.to_vec()..).take_while(|(k, _)| k.starts_with(prefix)) {
            if skip.is_empty() || !k.starts_with(skip) {
                add(&mut found, k, *seq, v.as_deref());
            }
        }
        Ok(found.into_iter().filter_map(|(k, (_, v))| Some((k, v?))).collect())
    }

    pub fn get(&mut self, key: &[u8]) -> io::Result<Option<Vec<u8>>> {
        Ok(self.scan(key, &[])?.remove(key))
    }
}

/// Anahtarı, güncel günlük dosyasının sonuna eklenen yeni bir yazma grubuyla yazar. Yalnızca sunucu KAPALIYKEN.
pub fn put(dir: &Path, key: &[u8], value: &[u8]) -> io::Result<()> {
    let m = manifest(dir);
    let logs = numbered(dir, &["log"])?;
    let (_, path) = match m.log {
        Some(n) => logs.range(n..).next_back(),
        None => logs.iter().next_back(),
    }
    .ok_or_else(|| bad("günlük dosyası yok"))?;
    let (data, mut seq) = (fs::read(path)?, m.last_seq);
    let (recs, good) = records(&data);
    for rec in recs {
        seq = seq.max(apply(&rec, &mut Found::new())?);
    }
    let mut batch = [(seq + 1).to_le_bytes().as_slice(), &1u32.to_le_bytes(), &[1]].concat();
    for part in [key, value] {
        put_varint(&mut batch, part.len());
        batch.extend(part);
    }
    let mut pos = data.len();
    let mut out = Vec::new();
    if good < pos {
        // yarım kalmış kaydın hemen arkasına yazılan okunamaz: sonraki bloğa geçilir
        out.resize(pos.next_multiple_of(BLOCK) - pos, 0);
        pos = pos.next_multiple_of(BLOCK);
    }
    let (mut rest, mut first) = (&batch[..], true);
    loop {
        let mut left = BLOCK - pos % BLOCK;
        if left < HEADER {
            out.resize(out.len() + left, 0);
            pos += left;
            left = BLOCK;
        }
        let (body, next) = rest.split_at(rest.len().min(left - HEADER));
        rest = next;
        let kind = match (first, rest.is_empty()) {
            (true, true) => 1u8,
            (true, false) => 2,
            (false, false) => 3,
            (false, true) => 4,
        };
        out.extend(checksum(&[&[kind], body]).to_le_bytes());
        out.extend((body.len() as u16).to_le_bytes());
        out.push(kind);
        out.extend(body);
        pos += HEADER + body.len();
        first = false;
        if rest.is_empty() {
            break;
        }
    }
    let mut f = OpenOptions::new().append(true).open(path)?;
    let done = f.write_all(&out).and_then(|()| f.sync_all());
    if done.is_err() {
        let _ = f.set_len(data.len() as u64);
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_matches_the_standard() {
        // CRC-32C("123456789") = 0xe3069283
        assert_eq!(checksum(&[b"12345", b"6789"]), 0xe306_9283u32.rotate_right(15).wrapping_add(0xa282_ead8));
    }

    #[test]
    fn writes_survive_block_edges_and_torn_tails() {
        let d = tempfile::tempdir().unwrap();
        let log = d.path().join("000003.log");
        fs::write(&log, "").unwrap();
        for (i, size) in [(1, 10), (2, 32740), (3, 1), (4, 100_000), (1, 5)] {
            put(d.path(), format!("player_{i}").as_bytes(), &vec![i; size]).unwrap();
        }
        let mut raw = fs::read(&log).unwrap();
        raw.extend([1, 2, 3, 4, 200, 0, 1, 9]); // yarım kayıt
        fs::write(&log, &raw).unwrap();
        put(d.path(), b"player_server_x", b"son").unwrap();
        let mut db = LevelDb::open(d.path()).unwrap();
        let got = db.scan(b"player_", b"").unwrap();
        let sizes: Vec<usize> = got.values().map(Vec::len).collect();
        assert_eq!(sizes, [5, 32740, 1, 100_000, 3]);
        assert_eq!(db.scan(b"player_", b"player_server_").unwrap().len(), 4);
        assert_eq!(db.get(b"player_server_x").unwrap().unwrap(), b"son");
        assert!(db.get(b"player_").unwrap().is_none());
    }
}
