//! Dünya yedekleri: backups/world_backup_YYYYMMDD_HHMMSS.zip (core/files.py: BackupManager).
use crate::bedrock::is_bedrock;
use crate::properties::Properties;
use crate::server::BackingUp;
use crate::{Error, Event, Result, ServerProcess, State};
use std::fs::{self, File};
use std::io::{self, BufWriter};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};
use walkdir::WalkDir;
use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};

const DEFAULT_DIRS: [&str; 4] = ["world", "world_nether", "world_the_end", "worlds"];

pub struct Backups {
    server: PathBuf,
    owner: Option<ServerProcess>,
}

#[derive(Debug, Clone)]
pub struct BackupFile {
    pub name: String,
    pub size: u64,
    pub modified: SystemTime,
}

#[derive(Debug)]
pub struct Created {
    pub path: PathBuf,
    pub files: usize,
    /// Okunamadığı için yedeğe giremeyen dosyalar. Boş değilse kullanıcıya söylenmeli.
    pub skipped: Vec<String>,
    /// Yedek sayısı sınırı yüzünden silinen eski yedekler.
    pub pruned: Vec<String>,
}

impl Backups {
    pub fn new(server_path: &Path) -> Self {
        Self { server: server_path.to_owned(), owner: None }
    }

    /// Alınan yedekler sunucunun `on_backup` kancalarına da bildirilir.
    pub fn of(server: &ServerProcess) -> Self {
        Self { owner: Some(server.clone()), ..Self::new(&server.profile().path()) }
    }

    pub fn folder(&self) -> PathBuf {
        self.server.join("backups")
    }

    /// Yedeklenecek klasörler: level-name (ve _nether/_the_end), Bedrock'ta `worlds`. level-name geçersizse ya da
    /// klasörü henüz oluşmadıysa varsayılan adlar.
    pub fn world_dirs(&self) -> Vec<String> {
        let existing = |names: Vec<String>| -> Vec<String> {
            names.into_iter().filter(|n| self.server.join(n).is_dir()).collect()
        };
        if !is_bedrock(&self.server) {
            if let Ok(lv) = Properties::new(&self.server).level_name() {
                let found = existing(vec![lv.clone(), format!("{lv}_nether"), format!("{lv}_the_end")]);
                if !found.is_empty() {
                    return found;
                }
            }
        }
        existing(DEFAULT_DIRS.map(String::from).to_vec())
    }

    /// Dünyaları tek zip'e yedekler. Dosya `.part` adıyla yazılır, bitince adını alır: yarım kalan yedek
    /// sağlam yedek gibi görünmez. `keep` > 0 ise en yeni `keep` yedek kalır.
    pub fn create(&self, prefix: &str, keep: usize, mut progress: impl FnMut(usize, usize)) -> Result<Created> {
        let worlds = self.world_dirs();
        if worlds.is_empty() {
            return Err(Error::new("'world' klasörü bulunamadı!"));
        }
        let fail = |e: io::Error| Error::new("Yedek alınamadı: {err}").with("err", e);
        let (mut files, mut skipped) = (Vec::new(), Vec::new());
        for w in &worlds {
            for entry in WalkDir::new(self.server.join(w)).sort_by_file_name() {
                match entry {
                    Ok(e) if e.file_type().is_file() && e.file_name() != "session.lock" => files.push(e.into_path()),
                    Ok(_) => {}
                    Err(e) => skipped.push(e.path().unwrap_or(Path::new(w)).display().to_string()),
                }
            }
        }
        fs::create_dir_all(self.folder()).map_err(fail)?;
        let (path, part) = self.free_name(prefix);
        let written = self.write_zip(&part, &files, &mut skipped, &mut progress);
        if let Err(e) = written.and_then(|()| fs::rename(&part, &path)) {
            let _ = fs::remove_file(&part);
            return Err(fail(e));
        }
        let pruned = self.prune(keep, Some(&path));
        if let Some(s) = self.owner.as_ref().filter(|_| prefix == "world_backup") {
            s.backed_up(&path);
        }
        Ok(Created { path, files: files.len(), skipped, pruned })
    }

    /// Geri alınamaz bir işlemden önceki güvenlik yedeği. Yedeklenecek dünya yoksa None; dosyalardan biri bile
    /// okunamadıysa hata döner ki işlem yapılmasın.
    pub fn safety(&self, prefix: &str) -> Result<Option<PathBuf>> {
        if self.world_dirs().is_empty() {
            return Ok(None);
        }
        let c = self.create(prefix, 0, |_, _| {})?;
        if c.skipped.is_empty() {
            return Ok(Some(c.path));
        }
        let _ = fs::remove_file(&c.path);
        Err(Error::new("Güvenlik yedeği alınamadı, hiçbir şey değiştirilmedi. Okunamayan dosya: {file}")
            .with("file", &c.skipped[0]))
    }

    fn free_name(&self, prefix: &str) -> (PathBuf, PathBuf) {
        let stamp = chrono::Local::now().format("%Y%m%d_%H%M%S");
        let mut name = format!("{prefix}_{stamp}");
        let mut n = 2;
        while self.folder().join(format!("{name}.zip")).exists() {
            name = format!("{prefix}_{stamp}_{n}");
            n += 1;
        }
        (self.folder().join(format!("{name}.zip")), self.folder().join(format!("{name}.zip.part")))
    }

    fn write_zip(
        &self,
        part: &Path,
        files: &[PathBuf],
        skipped: &mut Vec<String>,
        progress: &mut impl FnMut(usize, usize),
    ) -> io::Result<()> {
        let mut z = ZipWriter::new(BufWriter::with_capacity(1 << 20, File::create(part)?));
        for (i, full) in files.iter().enumerate() {
            let rel = full.strip_prefix(&self.server).unwrap_or(full);
            let name = rel.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>().join("/");
            let meta = fs::metadata(full);
            let opt = SimpleFileOptions::default()
                .compression_method(CompressionMethod::Deflated)
                .large_file(meta.as_ref().is_ok_and(|m| m.len() > 3 << 30))
                .last_modified_time(meta.and_then(|m| m.modified()).map(zip_time).unwrap_or_default());
            match File::open(full) {
                Ok(mut f) => {
                    z.start_file(name.clone(), opt)?;
                    if let Err(e) = copy(&mut f, &mut z)? {
                        eprintln!("[yedek] {name}: {e}");
                        z.abort_file()?;
                        skipped.push(name);
                    }
                }
                Err(_) => skipped.push(name),
            }
            progress(i + 1, files.len());
        }
        let out = z.finish()?.into_inner().map_err(|e| e.into_error())?;
        out.sync_all()
    }

    /// Yeniden eskiye.
    pub fn list(&self) -> Vec<BackupFile> {
        let Ok(dir) = fs::read_dir(self.folder()) else { return Vec::new() };
        let mut v: Vec<BackupFile> = dir
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().into_string().ok().filter(|n| n.ends_with(".zip"))?;
                let m = e.metadata().ok().filter(|m| m.is_file())?;
                Some(BackupFile { name, size: m.len(), modified: m.modified().ok()? })
            })
            .collect();
        v.sort_by(|a, b| (b.modified, &b.name).cmp(&(a.modified, &a.name)));
        v
    }

    /// En yeni `keep` yedek kalır (0 = sınırsız). `protect` hiçbir zaman silinmez.
    pub fn prune(&self, keep: usize, protect: Option<&Path>) -> Vec<String> {
        if keep == 0 {
            return Vec::new();
        }
        let safe = protect.and_then(Path::file_name);
        self.list()
            .into_iter()
            .skip(keep)
            .filter(|b| safe != Some(b.name.as_ref()))
            .filter(|b| fs::remove_file(self.folder().join(&b.name)).is_ok())
            .map(|b| b.name)
            .collect()
    }
}

/// Sunucu çalışıyorsa dünya önce diske yazdırılır ve yedek bitene kadar otomatik kayıt durdurulur; yoksa yedekteki
/// bölge dosyaları yarım yazılmış olabilir. Kayıt, yedek başarısız olsa da yeniden açılır.
pub struct SavePause {
    server: ServerProcess,
    resume: bool,
    _busy: BackingUp,
}

impl SavePause {
    pub fn begin(server: &ServerProcess) -> Self {
        Self::with_limit(server, Duration::from_secs(60))
    }

    pub fn with_limit(server: &ServerProcess, limit: Duration) -> Self {
        let mut me = Self { server: server.clone(), resume: false, _busy: server.backing_up() };
        if server.state() != State::Running || !server.can_send() {
            return me;
        }
        if server.is_bedrock() {
            let _ = server.send("save-all"); // "save hold" olur, bir dakika sonra kendiliğinden sürer
            std::thread::sleep(limit.min(Duration::from_secs(3)));
            return me;
        }
        let events = server.subscribe();
        me.resume = server.send("save-off").is_ok();
        if server.send("save-all flush").is_err() {
            return me;
        }
        let end = Instant::now() + limit;
        while let Ok(e) = events.recv_timeout(end.saturating_duration_since(Instant::now())) {
            match e {
                // kayıt kullanıcı tarafından önceden kapatılmış: yedekten sonra da kapalı kalsın
                Event::Line(l) if l.contains("Saving is already turned off") => me.resume = false,
                Event::Line(l) if l.contains("Saved the game") => break,
                Event::State(State::Stopped) => break,
                _ => {}
            }
        }
        me
    }
}

impl Drop for SavePause {
    fn drop(&mut self) {
        if self.resume {
            let _ = self.server.send("save-on");
        }
    }
}

/// Dış hata: zip yazılamadı (disk dolu…), yedek başarısız. İç hata: kaynak okunamadı, yalnızca o dosya atlanır.
pub(crate) fn copy(src: &mut impl io::Read, dst: &mut impl io::Write) -> io::Result<io::Result<()>> {
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        match io::Read::read(src, &mut buf) {
            Ok(0) => return Ok(Ok(())),
            Ok(n) => dst.write_all(&buf[..n])?,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Ok(Err(e)),
        }
    }
}

fn zip_time(t: SystemTime) -> zip::DateTime {
    use chrono::{Datelike, Timelike};
    let t: chrono::DateTime<chrono::Local> = t.into();
    u16::try_from(t.year())
        .ok()
        .and_then(|y| {
            let n = |v: u32| v as u8;
            zip::DateTime::from_date_and_time(y, n(t.month()), n(t.day()), n(t.hour()), n(t.minute()), n(t.second()))
                .ok()
        })
        .unwrap_or_default()
}
