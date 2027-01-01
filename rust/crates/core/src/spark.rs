//! Kasma analizi: spark profilcisi (core/spark.py). Paper ailesi 1.21'den beri spark'ı içinde taşır; Fabric, NeoForge
//! ve Forge'da modu kurulur. Ölçüm bitince spark raporu kendi sitesine yükler ve bağlantısını konsola yazar.
use crate::error::{Error, Result};
use crate::software::{Installed, Kind};
use crate::ServerProcess;
use regex::Regex;
use serde::Serialize;
use std::fs;
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

pub const PROJECT: &str = "spark";
pub const SECONDS: u64 = 60;
/// Raporun yüklenmesi için pay.
const UPLOAD: Duration = Duration::from_secs(30);

pub fn supported(k: Kind) -> bool {
    k.is_modded() || matches!(k, Kind::Paper | Kind::Purpur | Kind::Folia)
}

pub fn installed(server: &Path, now: &Installed) -> bool {
    let mut v = now.version.split('.').map(|x| x.parse::<u32>().unwrap_or(0));
    let bundled = !now.kind.is_modded() && (v.next().unwrap_or(0), v.next().unwrap_or(0)) >= (1, 21);
    let folder = server.join(if now.kind.is_modded() { "mods" } else { "plugins" });
    bundled
        || fs::read_dir(folder).into_iter().flatten().flatten().any(|e| {
            let n = e.file_name().to_string_lossy().to_lowercase();
            n.starts_with("spark") && n.ends_with(".jar")
        })
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Report {
    pub busy: bool,
    /// Süre doldu ama rapor gelmedi.
    pub failed: bool,
    pub url: String,
    /// `spark health` çıktısı.
    pub health: Vec<String>,
    #[serde(skip)]
    until: Option<Instant>,
}

#[derive(Clone, Default)]
pub struct Spark(Arc<Mutex<Report>>);

impl Spark {
    pub(crate) fn new(server: &ServerProcess) -> Self {
        let me = Self::default();
        let m = me.clone();
        server.on_line(move |l| m.feed(l));
        me
    }

    pub fn start(&self, server: &ServerProcess) -> Result<()> {
        let mut r = self.0.lock().unwrap();
        if r.busy {
            return Err(Error::new("Ölçüm zaten sürüyor."));
        }
        server.send("spark health --memory")?;
        server.send(&format!("spark profiler start --timeout {SECONDS}"))?;
        let until = Instant::now() + Duration::from_secs(SECONDS) + UPLOAD;
        *r = Report { busy: true, until: Some(until), ..Report::default() };
        Ok(())
    }

    pub fn get(&self) -> Report {
        let mut r = self.0.lock().unwrap();
        if r.busy && r.until.is_some_and(|t| Instant::now() > t) {
            (r.busy, r.failed) = (false, true);
        }
        r.clone()
    }

    fn feed(&self, line: &str) {
        static URL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"https://spark\.lucko\.me/[A-Za-z0-9]+").unwrap());
        static NOISE: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"\x1b\[[0-9;]*m|§.|^(?:\[[^\]]*\]\s*:?\s*)+").unwrap());
        let mut r = self.0.lock().unwrap();
        if !r.busy {
            return;
        }
        if let Some(m) = URL.find(line) {
            (r.busy, r.url) = (false, m.as_str().to_owned());
            return;
        }
        let low = line.to_lowercase();
        if (line.contains('⚡') || low.contains("spark") || !r.health.is_empty())
            && r.health.len() < 80
            && !low.contains("profiler")
        {
            let text = NOISE.replace_all(line, "").trim().to_owned();
            if !text.is_empty() {
                r.health.push(text);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_report_is_collected_from_the_console() {
        let s = Spark::default();
        s.feed("[12:00:00 INFO]: https://spark.lucko.me/eski");
        *s.0.lock().unwrap() = Report { busy: true, until: Some(Instant::now() + UPLOAD), ..Report::default() };
        for l in [
            "[12:00:00 INFO]: Ali joined",
            "[12:00:01 INFO]: [⚡] TPS from last 5s",
            "[12:00:01 INFO]:  *20.0",
            "[12:00:01 INFO]: [⚡] Profiler is now running",
        ] {
            s.feed(l);
        }
        assert_eq!(s.get().health, ["TPS from last 5s", "*20.0"]);
        s.feed("[12:01:01 INFO]: https://spark.lucko.me/aBc12");
        let r = s.get();
        assert!(!r.busy && !r.failed && r.url == "https://spark.lucko.me/aBc12");
        let now = |kind, v: &str| Installed { kind, version: v.into(), label: String::new() };
        let d = tempfile::tempdir().unwrap();
        assert!(installed(d.path(), &now(Kind::Paper, "1.21.4")) && !installed(d.path(), &now(Kind::Paper, "1.20.6")));
        assert!(installed(d.path(), &now(Kind::Purpur, "26.3")) && !installed(d.path(), &now(Kind::Fabric, "26.3")));
    }
}
