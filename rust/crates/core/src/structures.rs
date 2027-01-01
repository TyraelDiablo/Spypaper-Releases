//! Oluşmuş yapılar (köy, kale, antik şehir…): Java dünyasının bölge dosyalarından okunur, BlueMap'e işaret olarak yazılır
//! (core/structures.py). Seed'den hesaplanmaz; yalnızca tamamen oluşmuş chunk'lara bakıldığı için keşfedilmemiş yerleri
//! ele vermez. İşaretler BlueMap'in harita ayarına Spypaper'a ait bir `marker-sets` bloğu olarak eklenir; kullanıcının
//! kendi işaretlerine dokunulmaz.
use crate::bluemap::{conf_value, config_dir};
use crate::i18n::Translator;
use crate::nbt::{self, Tag};
use crate::trim;
use crate::util::{read_text, write_atomic};
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::thread;

const BEGIN: &str = "# >>> Spypaper: yapılar (otomatik, elle düzenleme) >>>";
const END: &str = "# <<< Spypaper: yapılar <<<";

/// (grup, adı, simgesinin rengi, simgenin 24×24 alandaki beyaz şekli). Simgeler Spypaper'ın kendi çizimidir.
pub const GROUPS: [(&str, &str, &str, &str); 15] = [
    ("village", "Köyler", "#4caf50", r#"<path d="M3 11 12 3l9 8v10h-6v-6H9v6H3z"/>"#),
    ("outpost", "Yağmacı karakolları", "#6d4c41", r#"<path d="M6 2h2v20H6z"/><path d="M8 3h11l-3 4 3 4H8z"/>"#),
    (
        "mansion",
        "Orman konakları",
        "#5d4037",
        r##"<path d="M1 12 7 6l5 5 5-5 6 6v10H1z"/><path d="M10 16h4v6h-4z" fill="#5d4037"/>"##,
    ),
    (
        "stronghold",
        "Kaleler (End portalı)",
        "#2e7d32",
        r##"<circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="4" fill="#2e7d32"/><circle cx="12" cy="12" r="2"/>"##,
    ),
    (
        "ancient_city",
        "Antik şehirler",
        "#004d61",
        r#"<path d="M3 21V9l3-3 3 3v12zM15 21V9l3-3 3 3v12z"/><path d="M8 13h8v8H8z"/><circle cx="12" cy="7" r="2"/>"#,
    ),
    (
        "trial",
        "Deneme odaları",
        "#b87333",
        r##"<path d="M3 3h18v18H3z"/><path d="M7 7h10v10H7z" fill="#b87333"/><path d="M10 10h4v4h-4z"/>"##,
    ),
    (
        "monument",
        "Okyanus anıtları",
        "#00838f",
        r##"<path d="M12 2l10 9H2z"/><path d="M4 12h16v9H4z"/><path d="M9 15h6v6H9z" fill="#00838f"/>"##,
    ),
    ("temple", "Tapınaklar", "#c9a227", r##"<path d="M12 3 22 21H2z"/><path d="M10 15h4v6h-4z" fill="#c9a227"/>"##),
    (
        "ruins",
        "Harabeler ve gemiler",
        "#1565c0",
        r#"<path d="M3 14h18l-3 6H6z"/><path d="M11 3h2v11h-2z"/><path d="M13 4l6 7h-6z"/>"#,
    ),
    (
        "mineshaft",
        "Maden şaftları",
        "#757575",
        r#"<path d="M4 6c5-4 11-4 16 0l-2 2c-4-3-8-3-12 0z"/><path d="m11 7 2 0 1 15h-4z"/>"#,
    ),
    (
        "nether",
        "Nether kaleleri ve burçlar",
        "#b71c1c",
        r#"<path d="M12 2c2 5 7 7 7 13a7 7 0 0 1-14 0c0-3 2-5 3-7 1 3 2 4 4 4-2-4-1-7 0-10z"/>"#,
    ),
    (
        "end_city",
        "End şehirleri",
        "#7b1fa2",
        r##"<path d="M8 22V8l4-6 4 6v14z"/><path d="M4 22v-8h4v8zM16 22v-8h4v8z"/><path d="M11 11h2v3h-2z" fill="#7b1fa2"/>"##,
    ),
    ("portal", "Yıkık portallar", "#6a1b9a", r##"<path d="M5 2h14v20H5z"/><path d="M8 5h8v14H8z" fill="#ab47bc"/>"##),
    (
        "camp",
        "Terk edilmiş kamplar",
        "#e65100",
        r##"<path d="M12 3 22 20H2z"/><path d="M12 9l4 11H8z" fill="#e65100"/>"##,
    ),
    ("other", "Diğer", "#546e7a", r#"<circle cx="12" cy="12" r="6"/>"#),
];
/// Sonradan eklenen gruplar: eski ayarlarda bir kez açılır.
pub const NEW_GROUPS: [&str; 1] = ["camp"];

/// (yapı, grubu, tekil adı). `village_plains` gibi türler önekiyle eşleşir.
const KINDS: [(&str, &str, &str); 23] = [
    ("village", "village", "Köy"),
    ("pillager_outpost", "outpost", "Yağmacı karakolu"),
    ("mansion", "mansion", "Orman konağı"),
    ("stronghold", "stronghold", "Kale"),
    ("ancient_city", "ancient_city", "Antik şehir"),
    ("trial_chambers", "trial", "Deneme odası"),
    ("monument", "monument", "Okyanus anıtı"),
    ("desert_pyramid", "temple", "Çöl tapınağı"),
    ("jungle_pyramid", "temple", "Orman tapınağı"),
    ("swamp_hut", "temple", "Cadı kulübesi"),
    ("igloo", "temple", "İglo"),
    ("ocean_ruin", "ruins", "Okyanus harabesi"),
    ("shipwreck", "ruins", "Gemi enkazı"),
    ("buried_treasure", "ruins", "Gömülü hazine"),
    ("trail_ruins", "ruins", "İz harabesi"),
    ("mineshaft", "mineshaft", "Maden şaftı"),
    ("fortress", "nether", "Nether kalesi"),
    ("bastion_remnant", "nether", "Burç kalıntısı"),
    ("end_city", "end_city", "End şehri"),
    ("ruined_portal", "portal", "Yıkık portal"),
    ("abandoned_camp", "camp", "Terk edilmiş kamp"),
    // Bedrock'un adları
    ("temple", "temple", "Tapınak"),
    ("ruins", "ruins", "Harabe"),
];

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Found {
    pub id: String,
    pub x: i64,
    pub z: i64,
    pub y: i64,
}

/// (grup, tekil adı)
pub fn kind(id: &str) -> (&'static str, Option<&'static str>) {
    let s = id.rsplit(':').next().unwrap_or(id);
    let fits = |k: &&(&str, &str, &str)| s.strip_prefix(k.0).is_some_and(|r| r.is_empty() || r.starts_with('_'));
    KINDS.iter().find(fits).map_or(("other", None), |k| (k.1, Some(k.2)))
}

// ------------------------------------------------------------------ bölge dosyaları
fn starts(chunk: &Tag, out: &mut Vec<Found>) -> Option<()> {
    // 26.x'te etiketler küçük harfli; Tag::get harf farkını gözetmez
    if chunk.get("Status")?.text()?.rsplit(':').next() != Some("full") {
        return None;
    }
    for (key, s) in chunk.get("structures")?.get("starts")?.entries() {
        let id = s.get("id").and_then(Tag::text).unwrap_or(key);
        if id == "INVALID" {
            continue;
        }
        let boxes = s.get("Children").map_or(&[][..], Tag::list).iter().filter_map(|c| match c.get("BB") {
            Some(Tag::Ints(b)) => <[i32; 6]>::try_from(b.as_slice()).ok(),
            _ => None,
        });
        let all = boxes.reduce(|a, b| std::array::from_fn(|i| if i < 3 { a[i].min(b[i]) } else { a[i].max(b[i]) }));
        let mid = |a: i32, b: i32| (i64::from(a) + i64::from(b)).div_euclid(2);
        let at = |k: &str| s.get(k).and_then(Tag::int).unwrap_or(0) * 16 + 8;
        let (x, y, z) = match all {
            Some(b) => (mid(b[0], b[3]), i64::from(b[4]), mid(b[2], b[5])),
            None => (at("ChunkX"), 64, at("ChunkZ")),
        };
        out.push(Found { id: id.to_owned(), x, y, z });
    }
    Some(())
}

fn scan_file(path: &Path) -> Vec<Found> {
    let mut out = Vec::new();
    for raw in trim::chunks(path) {
        // çoğu chunk'ta yapı başlangıcı yoktur: ayrıştırmadan önce ucuz bir ön eleme
        if raw.windows(6).any(|w| w == b"ChunkX") {
            if let Ok(t) = nbt::parse(&raw, false) {
                starts(&t, &mut out);
            }
        }
    }
    out
}

/// Bölge klasöründeki oluşmuş yapılar.
pub fn scan(region_dir: &Path) -> Vec<Found> {
    let files = fs::read_dir(region_dir).into_iter().flatten().flatten().map(|e| e.path());
    let files: Vec<PathBuf> = files.filter(|p| p.extension().is_some_and(|e| e == "mca")).collect();
    let (left, out) = (Mutex::new(files), Mutex::new(Vec::new()));
    let workers = thread::available_parallelism().map_or(2, |n| (n.get() / 2).clamp(1, 8));
    thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| loop {
                let Some(f) = left.lock().unwrap().pop() else { break };
                let found = scan_file(&f);
                out.lock().unwrap().extend(found);
            });
        }
    });
    let mut out = out.into_inner().unwrap_or_default();
    out.sort();
    out
}

// ------------------------------------------------------------------ BlueMap ayarları
fn region_dir(server: &Path, world: &str, dimension: &str) -> Option<PathBuf> {
    let base = server.join(world);
    let (space, name) = dimension.split_once(':').unwrap_or(("minecraft", dimension));
    let old = match name {
        "overworld" => base.join("region"),
        "the_nether" => base.join("DIM-1").join("region"),
        "the_end" => base.join("DIM1").join("region"),
        _ => base.clone(),
    };
    let new = base.join("dimensions").join(space).join(name).join("region");
    [new, old].into_iter().find(|p| p.is_dir())
}

fn without_block(text: &str) -> String {
    match (text.find(BEGIN), text.find(END)) {
        (Some(a), Some(b)) if b > a => {
            format!("{}\n{}", text[..a].trim_end_matches('\n'), text[b + END.len()..].trim_start_matches('\n'))
        }
        _ => text.to_owned(),
    }
}

fn quoted(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

fn block(items: &[Found], tr: &Translator) -> String {
    let mut out = format!(
        "{BEGIN}\nmarker-sets: {{\n  spypaper-structures: {{\n    label: {}\n    toggleable: true\n    default-hidden: false\n    sorting: 10\n    markers: {{\n",
        quoted(tr.t("Yapılar"))
    );
    for (i, f) in items.iter().enumerate() {
        let (group, name) = kind(&f.id);
        let name = name.map_or_else(|| f.id.rsplit(':').next().unwrap_or("").replace('_', " "), |n| tr.t(n).to_owned());
        let (x, y, z) = (f.x, f.y, f.z);
        let _ = write!(
            out,
            "      s{i}: {{\n        type: \"poi\"\n        label: {}\n        icon: \"assets/spypaper/{group}.svg\"\n        anchor: {{ x: 16, y: 16 }}\n        detail: {}\n        position: {{ x: {x}, y: {y}, z: {z} }}\n        max-distance: 100000\n      }}\n",
            quoted(&name),
            quoted(&format!("{name}<br>{x}, {y}, {z}")),
        );
    }
    out + "    }\n  }\n}\n" + END + "\n"
}

/// Harita ayarındaki Spypaper bloğunu yeniler; `None` kaldırır.
pub fn write_markers(conf: &Path, items: Option<&[Found]>, tr: &Translator) -> io::Result<()> {
    let old = read_text(conf)?;
    let mut text = without_block(&old);
    if let Some(items) = items {
        text = format!("{}\n\n{}", text.trim_end_matches('\n'), block(items, tr));
    }
    if text == old {
        return Ok(());
    }
    write_atomic(conf, text.as_bytes())
}

/// Simgeleri BlueMap'in web klasörüne yazar.
pub fn write_icons(web: &Path) -> io::Result<()> {
    let folder = web.join("assets").join("spypaper");
    fs::create_dir_all(&folder)?;
    for (group, _, color, shape) in GROUPS {
        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"32\" height=\"32\" viewBox=\"0 0 32 32\"><circle cx=\"16\" cy=\"16\" r=\"15\" fill=\"{color}\" stroke=\"#ffffff\" stroke-width=\"2\"/><g transform=\"translate(6 6) scale(0.8333)\" fill=\"#ffffff\">{shape}</g></svg>"
        );
        fs::write(folder.join(format!("{group}.svg")), svg)?;
    }
    Ok(())
}

/// BlueMap'in tanımlı haritaları: (ayar dosyası, bölge klasörü).
fn maps(server: &Path) -> Vec<(PathBuf, PathBuf)> {
    let Some(cfg) = config_dir(server) else { return Vec::new() };
    let files = fs::read_dir(cfg.join("maps")).into_iter().flatten().flatten().map(|e| e.path());
    let mut files: Vec<PathBuf> = files.filter(|p| p.extension().is_some_and(|e| e == "conf")).collect();
    files.sort();
    let dir = |conf: PathBuf| {
        let text = without_block(&read_text(&conf).ok()?);
        let dim = conf_value(&text, "dimension").unwrap_or_else(|| "minecraft:overworld".into());
        let dir = region_dir(server, &conf_value(&text, "world")?, &dim)?;
        Some((conf, dir))
    };
    files.into_iter().filter_map(dir).collect()
}

/// Bütün Java haritalarındaki işaretleri yeniler; işaretlenen yapı sayısı. `groups` yoksa işaretler kaldırılır.
pub fn update(server: &Path, groups: Option<&[String]>, tr: &Translator) -> io::Result<usize> {
    let mut n = 0;
    if groups.is_some() {
        let root = config_dir(server).and_then(|c| conf_value(&read_text(&c.join("webapp.conf")).ok()?, "webroot"));
        write_icons(&server.join(root.unwrap_or_else(|| "bluemap/web".into())))?;
    }
    for (conf, dir) in maps(server) {
        let Some(groups) = groups else {
            write_markers(&conf, None, tr)?;
            continue;
        };
        let mut found = scan(&dir);
        found.retain(|f| groups.iter().any(|g| g == kind(&f.id).0));
        write_markers(&conf, Some(&found), tr)?;
        n += found.len();
    }
    Ok(n)
}
