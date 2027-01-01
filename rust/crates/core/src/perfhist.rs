//! Performans geçmişi: `<sunucu>/.spypaper/perf/YYYYMMDD.csv` (core/perfhist.py ile aynı biçim).
//! Satır: saat;tps;mspt;ram_mb;işlemci;oyuncu. Boş alan "ölçülemedi" demektir.
use chrono::{Duration, NaiveDate, NaiveDateTime, NaiveTime};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const KEEP_DAYS: i64 = 8;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Values {
    pub tps: Option<f64>,
    pub mspt: Option<f64>,
    pub ram_mb: Option<f64>,
    pub cpu: Option<f64>,
    pub players: Option<f64>,
}

pub struct PerfHistory {
    dir: PathBuf,
    /// Son yazma ve son temizlik günü.
    last: Mutex<(Option<NaiveDateTime>, Option<NaiveDate>)>,
}

impl PerfHistory {
    pub fn new(server_path: &Path) -> Self {
        Self { dir: server_path.join(".spypaper").join("perf"), last: Mutex::default() }
    }

    fn file(&self, day: NaiveDate) -> PathBuf {
        self.dir.join(format!("{}.csv", day.format("%Y%m%d")))
    }

    /// Dakikada bir yazar; zamanı gelmediyse `values` hiç çağrılmaz.
    pub fn tick(&self, now: NaiveDateTime, values: impl FnOnce() -> Values) -> std::io::Result<bool> {
        let mut last = self.last.lock().unwrap();
        // saat geri alındıysa beklenmez
        if last.0.is_some_and(|t| (0..60).contains(&(now - t).num_seconds())) {
            return Ok(false);
        }
        last.0 = Some(now);
        self.write(now, &values())?;
        if last.1 != Some(now.date()) {
            last.1 = Some(now.date());
            self.prune(now.date());
        }
        Ok(true)
    }

    pub fn write(&self, now: NaiveDateTime, v: &Values) -> std::io::Result<()> {
        let f = |v: Option<f64>, digits: usize| v.map_or(String::new(), |v| format!("{v:.digits$}"));
        fs::create_dir_all(&self.dir)?;
        let mut file = fs::OpenOptions::new().create(true).append(true).open(self.file(now.date()))?;
        let line = [f(v.tps, 2), f(v.mspt, 2), f(v.ram_mb, 0), f(v.cpu, 1), f(v.players, 0)].join(";");
        file.write_all(format!("{};{line}\n", now.format("%H:%M:%S")).as_bytes())
    }

    fn prune(&self, today: NaiveDate) {
        let cut = (today - Duration::days(KEEP_DAYS)).format("%Y%m%d").to_string();
        for e in fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let day = name.strip_suffix(".csv").filter(|d| d.len() == 8 && d.bytes().all(|b| b.is_ascii_digit()));
            if day.is_some_and(|d| d < cut.as_str()) {
                let _ = fs::remove_file(e.path());
            }
        }
    }

    /// Son `hours` saat, eskiden yeniye.
    pub fn load(&self, hours: i64, now: NaiveDateTime) -> Vec<(NaiveDateTime, Values)> {
        let start = now - Duration::hours(hours);
        let days = start.date().iter_days().take_while(|d| *d <= now.date());
        let mut out = Vec::new();
        for day in days {
            let Ok(text) = fs::read_to_string(self.file(day)) else { continue };
            out.extend(text.lines().filter_map(|l| {
                let p: Vec<&str> = l.trim().split(';').collect();
                let [time, tps, mspt, ram, cpu, players] = p.as_slice() else { return None };
                let at = day.and_time(NaiveTime::parse_from_str(time, "%H:%M:%S").ok()?);
                let n = |s: &str| s.parse().ok();
                let v = Values { tps: n(tps), mspt: n(mspt), ram_mb: n(ram), cpu: n(cpu), players: n(players) };
                (at >= start && at <= now).then_some((at, v))
            }));
        }
        out
    }
}

/// (en düşük, ortalama, en yüksek)
pub fn summary(samples: &[(NaiveDateTime, Values)], key: impl Fn(&Values) -> Option<f64>) -> Option<(f64, f64, f64)> {
    let v: Vec<f64> = samples.iter().filter_map(|(_, v)| key(v)).collect();
    let min = v.iter().copied().reduce(f64::min)?;
    let max = v.iter().copied().reduce(f64::max)?;
    Some((min, v.iter().sum::<f64>() / v.len() as f64, max))
}

/// En düşük TPS anları.
pub fn worst_moments(samples: &[(NaiveDateTime, Values)], n: usize) -> Vec<(NaiveDateTime, Values)> {
    let mut v: Vec<_> = samples.iter().filter(|(_, v)| v.tps.is_some()).copied().collect();
    v.sort_by(|a, b| a.1.tps.unwrap().total_cmp(&b.1.tps.unwrap()));
    v.truncate(n);
    v
}
