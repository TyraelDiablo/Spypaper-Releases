//! Dünya temizliği: oyuncuların neredeyse hiç kalmadığı chunk'lar silinir, gidildiğinde yeniden oluşur (core/trim.py).
//!
//! Oyunun her chunk'ta tuttuğu InhabitedTime (oyuncuların orada geçirdiği toplam tick) okunur. Okunamayan chunk
//! (LZ4, ayrı dosyadaki büyük chunk) ve doğma noktasının çevresi silinmez. Sunucu kapalıyken [`crate::danger`] çağırır.
use crate::nbt::{self, Tag};
use crate::util::write_atomic;
use flate2::read::{GzDecoder, ZlibDecoder};
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

const SECTOR: usize = 4096;
const TICKS_PER_MINUTE: i64 = 20 * 60;
const SKIP: [&str; 6] = ["playerdata", "stats", "advancements", "datapacks", "data", "players"];

#[derive(Debug, Default)]
pub struct Plan {
    /// Bölge dosyası -> silinecek chunk'ların sırası (0-1023).
    files: Vec<(PathBuf, Vec<usize>)>,
    pub chunks: usize,
    pub total: usize,
    /// Açılacak yer (bayt, yaklaşık).
    pub free: u64,
}

/// Korunan alan: merkez ve yarıçap (blok).
#[derive(Debug, Clone, Copy)]
pub struct Keep {
    pub x: i64,
    pub z: i64,
    pub radius: i64,
}

/// Sektörleriyle bir chunk ve zaman damgası.
type Chunks = BTreeMap<usize, (Vec<u8>, [u8; 4])>;

fn number(b: &[u8]) -> usize {
    b.iter().fold(0, |n, x| n << 8 | usize::from(*x))
}

/// Dosya kısaysa ya da bir kayıt dosyanın dışını gösteriyorsa `None`: bozuk dosyaya dokunulmaz.
fn read(path: &Path) -> io::Result<Option<Chunks>> {
    let buf = fs::read(path)?;
    if buf.len() < 2 * SECTOR {
        return Ok(None);
    }
    let mut out = Chunks::new();
    for i in 0..1024 {
        let (at, n) = (number(&buf[i * 4..i * 4 + 3]), usize::from(buf[i * 4 + 3]));
        if at == 0 || n == 0 {
            continue;
        }
        let end = ((at + n) * SECTOR).min(buf.len()); // son sektör dosyada eksik bırakılmış olabilir
        let Some(raw) = buf.get(at * SECTOR..end).filter(|r| r.len() >= 5 && 4 + number(&r[..4]) <= r.len()) else {
            return Ok(None);
        };
        let stamp = &buf[SECTOR + i * 4..SECTOR + i * 4 + 4];
        out.insert(i, (raw.to_vec(), stamp.try_into().unwrap()));
    }
    Ok(Some(out))
}

/// Kalan chunk'larla dosyayı yeniden yazar; hiç kalmadıysa siler. Yeni boyut.
fn write(path: &Path, chunks: &Chunks) -> io::Result<u64> {
    if chunks.is_empty() {
        return fs::remove_file(path).map(|()| 0);
    }
    let mut out = vec![0; 2 * SECTOR];
    for (i, (raw, stamp)) in chunks {
        let (at, n) = (out.len() / SECTOR, raw.len().div_ceil(SECTOR));
        out[i * 4..i * 4 + 3].copy_from_slice(&(at as u32).to_be_bytes()[1..]);
        out[i * 4 + 3] = n as u8;
        out[SECTOR + i * 4..SECTOR + i * 4 + 4].copy_from_slice(stamp);
        out.extend_from_slice(raw);
        out.resize((at + n) * SECTOR, 0);
    }
    write_atomic(path, &out).map(|()| out.len() as u64)
}

/// Chunk'ın açılmış NBT verisi; LZ4 ve ayrı dosyadaki chunk okunmaz.
fn unpack(raw: &[u8]) -> Option<Vec<u8>> {
    let body = raw.get(5..4 + number(&raw[..4]))?;
    let mut data = Vec::new();
    match raw[4] {
        1 => GzDecoder::new(body).read_to_end(&mut data).ok()?,
        2 => ZlibDecoder::new(body).read_to_end(&mut data).ok()?,
        3 => body.take(u64::MAX).read_to_end(&mut data).ok()?,
        _ => return None,
    };
    Some(data)
}

/// Bölge dosyasındaki okunabilen chunk'ların NBT verisi.
pub(crate) fn chunks(path: &Path) -> impl Iterator<Item = Vec<u8>> {
    read(path).ok().flatten().unwrap_or_default().into_values().filter_map(|(raw, _)| unpack(&raw))
}

fn inhabited(raw: &[u8]) -> Option<i64> {
    const TAG: &[u8] = b"\x04\x00\x0dInhabitedTime";
    let data = unpack(raw)?;
    let at = data.windows(TAG.len()).position(|w| w == TAG)? + TAG.len();
    Some(i64::from_be_bytes(data.get(at..at + 8)?.try_into().unwrap()))
}

/// "r.-1.0.mca" -> (-1, 0)
fn region(name: &str) -> Option<(i64, i64)> {
    let (x, z) = name.strip_prefix("r.")?.strip_suffix(".mca")?.split_once('.')?;
    Some((x.parse().ok()?, z.parse().ok()?))
}

/// Dünyanın doğma noktası (x, z): 26.x'te `spawn.pos`, öncekilerde `SpawnX`/`SpawnZ`. Okunamazsa `None`.
pub fn spawn(level_dir: &Path) -> Option<(i64, i64)> {
    let root = nbt::read_file(&level_dir.join("level.dat")).ok()?;
    let data = root.get("Data")?;
    if let Some(Tag::Ints(p)) = data.get("spawn").and_then(|s| s.get("pos")) {
        return Some((i64::from(*p.first()?), i64::from(*p.get(2)?)));
    }
    Some((data.get("SpawnX")?.int()?, data.get("SpawnZ")?.int()?))
}

/// Silinecekleri bulur, hiçbir şeyi değiştirmez. `levels`: dünya klasörleri.
pub fn plan(levels: &[PathBuf], minutes: u32, keep: Keep, mut progress: impl FnMut(usize, usize)) -> Plan {
    let limit = i64::from(minutes) * TICKS_PER_MINUTE;
    let walk = |l: &PathBuf| {
        let inside =
            |e: &walkdir::DirEntry| !e.file_name().to_str().is_some_and(|n| SKIP.contains(&n)) || e.depth() == 0;
        WalkDir::new(l).sort_by_file_name().into_iter().filter_entry(inside).flatten().map(walkdir::DirEntry::into_path)
    };
    let in_region = |p: &PathBuf| p.parent().and_then(Path::file_name).is_some_and(|n| n == "region");
    let files: Vec<PathBuf> = levels.iter().flat_map(walk).filter(in_region).collect();
    let mut out = Plan::default();
    for (n, path) in files.iter().enumerate() {
        progress(n + 1, files.len());
        let Some((rx, rz)) = path.file_name().and_then(|f| f.to_str()).and_then(region) else { continue };
        let Ok(Some(chunks)) = read(path) else { continue };
        let mut drop = Vec::new();
        for (i, (raw, _)) in &chunks {
            out.total += 1;
            let at = |r: i64, c: usize| (r * 32 + c as i64) * 16 + 8;
            let (dx, dz) = (at(rx, i % 32) - keep.x, at(rz, i / 32) - keep.z);
            let near =
                dx.saturating_mul(dx).saturating_add(dz.saturating_mul(dz)) <= keep.radius.saturating_mul(keep.radius);
            if !near && inhabited(raw).is_some_and(|t| t < limit) {
                drop.push(*i);
                out.free += raw.len() as u64;
            }
        }
        if !drop.is_empty() {
            out.chunks += drop.len();
            out.files.push((path.clone(), drop));
        }
    }
    out
}

/// Planı uygular; aynı chunk'ların varlık ve ilgi noktası (entities, poi) kayıtları da gider. Kazanılan bayt.
pub fn apply(plan: &Plan, mut progress: impl FnMut(usize, usize)) -> io::Result<u64> {
    let mut saved = 0;
    for (n, (path, drop)) in plan.files.iter().enumerate() {
        let (Some(dim), Some(name)) = (path.parent().and_then(Path::parent), path.file_name()) else { continue };
        for kind in ["region", "entities", "poi"] {
            let file = dim.join(kind).join(name);
            let Some(mut chunks) = file.exists().then(|| read(&file)).transpose()?.flatten() else { continue };
            let before = fs::metadata(&file)?.len();
            let all = chunks.len();
            chunks.retain(|i, _| !drop.contains(i));
            if chunks.len() < all {
                saved += before.saturating_sub(write(&file, &chunks)?);
            }
        }
        progress(n + 1, plan.files.len());
    }
    Ok(saved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{write::ZlibEncoder, Compression};
    use std::io::Write;

    fn chunk(ticks: i64, size: usize) -> Vec<u8> {
        let mut z = ZlibEncoder::new(Vec::new(), Compression::none());
        z.write_all(&vec![7; size]).unwrap();
        z.write_all(b"\x04\x00\x0dInhabitedTime").unwrap();
        z.write_all(&ticks.to_be_bytes()).unwrap();
        let body = z.finish().unwrap();
        [&(body.len() as u32 + 1).to_be_bytes()[..], &[2], &body].concat()
    }

    #[test]
    fn only_untouched_far_chunks_go() {
        let d = tempfile::tempdir().unwrap();
        let dir = |k: &str| {
            let p = d.path().join("world").join(k);
            fs::create_dir_all(&p).unwrap();
            p
        };
        let (region, poi) = (dir("region"), dir("poi"));
        dir("data/region");
        let mut lz4 = chunk(0, 10);
        lz4[4] = 4;
        let all = Chunks::from([
            (0, (chunk(0, 10), [1; 4])),             // doğma noktasında: kalır
            (500, (chunk(0, 9000), [2; 4])),         // uzak ve boş: gider
            (700, (chunk(1_000_000, 5000), [3; 4])), // uzak ama yaşanmış: kalır
            (900, (lz4, [4; 4])),                    // okunamıyor: kalır
        ]);
        write(&region.join("r.0.0.mca"), &all).unwrap();
        write(&poi.join("r.0.0.mca"), &all).unwrap();
        write(&region.join("r.9.9.mca"), &Chunks::from([(5, (chunk(3, 1), [0; 4]))])).unwrap();
        fs::write(region.join("r.8.8.mca"), vec![9; 3 * SECTOR]).unwrap(); // bozuk
        write(&d.path().join("world/data/region/r.1.1.mca"), &all).unwrap();
        let keep = Keep { x: 0, z: 0, radius: 100 };
        let p = plan(&[d.path().join("world"), d.path().join("yok")], 5, keep, |_, _| {});
        assert_eq!((p.chunks, p.total, p.files.len()), (2, 5, 2));
        assert!(read(&region.join("r.0.0.mca")).unwrap().unwrap().len() == 4, "önizleme değiştirmez");
        let saved = apply(&p, |_, _| {}).unwrap();
        assert_eq!(saved as usize, 2 * 3 * SECTOR + 3 * SECTOR);
        for k in [&region, &poi] {
            let left = read(&k.join("r.0.0.mca")).unwrap().unwrap();
            assert_eq!(left.keys().copied().collect::<Vec<_>>(), [0, 700, 900]);
            let same = |i: usize| (inhabited(&left[&i].0), left[&i].1) == (inhabited(&all[&i].0), all[&i].1);
            assert!(same(0) && same(700) && same(900));
        }
        assert!(!region.join("r.9.9.mca").exists() && region.join("r.8.8.mca").exists());
        assert_eq!(plan(&[d.path().join("world")], 5, keep, |_, _| {}).chunks, 0);
    }
}
