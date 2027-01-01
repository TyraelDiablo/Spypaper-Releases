//! Sunucu sürecinin RAM / işlemci kullanımı.
use std::time::{Duration, Instant, SystemTime};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

#[derive(Default)]
pub struct Metrics {
    sys: System,
    /// Önceki ölçüm: süreç, an, o ana kadar harcadığı işlemci süresi (ms).
    last: Option<(u32, Instant, u64)>,
}

#[derive(Debug, Clone, Copy)]
pub struct Sample {
    pub ram_bytes: u64,
    /// Önceki ölçümden bu yana, bilgisayarın tamamına göre yüzde (0-100). Sürecin ilk ölçümünde 0'dır.
    pub cpu: f32,
    pub started: SystemTime,
}

impl Metrics {
    pub fn sample(&mut self, pid: u32) -> Option<Sample> {
        let id = Pid::from_u32(pid);
        let what = ProcessRefreshKind::nothing().with_memory().with_cpu().without_tasks();
        self.sys.refresh_processes_specifics(ProcessesToUpdate::Some(&[id]), true, what);
        let p = self.sys.process(id)?;
        let (now, used) = (Instant::now(), p.accumulated_cpu_time());
        // sysinfo'nun kendi yüzdesi bütün işlemcilerin de okunmasını ister; süreden hesaplamak yeterli
        let cpu = match self.last {
            Some((old, at, before)) if old == pid && now > at => {
                let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f64;
                let wall = now.duration_since(at).as_secs_f64() * 1000.0 * cores;
                (used.saturating_sub(before) as f64 / wall * 100.0).min(100.0) as f32
            }
            _ => 0.0,
        };
        self.last = Some((pid, now, used));
        Some(Sample {
            ram_bytes: p.memory(),
            cpu,
            started: SystemTime::UNIX_EPOCH + Duration::from_secs(p.start_time()),
        })
    }
}
