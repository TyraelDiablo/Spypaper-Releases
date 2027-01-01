//! Sunucu sürecinin RAM / işlemci kullanımı.
use std::time::SystemTime;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

#[derive(Default)]
pub struct Metrics {
    sys: System,
    cpus: usize,
}

#[derive(Debug, Clone, Copy)]
pub struct Sample {
    pub ram_bytes: u64,
    /// Bilgisayarın tamamına göre yüzde (0-100). İlk ölçümde 0'dır; art arda ölçümde anlam kazanır.
    pub cpu: f32,
    pub started: SystemTime,
}

impl Metrics {
    pub fn sample(&mut self, pid: u32) -> Option<Sample> {
        if self.cpus == 0 {
            self.cpus = std::thread::available_parallelism().map_or(1, |n| n.get());
        }
        let pid = Pid::from_u32(pid);
        let what = ProcessRefreshKind::nothing().with_memory().with_cpu().without_tasks();
        self.sys.refresh_processes_specifics(ProcessesToUpdate::Some(&[pid]), true, what);
        let p = self.sys.process(pid)?;
        Some(Sample {
            ram_bytes: p.memory(),
            cpu: p.cpu_usage() / self.cpus as f32,
            started: SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(p.start_time()),
        })
    }
}
