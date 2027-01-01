//! Güncellemeden önce deneme (core/trial.py): sunucunun kopyasına yeni yazılım kurulup açılır; açılmazsa asıl sunucuya
//! dokunulmaz. Kopya sunucunun yanındaki `.spypaper-trial-<ad>` klasörüne alınır ve her durumda silinir.
use crate::blame::{crash_text, suspects, Suspect};
use crate::error::{Error, Result};
use crate::properties::Properties;
use crate::{ServerProcess, ServerProfile, Settings, State};
use std::fs;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};
use walkdir::WalkDir;

/// Açılması için beklenen en uzun süre (büyük dünyaların dönüştürülmesi sürebilir).
const LIMIT: Duration = Duration::from_secs(15 * 60);
const SKIP: [&str; 11] = [
    "backups",
    "logs",
    "crash-reports",
    "cache",
    "bluemap",
    "libraries",
    "versions",
    ".paper-remapped",
    ".spypaper",
    "spypaper_resourcepack.zip",
    "spypaper_deleted_files",
];

fn fail(e: impl std::fmt::Display) -> Error {
    Error::new("İşlem başarısız: {e}").with("e", e)
}

/// Deneme kopyası; bırakılınca silinir.
pub struct Trial(PathBuf);

impl Drop for Trial {
    fn drop(&mut self) {
        for _ in 0..10 {
            let _ = fs::remove_dir_all(&self.0);
            if !self.0.exists() {
                break;
            }
            thread::sleep(Duration::from_secs(1)); // Windows'ta java dosyaları hemen bırakmayabilir
        }
    }
}

pub struct Outcome {
    pub ok: bool,
    /// Açılmadıysa konsoldaki hataların sonu.
    pub lines: Vec<String>,
    pub suspects: Vec<Suspect>,
}

impl Trial {
    /// `step(n, toplam)` `false` dönerse iptal edilir.
    pub fn copy(server: &Path, step: &mut dyn FnMut(usize, usize) -> bool) -> Result<Self> {
        let (Some(parent), Some(name)) = (server.parent(), server.file_name()) else {
            return Err(Error::new("Klasör bulunamadı"));
        };
        let me = Self(parent.join(format!(".spypaper-trial-{}", name.to_string_lossy())));
        if me.0.exists() {
            fs::remove_dir_all(&me.0).map_err(fail)?; // yarıda kalmış eski deneme
        }
        let wanted = |e: &walkdir::DirEntry| {
            let n = e.file_name().to_string_lossy();
            n != "session.lock" && !(e.depth() == 1 && SKIP.contains(&n.as_ref()))
        };
        let all = WalkDir::new(server).into_iter().filter_entry(wanted);
        let files: Vec<PathBuf> =
            all.flatten().filter(|e| e.file_type().is_file()).map(walkdir::DirEntry::into_path).collect();
        for (i, f) in files.iter().enumerate() {
            let to = me.0.join(f.strip_prefix(server).unwrap_or(f));
            fs::create_dir_all(to.parent().unwrap_or(&me.0)).map_err(fail)?;
            fs::copy(f, &to).map_err(fail)?;
            if !step(i + 1, files.len()) {
                return Err(Error::new("İptal edildi."));
            }
        }
        Ok(me)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    /// Kopyayı boş bir portta, RCON ve sorgu kapalıyken açar; hazır olunca kapatır.
    pub fn run(
        &self,
        like: &ServerProfile,
        jar: &str,
        java: &str,
        log: &mut dyn FnMut(&str),
        alive: &dyn Fn() -> bool,
    ) -> Result<Outcome> {
        let port = TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).map_err(fail)?.port().to_string();
        let props = Properties::new(&self.0);
        if props.exists() {
            props.save(&[("server-port", &port), ("enable-rcon", "false"), ("enable-query", "false")])?;
        }
        let p =
            Settings::open(self.0.join(".spypaper-trial.json"))?.add_server(&self.0.to_string_lossy(), &like.name())?;
        p.set("java_path", java)?;
        for k in ["ram_min", "ram_max", "java_args"] {
            p.set(k, like.get(k))?;
        }
        p.set("jar_name", jar)?;
        p.set("rcon_attach", false)?;
        let server = ServerProcess::new(p);
        server.start()?;
        let (start, mut ok) = (Instant::now(), false);
        while start.elapsed() < LIMIT && alive() {
            match server.state() {
                State::Running => {
                    ok = true;
                    break;
                }
                State::Stopped => break,
                _ => {}
            }
            if let Some(l) = server.history().last() {
                log(l);
            }
            thread::sleep(Duration::from_millis(500));
        }
        if server.is_running() {
            let _ = server.stop();
            let end = Instant::now() + Duration::from_secs(60);
            while server.is_running() && Instant::now() < end {
                thread::sleep(Duration::from_millis(300));
            }
            if server.is_running() {
                let _ = server.kill();
            }
        }
        if !alive() {
            return Err(Error::new("İptal edildi."));
        }
        let lines = server.history();
        let bad = |l: &&String| ["ERROR", "Exception", "FATAL"].iter().any(|w| l.contains(w));
        let errors: Vec<String> = lines.iter().filter(bad).cloned().collect();
        let shown = if errors.is_empty() { &lines } else { &errors };
        Ok(Outcome {
            ok,
            lines: shown[shown.len().saturating_sub(6)..].to_vec(),
            suspects: if ok { Vec::new() } else { suspects(&crash_text(&self.0, &lines), &self.0) },
        })
    }
}
