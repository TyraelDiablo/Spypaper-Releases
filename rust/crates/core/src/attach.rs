//! Spypaper kapalıyken açık kalan sunucuya yeniden bağlanma (core/attach.py): süreç çalışma klasöründen bulunur,
//! konsol logs/latest.log'dan izlenir, komutlar RCON ile gönderilir.
use crate::clock;
use crate::logline;
use crate::properties::Properties;
use crate::rcon::Rcon;
use crate::util::random_bytes;
use crate::Result;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::time::Duration;
use sysinfo::{Pid, Process, ProcessRefreshKind, ProcessStatus, ProcessesToUpdate, System, UpdateKind};

const RCON_PORT_OFFSET: u16 = 10;

/// RCON açıksa (port, parola).
pub fn rcon_settings(server_path: &Path) -> Option<(u16, String)> {
    let p = Properties::new(server_path);
    let on = p.get("enable-rcon").is_some_and(|v| v.eq_ignore_ascii_case("true"));
    let password = p.get("rcon.password").filter(|s| !s.is_empty())?;
    let port = match p.get("rcon.port").filter(|s| !s.is_empty()) {
        Some(s) => s.parse().ok()?,
        None => 25575,
    };
    on.then_some((port, password))
}

/// Sonradan yeniden bağlanılabilsin diye RCON'u rastgele parolayla açar; zaten açıksa dokunmaz.
pub fn ensure_rcon(server_path: &Path) -> Result<bool> {
    let p = Properties::new(server_path);
    if rcon_settings(server_path).is_some() || !p.exists() {
        return Ok(false);
    }
    let game = p.get("server-port").and_then(|s| s.parse::<u16>().ok()).unwrap_or(25565);
    let port = game.checked_add(RCON_PORT_OFFSET).unwrap_or(25575).to_string();
    let password = URL_SAFE_NO_PAD.encode(random_bytes::<24>());
    p.save(&[
        ("enable-rcon", "true"),
        ("rcon.port", &port),
        ("rcon.password", &password),
        ("broadcast-rcon-to-ops", "false"),
    ])?;
    Ok(true)
}

/// Spypaper'ın başlatmadığı, çalışan sunucu süreci. Başlama zamanı da tutulur: kapanan sürecin numarasını
/// sonradan başka bir program alırsa karışmasın.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Found {
    pub pid: u32,
    started: u64,
}

fn same_dir(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

pub fn find_process(server_path: &Path) -> Option<Found> {
    let mut sys = System::new();
    let what = ProcessRefreshKind::nothing().with_cwd(UpdateKind::Always).without_tasks();
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, what);
    sys.processes()
        .iter()
        .find(|(_, p)| {
            p.name().to_string_lossy().to_lowercase().contains("java")
                && p.status() != ProcessStatus::Zombie
                && p.cwd().is_some_and(|c| same_dir(c, server_path))
        })
        .map(|(pid, p)| Found { pid: pid.as_u32(), started: clock::process_start(&sys, p) })
}

impl Found {
    pub fn alive(&self, sys: &mut System) -> bool {
        let pid = Pid::from_u32(self.pid);
        sys.refresh_processes_specifics(
            ProcessesToUpdate::Some(&clock::needed(pid)),
            true,
            ProcessRefreshKind::nothing().without_tasks(),
        );
        let same = |p: &Process| clock::process_start(sys, p).abs_diff(self.started) <= 1;
        sys.process(pid).is_some_and(|p| same(p) && p.status() != ProcessStatus::Zombie)
    }
}

pub fn connect_rcon(server_path: &Path) -> Option<Rcon> {
    let (port, password) = rcon_settings(server_path)?;
    Rcon::connect(SocketAddr::from((Ipv4Addr::LOCALHOST, port)), &password, Duration::from_secs(5)).ok()
}

/// Büyüyen log dosyasını sondan izler; dosya yenilenince (yeni gün, yeniden başlatma) baştan okur.
pub struct LogTail {
    path: PathBuf,
    file: Option<File>,
    pos: u64,
    partial: Vec<u8>,
}

impl LogTail {
    pub fn at_end(path: PathBuf) -> Self {
        let mut t = Self { path, file: None, pos: 0, partial: Vec::new() };
        if let Ok(mut f) = File::open(&t.path) {
            t.pos = f.seek(SeekFrom::End(0)).unwrap_or(0);
            t.file = Some(f);
        }
        t
    }

    /// Son okumadan beri eklenen tam satırlar (konsol biçiminde, RCON gürültüsü ayıklanmış).
    pub fn poll(&mut self) -> Vec<String> {
        let shrunk = std::fs::metadata(&self.path).is_ok_and(|m| m.len() < self.pos);
        if shrunk {
            self.read_more(); // eski dosyanın kalan satırları
        }
        if shrunk || self.file.is_none() {
            self.file = File::open(&self.path).ok();
            self.pos = 0;
        }
        self.read_more();
        let mut out = Vec::new();
        while let Some(i) = self.partial.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = self.partial.drain(..=i).collect();
            out.extend(logline::normalize(&String::from_utf8_lossy(&line)));
        }
        out
    }

    fn read_more(&mut self) {
        if let Some(f) = &mut self.file {
            self.pos += f.read_to_end(&mut self.partial).unwrap_or(0) as u64;
        }
    }
}

/// Dosyanın son `n` satırı (büyük loglarda yalnızca sondaki parça okunur).
pub fn last_lines(path: &Path, n: usize) -> Vec<String> {
    const WINDOW: u64 = 512 * 1024;
    let Ok(mut f) = File::open(path) else { return Vec::new() };
    let len = f.metadata().map_or(0, |m| m.len());
    let start = len.saturating_sub(WINDOW);
    let mut buf = Vec::new();
    if f.seek(SeekFrom::Start(start)).is_err() || f.read_to_end(&mut buf).is_err() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&buf);
    let skip_cut = usize::from(start > 0); // ilk satır ortasından kesilmiş olabilir
    let lines: Vec<&str> = text.lines().skip(skip_cut).collect();
    lines[lines.len().saturating_sub(n)..].iter().filter_map(|l| logline::normalize(l)).collect()
}
