//! Tehlikeli Bölge: geri alınamayan işlemler (core/danger.py). Hepsi sunucu KAPALIYKEN çalışır.
//!
//! Python sürümünden farkı: hiçbir işlem yarıda kalmaz. Silinecek klasörler önce yeniden adlandırılır (bir dosya
//! kullanımdaysa hepsi geri alınır), geri yüklenecek yedek önce tamamen açılıp denetlenir, eski dünya en son silinir.
use crate::backup::Backups;
use crate::bedrock;
use crate::maps;
use crate::net::Net;
use crate::properties::Properties;
use crate::server::Hold;
use crate::trim::{self, Keep};
use crate::util::short_id;
use crate::{Error, Result, ServerProcess};
use regex::Regex;
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use walkdir::WalkDir;
use zip::ZipArchive;

const PLAYER_DIRS: [&str; 4] = ["playerdata", "stats", "advancements", "players"];
const NOT_A_WORLD: [&str; 5] = ["backups", "plugins", "mods", "config", "libraries"];
static REGION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:^|/)(?:region|entities|poi)/r\.(-?[0-9]{1,8})\.(-?[0-9]{1,8})\.mca$").unwrap());
static UUID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^([0-9a-fA-F-]{32,36})\.(?:dat|dat_old|json)$").unwrap());

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Dimension {
    Overworld,
    Nether,
    End,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Seed {
    Random,
    Keep,
    Custom(String),
}

/// Yedeğin geri yüklenecek parçaları.
#[derive(Debug, Clone, Default)]
pub struct Parts {
    pub dimensions: Vec<Dimension>,
    /// None: oyuncu verisine dokunma. Boş liste: bütün oyuncular. Dolu: yalnızca bu UUID'ler.
    pub players: Option<Vec<String>>,
    pub area: Option<Area>,
}

/// Merkez ve yarıçap (blok); 512×512'lik bölge dosyaları halinde geri yüklenir.
#[derive(Debug, Clone, Copy)]
pub struct Area {
    pub dimension: Dimension,
    pub x: i64,
    pub z: i64,
    pub radius: i64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Deleted {
    Missing,
    /// Windows Geri Dönüşüm Kutusu'na taşındı.
    Recycled,
    Permanently,
}

pub struct Danger {
    server: ServerProcess,
    sp: PathBuf,
}

fn io_err(e: io::Error) -> Error {
    Error::new("İşlem başarısız: {e}").with("e", e)
}

impl Danger {
    pub fn new(server: &ServerProcess) -> Self {
        Self { server: server.clone(), sp: server.profile().path() }
    }

    /// Dönen değer yaşadıkça sunucu başlatılamaz ve ikinci bir işlem başlayamaz.
    fn stopped(&self) -> Result<Hold> {
        let hold = self.server.hold()?;
        // Spypaper'ın haberi olmadan açık kalmış sunucu da dünyayı kullanıyor olabilir
        if crate::attach::find_process(&self.sp).is_some() {
            return Err(Error::new("Önce sunucuyu durdur."));
        }
        Ok(hold)
    }

    /// Sunucu kapalıyken, başka bir işlem araya girmeden çalışır.
    pub(crate) fn with_files<T>(&self, work: impl FnOnce() -> Result<T>) -> Result<T> {
        let _hold = self.stopped()?;
        work()
    }

    /// Dünya klasörü (sunucu klasörüne göre, `/` ile).
    fn level(&self) -> Result<String> {
        let n = if bedrock::is_bedrock(&self.sp) {
            format!("worlds/{}", bedrock::level_name(&self.sp)?)
        } else {
            Properties::new(&self.sp).level_name()?
        };
        Ok(n)
    }

    fn backups(&self) -> Backups {
        Backups::new(&self.sp)
    }

    /// Bir boyutun var olan klasörleri. Paper/Spigot'ta ayrı klasör, diğerlerinde dünya klasörünün içinde.
    pub fn dimension_dirs(&self, dim: Dimension) -> Result<Vec<PathBuf>> {
        let level = self.level()?;
        let list = match dim {
            Dimension::Overworld => vec![level],
            _ if bedrock::is_bedrock(&self.sp) => vec![],
            Dimension::Nether => {
                vec![
                    format!("{level}_nether"),
                    format!("{level}/DIM-1"),
                    format!("{level}/dimensions/minecraft/the_nether"),
                ]
            }
            Dimension::End => {
                vec![
                    format!("{level}_the_end"),
                    format!("{level}/DIM1"),
                    format!("{level}/dimensions/minecraft/the_end"),
                ]
            }
        };
        Ok(list.iter().map(|p| self.sp.join(p)).filter(|p| p.is_dir()).collect())
    }

    /// Seçilen boyutları siler. Silinen klasörleri ve (istendiyse) yedeği döndürür.
    pub fn reset_world(&self, dims: &[Dimension], seed: Seed, backup: bool) -> Result<(Vec<PathBuf>, Option<PathBuf>)> {
        let _hold = self.stopped()?;
        if dims.is_empty() {
            return Err(Error::new("En az bir boyut seç."));
        }
        let dims: BTreeSet<Dimension> = dims.iter().copied().collect();
        let mut targets: Vec<PathBuf> = Vec::new();
        for d in dims {
            // Overworld seçiliyse dünya klasörünün tamamı gider; içindeki Nether/End ayrıca silinmez
            let more = self.dimension_dirs(d)?;
            targets
                .extend(more.iter().filter(|p| !targets.iter().any(|t| p.starts_with(t))).cloned().collect::<Vec<_>>());
        }
        let bk = if backup && !targets.is_empty() { self.backups().safety("before_reset")? } else { None };
        remove_all(&self.sp, &targets)?;
        let props = Properties::new(&self.sp);
        if props.exists() {
            match seed {
                Seed::Keep => {}
                Seed::Random => props.save(&[("level-seed", "")])?,
                Seed::Custom(s) => props.save(&[("level-seed", s.trim())])?,
            }
        }
        Ok((targets, bk))
    }

    /// Dünyanın yerine haritayı kurar; eski dünya silinmez, kenara konur.
    pub fn replace_world(
        &self,
        net: &Net,
        map: &maps::Source,
        lang: &str,
        progress: &mut dyn FnMut(u64, u64) -> bool,
    ) -> Result<maps::Installed> {
        let _hold = self.stopped()?;
        maps::install(net, map, &self.sp, true, lang, progress)
    }

    /// Oyuncu verilerini siler: envanter, konum, istatistik, ilerlemeler. Dünyaya dokunmaz.
    pub fn reset_players(&self) -> Result<Vec<PathBuf>> {
        let _hold = self.stopped()?;
        let base = self.sp.join(self.level()?);
        let dirs: Vec<PathBuf> = PLAYER_DIRS.iter().map(|d| base.join(d)).filter(|p| p.is_dir()).collect();
        remove_all(&self.sp, &dirs)?;
        Ok(dirs)
    }

    fn open_backup(&self, name: &str) -> Result<ZipArchive<io::BufReader<File>>> {
        // yalnızca ad: yol verilerek klasör dışındaki bir dosya açılamasın
        let file = name.rsplit(['/', '\\']).next().unwrap_or("");
        let path = self.backups().folder().join(file);
        if file.is_empty() || !path.is_file() {
            return Err(Error::new("Yedek bulunamadı: {name}").with("name", name));
        }
        let f = File::open(path).map_err(io_err)?;
        ZipArchive::new(io::BufReader::new(f)).map_err(|_| Error::new("Yedek dosyası bozuk: {name}").with("name", name))
    }

    /// Yedeği geri yükler; yedekte bulunan dünya klasörlerinin yerine geçer. (klasörler, güvenlik yedeği)
    pub fn restore(
        &self,
        name: &str,
        safety: bool,
        progress: impl FnMut(usize, usize),
    ) -> Result<(Vec<String>, Option<PathBuf>)> {
        let _hold = self.stopped()?;
        let mut z = self.open_backup(name)?;
        let all = members(&mut z)?;
        let tops: BTreeSet<&str> = all.iter().map(|m| m.name.split('/').next().unwrap()).collect();
        if tops.is_empty() {
            return Err(Error::new("Yedek boş: {name}").with("name", name));
        }
        let level = self.level()?;
        let lv = level.split('/').next().unwrap();
        let ours = |t: &str| t == lv || t.strip_prefix(lv).is_some_and(|r| r == "_nether" || r == "_the_end");
        if tops.iter().any(|t| NOT_A_WORLD.contains(t) || (t.contains('.') && !ours(t))) {
            return Err(Error::new("Bu bir dünya yedeği değil: {name}").with("name", name));
        }
        let units = units(&all, level.split('/').count());
        let stage = Stage::new(&self.sp)?;
        stage.extract(&mut z, &all, name, progress)?;
        let bk = if safety { self.backups().safety("before_restore")? } else { None };
        stage.swap(&self.sp, &units)?;
        Ok((units, bk))
    }

    /// Yedeğin yalnızca seçilen parçalarını geri yükler. (dosya sayısı, güvenlik yedeği)
    pub fn restore_partial(
        &self,
        name: &str,
        parts: &Parts,
        safety: bool,
        progress: impl FnMut(usize, usize),
    ) -> Result<(usize, Option<PathBuf>)> {
        let _hold = self.stopped()?;
        let level = self.level()?;
        let flat = |u: &str| u.replace('-', "").to_lowercase();
        let only: Option<Vec<String>> = parts.players.as_ref().map(|l| l.iter().map(|u| flat(u)).collect());
        let mut z = self.open_backup(name)?;
        let chosen: Vec<Member> = members(&mut z)?
            .into_iter()
            .filter(|m| !m.dir)
            .filter(|m| match (classify(&m.name, &level), &only, parts.area) {
                (Part::World(d), _, area) => {
                    parts.dimensions.contains(&d) || area.is_some_and(|a| a.dimension == d && region_wanted(&m.name, a))
                }
                (Part::Player, Some(list), _) => {
                    list.is_empty() || player_uuid(&m.name).is_some_and(|u| list.contains(&flat(&u)))
                }
                _ => false,
            })
            .collect();
        if chosen.is_empty() {
            return Err(Error::new("Yedekte seçilen parçalara ait dosya yok."));
        }
        let stage = Stage::new(&self.sp)?;
        stage.extract(&mut z, &chosen, name, progress)?;
        let bk = if safety { self.backups().safety("before_restore")? } else { None };
        // tüm boyut geri yüklenirken yedekten sonra oluşan bölgeler de gitmeli
        for d in &parts.dimensions {
            self.clear_regions(*d, &level)?;
        }
        for m in &chosen {
            let (from, to) = (stage.dir.join(&m.name), self.sp.join(&m.name));
            fs::create_dir_all(to.parent().unwrap()).and_then(|()| fs::rename(from, to)).map_err(io_err)?;
        }
        Ok((chosen.len(), bk))
    }

    fn clear_regions(&self, dim: Dimension, level: &str) -> Result<()> {
        for root in self.dimension_dirs(dim)? {
            for e in WalkDir::new(&root).into_iter().flatten().filter(|e| e.file_type().is_file()) {
                let rel = slashed(e.path().strip_prefix(&self.sp).unwrap_or(e.path()));
                let in_region = e
                    .path()
                    .parent()
                    .and_then(Path::file_name)
                    .is_some_and(|n| ["region", "entities", "poi"].iter().any(|r| n == *r));
                if in_region && rel.ends_with(".mca") && classify(&rel, level) == Part::World(dim) {
                    fs::remove_file(e.path()).map_err(io_err)?;
                }
            }
        }
        Ok(())
    }

    /// Yedekte verisi bulunan oyuncuların UUID'leri.
    pub fn backup_players(&self, name: &str) -> Result<Vec<String>> {
        let level = self.level()?;
        let mut z = self.open_backup(name)?;
        let set: BTreeSet<String> = members(&mut z)?
            .iter()
            .filter(|m| classify(&m.name, &level) == Part::Player)
            .filter_map(|m| player_uuid(&m.name))
            .collect();
        Ok(set.into_iter().collect())
    }

    fn trim_plan(&self, minutes: u32, radius: u32, progress: impl FnMut(usize, usize)) -> Result<trim::Plan> {
        let level = self.level()?;
        let dirs = ["", "_nether", "_the_end"].map(|s| self.sp.join(format!("{level}{s}")));
        // korunacak yer bilinmeden silinmez
        let (x, z) = trim::spawn(&dirs[0])
            .ok_or_else(|| Error::new("Dünyanın doğma noktası okunamadı (level.dat); temizlik yapılmadı."))?;
        Ok(trim::plan(&dirs, minutes, Keep { x, z, radius: radius.into() }, progress))
    }

    /// Temizlikte silinecekler; hiçbir şey değişmez.
    pub fn trim_preview(&self, minutes: u32, radius: u32, progress: impl FnMut(usize, usize)) -> Result<trim::Plan> {
        let _hold = self.stopped()?;
        self.trim_plan(minutes, radius, progress)
    }

    /// Dünyayı temizler. Plan yeniden çıkarılır: önizlemeden sonra sunucu açılıp oralarda oynanmış olabilir.
    /// (silinen chunk, kazanılan bayt, güvenlik yedeği)
    pub fn trim(
        &self,
        minutes: u32,
        radius: u32,
        safety: bool,
        mut progress: impl FnMut(usize, usize),
    ) -> Result<(usize, u64, Option<PathBuf>)> {
        let _hold = self.stopped()?;
        let plan = self.trim_plan(minutes, radius, &mut progress)?;
        if plan.chunks == 0 {
            return Ok((0, 0, None));
        }
        let bk = if safety { self.backups().safety("before_trim")? } else { None };
        let saved = trim::apply(&plan, progress).map_err(io_err)?;
        Ok((plan.chunks, saved, bk))
    }

    /// Sunucu klasörünü siler: Windows'ta Geri Dönüşüm Kutusu'na taşır, diğer sistemlerde kalıcı siler.
    /// `own`: Spypaper'ın kendi klasörü; onu içeren bir klasör silinmez.
    pub fn delete_server(&self, own: &Path) -> Result<Deleted> {
        let _hold = self.stopped()?;
        if self.sp.as_os_str().is_empty() || !self.sp.is_dir() {
            return Ok(Deleted::Missing);
        }
        if !may_delete(&self.sp, own) {
            return Err(Error::new("Bu klasör güvenlik nedeniyle silinmez: {path}").with("path", self.sp.display()));
        }
        #[cfg(windows)]
        {
            recycle(&self.sp)?;
            Ok(Deleted::Recycled)
        }
        #[cfg(not(windows))]
        {
            fs::remove_dir_all(&self.sp).map_err(|_| cannot_delete(&self.sp))?;
            Ok(Deleted::Permanently)
        }
    }
}

fn slashed(p: &Path) -> String {
    p.iter().map(|x| x.to_string_lossy()).collect::<Vec<_>>().join("/")
}

fn cannot_delete(p: &Path) -> Error {
    Error::new("Silinemedi: {path}\nSunucu ya da başka bir program dosyayı kullanıyor olabilir.")
        .with("path", p.display())
}

/// Klasörleri kenara alır: biri bile alınamazsa (dosya kullanımda) hepsi yerine döner.
fn set_aside(sp: &Path, dirs: &[PathBuf]) -> Result<PathBuf> {
    let trash = sp.join(format!(".spypaper-silinen-{}", short_id()));
    fs::create_dir(&trash).map_err(io_err)?;
    for (i, d) in dirs.iter().enumerate() {
        if fs::rename(d, trash.join(i.to_string())).is_err() {
            put_back(&trash, &dirs[..i]);
            return Err(cannot_delete(d));
        }
    }
    Ok(trash)
}

fn put_back(trash: &Path, dirs: &[PathBuf]) {
    for (i, d) in dirs.iter().enumerate().rev() {
        let _ = fs::rename(trash.join(i.to_string()), d);
    }
    let _ = fs::remove_dir(trash);
}

fn remove_all(sp: &Path, dirs: &[PathBuf]) -> Result<()> {
    if dirs.is_empty() {
        return Ok(());
    }
    let trash = set_aside(sp, dirs)?;
    fs::remove_dir_all(&trash).map_err(|_| cannot_delete(&trash))
}

// ------------------------------------------------------------------ zip
struct Member {
    index: usize,
    /// `/` ile, sunucu klasörünün içinde kaldığı denetlenmiş.
    name: String,
    dir: bool,
}

/// Yedekteki dosyalar; sunucu klasörünün dışına yazacak tek bir ad bile varsa yedek kabul edilmez.
fn members<R: io::Read + io::Seek>(z: &mut ZipArchive<R>) -> Result<Vec<Member>> {
    let mut out = Vec::with_capacity(z.len());
    for index in 0..z.len() {
        let f = z.by_index_raw(index).map_err(|e| Error::new("Yedek dosyası bozuk: {name}").with("name", e))?;
        let name = f.name().replace('\\', "/");
        let bare = name.trim_end_matches('/');
        let ok = bare.split('/').all(|p| !p.is_empty() && p != "." && p != ".." && !p.contains([':', '\0']));
        if !ok {
            return Err(Error::new("Yedek dosyası geçersiz: {name}").with("name", f.name()));
        }
        out.push(Member { index, name: bare.to_owned(), dir: f.is_dir() || name.ends_with('/') });
    }
    Ok(out)
}

/// Yerine konacak klasörler. Dünya bir alt klasördeyse ("worlds/ana", Bedrock'ta hep böyle) yalnızca o dünya değişir;
/// yanındaki, yedekte olmayan dünyalara dokunulmaz.
fn units(all: &[Member], depth: usize) -> Vec<String> {
    let set: BTreeSet<String> = all
        .iter()
        .filter(|m| !m.dir || m.name.split('/').count() >= depth)
        .map(|m| m.name.split('/').take(depth).collect::<Vec<_>>().join("/"))
        .collect();
    set.into_iter().collect()
}

/// Yedeğin açıldığı geçici klasör; iş bitince ya da hata olunca silinir.
struct Stage {
    dir: PathBuf,
}

impl Stage {
    fn new(sp: &Path) -> Result<Self> {
        let dir = sp.join(format!(".spypaper-geri-{}", short_id()));
        fs::create_dir(&dir).map_err(io_err)?;
        Ok(Self { dir })
    }

    /// Dosyaları açar; sağlama toplamı tutmayan (bozuk) yedekte burada, dünyaya dokunulmadan durur.
    fn extract<R: io::Read + io::Seek>(
        &self,
        z: &mut ZipArchive<R>,
        list: &[Member],
        zip_name: &str,
        mut progress: impl FnMut(usize, usize),
    ) -> Result<()> {
        for (i, m) in list.iter().enumerate() {
            let to = self.dir.join(&m.name);
            if m.dir {
                fs::create_dir_all(&to).map_err(io_err)?;
            } else {
                fs::create_dir_all(to.parent().unwrap()).map_err(io_err)?;
                let mut out = File::create(&to).map_err(io_err)?;
                let broken = || Error::new("Yedek dosyası bozuk: {name}").with("name", zip_name);
                let mut src = z.by_index(m.index).map_err(|_| broken())?;
                crate::backup::copy(&mut src, &mut out).map_err(io_err)?.map_err(|_| broken())?;
            }
            progress(i + 1, list.len());
        }
        Ok(())
    }

    /// Açılan klasörleri eskilerinin yerine koyar; biri konamazsa her şey eski haline döner.
    fn swap(self, sp: &Path, units: &[String]) -> Result<()> {
        let old: Vec<PathBuf> = units.iter().map(|t| sp.join(t)).filter(|p| p.exists()).collect();
        let trash = set_aside(sp, &old)?;
        for (i, t) in units.iter().enumerate() {
            let to = sp.join(t);
            let moved = fs::create_dir_all(to.parent().unwrap()).and_then(|()| fs::rename(self.dir.join(t), &to));
            if let Err(e) = moved {
                for done in &units[..i] {
                    let _ = fs::rename(sp.join(done), self.dir.join(done));
                }
                put_back(&trash, &old);
                return Err(io_err(e));
            }
        }
        // yeni dünya yerinde; eskisi silinemezse geri yükleme yine de başarılıdır
        if let Err(e) = fs::remove_dir_all(&trash) {
            eprintln!("[geri yükleme] {}: {e}", trash.display());
        }
        Ok(())
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

// ------------------------------------------------------------------ yedekteki yolların ait olduğu parça
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    World(Dimension),
    Player,
    Other,
}

fn classify(name: &str, level: &str) -> Part {
    let Some(rest) = name.strip_prefix(level) else { return Part::Other };
    if rest.starts_with("_nether/") {
        return Part::World(Dimension::Nether);
    }
    if rest.starts_with("_the_end/") {
        return Part::World(Dimension::End);
    }
    let Some(rest) = rest.strip_prefix('/') else { return Part::Other };
    if rest.starts_with("DIM-1/") || rest.starts_with("dimensions/minecraft/the_nether/") {
        Part::World(Dimension::Nether)
    } else if rest.starts_with("DIM1/") || rest.starts_with("dimensions/minecraft/the_end/") {
        Part::World(Dimension::End)
    } else if PLAYER_DIRS.contains(&rest.split('/').next().unwrap()) {
        Part::Player
    } else {
        Part::World(Dimension::Overworld)
    }
}

fn player_uuid(name: &str) -> Option<String> {
    UUID.captures(name.rsplit('/').next()?).map(|c| c[1].to_lowercase())
}

/// Bölge dosyası (512×512 blok) seçilen alana değiyor mu?
fn region_wanted(name: &str, a: Area) -> bool {
    let Some(c) = REGION.captures(name) else { return false };
    let hit = |r: &str, center: i64| {
        let start = r.parse::<i64>().unwrap() * 512;
        start <= center.saturating_add(a.radius) && start + 511 >= center.saturating_sub(a.radius)
    };
    hit(&c[1], a.x) && hit(&c[2], a.z)
}

// ------------------------------------------------------------------ sunucu silme
/// Bu klasör "sunucuyu sil" ile silinebilir mi? Yalnızca bakar, hiçbir şeye dokunmaz.
pub fn may_delete(path: &Path, own: &Path) -> bool {
    !forbidden(path, own) && looks_like_server(path)
}

/// Silinmesi felakete yol açacak klasörler: sürücü kökü, ev klasörü, Spypaper'ın klasörü ve bunları içerenler.
fn forbidden(path: &Path, own: &Path) -> bool {
    let Ok(real) = path.canonicalize() else { return true };
    let inside = |p: PathBuf| p.canonicalize().is_ok_and(|p| p.starts_with(&real));
    real.parent().is_none() || std::env::home_dir().is_some_and(inside) || inside(own.to_owned())
}

fn looks_like_server(path: &Path) -> bool {
    ["server.properties", "eula.txt", "logs", "world"].iter().any(|f| path.join(f).exists())
        || fs::read_dir(path).is_ok_and(|d| d.flatten().any(|e| e.path().extension().is_some_and(|x| x == "jar")))
}

#[cfg(windows)]
pub(crate) fn recycle(path: &Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::{
        SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOF_WANTNUKEWARNING, FO_DELETE,
        SHFILEOPSTRUCTW,
    };
    let full = std::path::absolute(path).map_err(io_err)?;
    let from: Vec<u16> = full.as_os_str().encode_wide().chain([0, 0]).collect(); // liste çift sıfırla biter
                                                                                 // SAFETY: yapı sıfırla başlatılabilir düz veridir; `from` çağrı boyunca yaşar.
    let (rc, aborted) = unsafe {
        let mut op: SHFILEOPSTRUCTW = std::mem::zeroed();
        op.wFunc = FO_DELETE;
        op.pFrom = from.as_ptr();
        // WANTNUKEWARNING: kutuya sığmayacak kadar büyükse Windows sessizce kalıcı silmek yerine sorar
        op.fFlags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI | FOF_WANTNUKEWARNING) as u16;
        (SHFileOperationW(&mut op), op.fAnyOperationsAborted != 0)
    };
    if rc != 0 || aborted || path.exists() {
        return Err(Error::new("Klasör Geri Dönüşüm Kutusu'na taşınamadı (kod {code}).").with("code", rc));
    }
    Ok(())
}
