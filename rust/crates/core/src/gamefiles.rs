//! Oyun Dosyaları (core/gamefiles.py): Minecraft'ın dil dosyaları ve eşya ikonları. Mojang'a ait oldukları için Spypaper
//! ile dağıtılmaz; herkes kendi bilgisayarında hazırlar: kurulu Minecraft'tan ya da, onay verirse, Mojang'dan indirerek.
use crate::content::fail;
use crate::error::{Error, Result};
use crate::net::{Check, Net};
use crate::{iconrender, itemtex, software};
use regex::Regex;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use zip::ZipArchive;

/// Panelin dillerinin Minecraft kodları.
pub const PANEL_LANGS: [&str; 16] = [
    "tr_tr", "en_us", "de_de", "fr_fr", "es_es", "pt_br", "it_it", "nl_nl", "pl_pl", "ru_ru", "uk_ua", "az_az",
    "ja_jp", "ko_kr", "zh_cn", "ar_sa",
];
const RESOURCES: &str = "https://resources.download.minecraft.net";
const EN: &str = "assets/minecraft/lang/en_us.json";

static ICON: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^assets/minecraft/textures/(item|block)/([a-z0-9_]+)\.png$").unwrap());
static HUD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^assets/minecraft/textures/gui/sprites/hud/(heart/(?:container|full|half|absorbing_full|absorbing_half)|food_(?:empty|full|half)|armor_(?:empty|full|half)|experience_bar_(?:background|progress))\.png$",
    )
    .unwrap()
});
static LANG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^minecraft/lang/([a-z0-9_]+)\.json$").unwrap());

/// İstenen diller; `None`: hepsi.
pub type Langs = Option<BTreeSet<String>>;

/// Hangi kurulumdan, neler hazırlanacak? Dosyalar `<base>/Translation` ve `<base>/Icons` klasörlerine yazılır.
pub struct Job<'a> {
    pub base: &'a Path,
    pub langs: Langs,
    pub icons: bool,
    /// İnen bayt (gelen, toplam); `false`: iptal.
    pub progress: &'a mut dyn FnMut(u64, u64) -> bool,
    /// Hazırlanan dosya (yapılan, toplam); `false`: iptal.
    pub step: &'a mut dyn FnMut(u64, u64) -> bool,
    pub stage: &'a dyn Fn(&str),
}

fn count(dir: &Path) -> usize {
    walkdir::WalkDir::new(dir).into_iter().flatten().filter(|e| e.file_type().is_file()).count()
}

/// Hazır olanlar: `{"langs": [...], "icons": sayı}`
pub fn status(base: &Path) -> Value {
    let all = fs::read_dir(base.join("Translation")).into_iter().flatten().flatten();
    let name = |e: fs::DirEntry| e.file_name().to_str()?.strip_suffix(".json").map(str::to_owned);
    let langs: BTreeSet<String> = all.filter_map(name).collect();
    json!({"langs": langs, "icons": count(&base.join("Icons"))})
}

/// Dil dosyalarının listesi (asset index) bulunabilen kurulumlar: (sürüm, jar, index dosyası).
pub fn local() -> Vec<(String, PathBuf, PathBuf)> {
    itemtex::clients().into_iter().filter_map(|(v, jar)| Some((v, jar.clone(), index_of(&jar)?))).collect()
}

fn index_of(jar: &Path) -> Option<PathBuf> {
    // .minecraft/versions/<sürüm>/<sürüm>.jar
    let meta: Value = serde_json::from_slice(&fs::read(jar.with_extension("json")).ok()?).ok()?;
    let id = meta["assetIndex"]["id"].as_str().or(meta["assets"].as_str())?;
    let root = jar.ancestors().nth(3)?;
    let file = root.join("assets").join("indexes").join(format!("{id}.json"));
    file.is_file().then_some(file)
}

impl Job<'_> {
    fn wants(&self, code: &str) -> bool {
        self.langs.as_ref().is_none_or(|l| l.contains(code))
    }

    /// Jar'dan İngilizce dil dosyası ve ikonlar; ikon sayısı.
    fn jar(&mut self, jar: &Path) -> Result<usize> {
        let mut z = ZipArchive::new(fs::File::open(jar).map_err(fail)?).map_err(fail)?;
        let mut read = |name: &str| -> Result<Vec<u8>> {
            let mut out = Vec::new();
            z.by_name(name).map_err(fail)?.take(32 << 20).read_to_end(&mut out).map_err(fail)?;
            Ok(out)
        };
        let lang = self.base.join("Translation");
        fs::create_dir_all(&lang).map_err(fail)?;
        if self.wants("en_us") {
            fs::write(lang.join("en_us.json"), read(EN)?).map_err(fail)?;
        }
        if !self.icons {
            return Ok(0);
        }
        let (dest, mut n) = (self.base.join("Icons"), 0);
        for d in ["hud", "item", "block"] {
            fs::create_dir_all(dest.join(d)).map_err(fail)?;
        }
        let mut z = ZipArchive::new(fs::File::open(jar).map_err(fail)?).map_err(fail)?;
        for i in 0..z.len() {
            let mut f = z.by_index(i).map_err(fail)?;
            let to = if let Some(h) = HUD.captures(f.name()) {
                dest.join("hud").join(format!("{}.png", h[1].replace('/', "_")))
            } else if let Some(m) = ICON.captures(f.name()) {
                n += 1;
                dest.join(&m[1]).join(format!("{}.png", &m[2]))
            } else {
                continue;
            };
            let mut data = Vec::new();
            f.read_to_end(&mut data).map_err(fail)?;
            fs::write(to, data).map_err(fail)?;
        }
        Ok(n + iconrender::render_all(jar, &dest.join("items"), self.step).map_err(fail)?)
    }

    fn missing(&self, done: &BTreeSet<String>) -> Vec<String> {
        self.langs.iter().flatten().filter(|l| !done.contains(*l)).cloned().collect()
    }
}

/// Listedeki dil dosyaları: (kod, özet). Özet dosya adı olarak kullanıldığı için denetlenir.
fn listed(index: &Value) -> impl Iterator<Item = (String, String)> + '_ {
    index["objects"].as_object().into_iter().flatten().filter_map(|(n, v)| {
        let hash = v["hash"].as_str().filter(|h| h.len() == 40 && h.bytes().all(|b| b.is_ascii_hexdigit()))?;
        Some((LANG.captures(n)?[1].to_owned(), hash.to_owned()))
    })
}

fn result(version: &str, done: &BTreeSet<String>, icons: usize, missing: Vec<String>) -> Value {
    json!({"version": version, "langs": done.len(), "icons": icons, "missing": missing})
}

/// Kurulu Minecraft'tan çıkarır. Sonuç: `{"version", "langs", "icons", "missing"}`
pub fn extract(job: &mut Job, version: &str) -> Result<Value> {
    let all = local();
    let found = all.iter().find(|v| v.0 == version).or(all.first());
    let (ver, jar, index) = found.ok_or_else(|| {
        Error::new("Bu bilgisayardaki Minecraft kurulumunda sürüm bulunamadı. Oyunu launcher'dan bir kez aç.")
    })?;
    from_install(job, ver, jar, index)
}

fn from_install(job: &mut Job, ver: &str, jar: &Path, index: &Path) -> Result<Value> {
    (job.stage)(&format!("Minecraft {ver}"));
    let icons = job.jar(jar)?;
    let mut done: BTreeSet<String> = job.wants("en_us").then(|| "en_us".to_owned()).into_iter().collect();
    let list: Value = serde_json::from_slice(&fs::read(index).map_err(fail)?).map_err(fail)?;
    let objects = index.ancestors().nth(2).unwrap_or(index).join("objects");
    for (code, hash) in listed(&list).filter(|(c, _)| job.wants(c)) {
        let to = job.base.join("Translation").join(format!("{code}.json"));
        if fs::copy(objects.join(&hash[..2]).join(&hash), to).is_ok() {
            done.insert(code);
        }
    }
    Ok(result(ver, &done, icons, job.missing(&done)))
}

/// Mojang'dan indirir; istemci jar'ı yalnızca iş sürerken durur. Listede olmayan sürümde en yenisi alınır.
pub fn download(net: &Net, job: &mut Job, version: &str) -> Result<Value> {
    let all = net.json(software::VANILLA)?;
    let latest = all["latest"]["release"].as_str().unwrap_or("");
    let find = |id: &str| all["versions"].as_array()?.iter().find(|v| v["id"] == id);
    let entry =
        find(version).or(find(latest)).ok_or_else(|| Error::new("{v} sürümü bulunamadı.").with("v", version))?;
    let ver = entry["id"].as_str().unwrap_or("");
    let meta = net.json(entry["url"].as_str().unwrap_or(""))?;
    let client = &meta["downloads"]["client"];
    fs::create_dir_all(job.base).map_err(fail)?;
    let tmp = job.base.join("client.jar.tmp");
    (job.stage)(&format!("Minecraft {ver}: client.jar"));
    let check = Check::sha1(client["sha1"].as_str().unwrap_or(""));
    let icons = net
        .download(client["url"].as_str().unwrap_or(""), &tmp, &check, &mut *job.progress)
        .and_then(|()| job.jar(&tmp));
    let _ = fs::remove_file(&tmp);
    let icons = icons?;
    let mut done: BTreeSet<String> = job.wants("en_us").then(|| "en_us".to_owned()).into_iter().collect();
    let index = net.json(meta["assetIndex"]["url"].as_str().unwrap_or(""))?;
    let mut list: Vec<_> = listed(&index).filter(|(c, _)| job.wants(c)).collect();
    list.sort();
    for (i, (code, hash)) in list.iter().enumerate() {
        (job.stage)(&format!("{code}.json"));
        let to = job.base.join("Translation").join(format!("{code}.json"));
        net.download(&format!("{RESOURCES}/{}/{hash}", &hash[..2]), &to, &Check::sha1(hash), &mut |_, _| true)?;
        done.insert(code.clone());
        if !(job.step)(i as u64 + 1, list.len() as u64) {
            return Err(Error::new("İndirme iptal edildi."));
        }
    }
    Ok(result(ver, &done, icons, job.missing(&done)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image::Image;
    use std::io::Write;

    #[test]
    fn files_come_from_the_players_own_game() {
        let d = tempfile::tempdir().unwrap();
        let (mc, base) = (d.path().join(".minecraft"), d.path().join("panel"));
        let hash = "ab".to_owned() + &"1".repeat(38);
        let mut stone = Image::new(16, 16);
        stone.rgba.chunks_exact_mut(4).for_each(|p| p.copy_from_slice(&[100, 100, 200, 255]));
        for (p, t) in [
            ("versions/26.4/26.4.json", r#"{"assetIndex": {"id": "30"}}"#.to_owned()),
            (
                "assets/indexes/30.json",
                json!({"objects": {"minecraft/lang/tr_tr.json": {"hash": hash}, "minecraft/lang/de_de.json": {"hash": "../../x"}}})
                    .to_string(),
            ),
            (&*format!("assets/objects/ab/{hash}"), r#"{"a": "b"}"#.to_owned()),
        ] {
            let p = mc.join(p);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, t).unwrap();
        }
        let jar = mc.join("versions/26.4/26.4.jar");
        let mut z = zip::ZipWriter::new(fs::File::create(&jar).unwrap());
        let cube = json!({"elements": [{"from": [0, 0, 0], "to": [16, 16, 16], "faces": {"up": {"texture": "#all"}, "north": {"texture": "#all"}, "east": {"texture": "#all"}, "south": {"texture": "#all"}, "west": {"texture": "#all"}}}]});
        for (n, data) in [
            (EN, b"{}".to_vec()),
            ("assets/minecraft/textures/block/stone.png", stone.png()),
            ("assets/minecraft/textures/item/apple.png", stone.png()),
            ("assets/minecraft/textures/gui/sprites/hud/heart/full.png", stone.png()),
            (
                "assets/minecraft/items/stone.json",
                br#"{"model": {"type": "minecraft:model", "model": "minecraft:block/stone"}}"#.to_vec(),
            ),
            (
                "assets/minecraft/models/block/stone.json",
                br#"{"parent": "minecraft:block/cube", "textures": {"all": "minecraft:block/stone"}}"#.to_vec(),
            ),
            ("assets/minecraft/models/block/cube.json", cube.to_string().into_bytes()),
            (
                "assets/minecraft/items/apple.json",
                br#"{"model": {"type": "minecraft:model", "model": "minecraft:item/apple"}}"#.to_vec(),
            ),
            (
                "assets/minecraft/models/item/apple.json",
                br#"{"parent": "minecraft:item/generated", "textures": {"layer0": "minecraft:item/apple"}}"#.to_vec(),
            ),
        ] {
            z.start_file(n, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(&data).unwrap();
        }
        z.finish().unwrap();

        let index = index_of(&jar).unwrap();
        let langs = Some(["en_us", "tr_tr", "de_de"].map(str::to_owned).into());
        let mut job =
            Job { base: &base, langs, icons: true, progress: &mut |_, _| true, step: &mut |_, _| true, stage: &|_| {} };
        let r = from_install(&mut job, "26.4", &jar, &index).unwrap();
        assert_eq!(r, json!({"version": "26.4", "langs": 2, "icons": 4, "missing": ["de_de"]}));
        assert_eq!(status(&base), json!({"langs": ["en_us", "tr_tr"], "icons": 5}));
        let icon = Image::read(&fs::read(base.join("Icons/items/stone.png")).unwrap()).unwrap();
        // üst yüz tam renk, yan yüzler koyu, köşeler boş
        assert_eq!((icon.get(32, 20), icon.get(0, 0)[3]), ([100, 100, 200, 255], 0));
        let (left, right) = (icon.get(20, 40), icon.get(44, 40));
        assert!(left[2] < 200 && right[2] < 200 && left != right, "{left:?} {right:?}");
        assert!(base.join("Icons/hud/heart_full.png").is_file());
    }
}
