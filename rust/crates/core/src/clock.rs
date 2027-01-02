//! Android'in saat farkları. Başka sistemlerde bir şey yapmaz.
//!
//! - Saat dilimi dosyasının yeri ortam değişkeninden okunur ve sürüme göre değişir; chrono onu bulamayınca sessizce UTC
//!   kullanır (Türkiye'de her saat 3 saat geri kalır, görevler geç çalışır). Termux'taki Java da `TZ` yoksa GMT sayar.
//! - Uygulamalar /proc/stat'ı okuyamaz; sysinfo bu yüzden süreçlerin başlama zamanını yanlış hesaplar.
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::{SystemTime, UNIX_EPOCH};
use sysinfo::{Pid, Process, System};

/// Spypaper'ın açıldığı an (unix saniyesi).
static START: LazyLock<u64> = LazyLock::new(|| SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()));

/// Programın ilk işi olmalı: ortam değişkenleri başka iş parçacığı açılmadan değişir.
pub fn init() {
    LazyLock::force(&START);
    if !cfg!(target_os = "android") {
        return;
    }
    if std::env::var_os("TZ").is_none() {
        if let Ok(name) = iana_time_zone::get_timezone() {
            std::env::set_var("TZ", name); // sunucunun Java'sı da aynı saati kullansın
        }
    }
    const ROOT: &str = "/apex/com.android.tzdata";
    if Path::new(ROOT).join("etc/tz/tzdata").is_file() {
        std::env::set_var("ANDROID_TZDATA_ROOT", ROOT);
    } else if let Some(file) = newest(&Path::new(ROOT).join("etc/tz/versioned")) {
        let root = std::env::home_dir().unwrap_or_default().join(".cache").join("spypaper-tz");
        if link(&file, &root.join("etc").join("tz").join("tzdata")).is_ok() {
            std::env::set_var("ANDROID_TZDATA_ROOT", root);
        }
    }
}

/// `versioned/8/tzdata`: en yüksek numaralısı. Klasör listelenemiyorsa numaralar denenir.
fn newest(dir: &Path) -> Option<PathBuf> {
    (1..100).rev().map(|n| dir.join(n.to_string()).join("tzdata")).find(|p| p.is_file())
}

fn link(file: &Path, at: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(at.parent().expect("üst klasör"))?;
    let _ = std::fs::remove_file(at);
    #[cfg(unix)]
    return std::os::unix::fs::symlink(file, at);
    #[cfg(not(unix))]
    std::fs::copy(file, at).map(drop)
}

fn me() -> Pid {
    Pid::from_u32(std::process::id())
}

/// `process_start` için okunması gereken süreçler (aynı numara iki kez verilirse sysinfo hiçbirini döndürmez).
pub fn needed(pid: Pid) -> Vec<Pid> {
    if cfg!(target_os = "android") && pid != me() {
        vec![pid, me()]
    } else {
        vec![pid]
    }
}

/// Sürecin başladığı an (unix saniyesi).
pub fn process_start(sys: &System, p: &Process) -> u64 {
    if cfg!(target_os = "android") {
        relative(sys, p)
    } else {
        p.start_time()
    }
}

/// Spypaper'ın ne zaman açıldığı bilinir; aradaki fark iki yanlış değer arasında da doğrudur.
fn relative(sys: &System, p: &Process) -> u64 {
    let mine = sys.process(me()).map_or(0, Process::start_time);
    (*START + p.start_time()).saturating_sub(mine)
}

/// Spypaper'ın gördüğü saat ve dilimi.
pub fn describe() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M:%S %:z").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate};

    #[test]
    fn start_is_measured_from_our_own() {
        let real = {
            let mut sys = System::new();
            sys.refresh_processes_specifics(ProcessesToUpdate::Some(&[me()]), true, ProcessRefreshKind::nothing());
            sys.process(me()).unwrap().start_time()
        };
        init();
        let late = START.saturating_sub(real); // denemede Spypaper'dan sonra başlatıldı
        std::thread::sleep(std::time::Duration::from_secs(2));
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "clock::tests::wait"])
            .spawn()
            .unwrap();
        let id = Pid::from_u32(child.id());
        let mut sys = System::new();
        sys.refresh_processes_specifics(ProcessesToUpdate::Some(&[id, me()]), true, ProcessRefreshKind::nothing());
        let p = sys.process(id).unwrap();
        let diff = relative(&sys, p) as i64 - late as i64 - p.start_time() as i64;
        let _ = child.kill();
        let _ = child.wait();
        assert!(diff.abs() <= 1, "{diff}");
    }

    #[test]
    #[ignore = "üstteki denemenin çocuğu"]
    fn wait() {
        std::thread::sleep(std::time::Duration::from_secs(5));
    }

    #[test]
    fn newest_time_zone_file_is_linked() {
        let d = tempfile::tempdir().unwrap();
        for n in ["3", "8", "10"] {
            std::fs::create_dir_all(d.path().join(n)).unwrap();
            std::fs::write(d.path().join(n).join("tzdata"), n).unwrap();
        }
        let file = newest(d.path()).unwrap();
        let at = d.path().join("x/etc/tz/tzdata");
        link(&file, &at).unwrap();
        link(&file, &at).unwrap(); // ikinci açılış
        assert_eq!(std::fs::read_to_string(at).unwrap(), "10");
        assert!(newest(&d.path().join("yok")).is_none());
    }
}
