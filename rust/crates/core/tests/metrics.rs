//! İşlemci ölçümü: iki ölçüm arasında çalışan süreç 0 görünmemeli.
use spypaper_core::metrics::Metrics;
use std::time::{Duration, Instant};

#[test]
fn busy_process_is_measured() {
    let mut m = Metrics::default();
    let pid = std::process::id();
    assert!(m.sample(pid).unwrap().ram_bytes > 1 << 20);
    let end = Instant::now() + Duration::from_millis(1500);
    while Instant::now() < end {
        std::hint::black_box((0..1000).sum::<u64>());
    }
    let s = m.sample(pid).unwrap();
    let one_core = 100.0 / std::thread::available_parallelism().unwrap().get() as f32;
    assert!(s.cpu > one_core * 0.3 && s.cpu < one_core * 1.5, "{s:?}, bir çekirdek {one_core}");
    assert!(m.sample(4_000_000_000).is_none());
}
