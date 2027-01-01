//! Dünyayı önceden oluşturma: Chunky eklentisi/moduyla (core/pregen.py). İlerleme konsoldaki Chunky satırlarından
//! okunur; istenirse sunucuda oyuncu varken iş durur, boşalınca sürer.
use crate::ServerProcess;
use regex::Regex;
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex};

/// Modrinth'teki proje.
pub const PROJECT: &str = "chunky";
const BUKKIT: [&str; 7] = ["Paper", "Purpur", "Folia", "Spigot", "CraftBukkit", "Bukkit", "Pufferfish"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Stage {
    #[default]
    Idle,
    Running,
    Paused,
    Done,
}

impl Stage {
    pub fn as_str(self) -> &'static str {
        match self {
            Stage::Idle => "idle",
            Stage::Running => "running",
            Stage::Paused => "paused",
            Stage::Done => "done",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Progress {
    pub stage: Stage,
    pub percent: f64,
    pub eta: String,
    /// Saniyede chunk.
    pub rate: f64,
    /// Oyuncu girince duraklat.
    pub auto_pause: bool,
    /// Oyuncu girdiği için panel duraklattı; sunucu boşalınca sürer.
    pub waiting: bool,
}

impl Default for Progress {
    fn default() -> Self {
        Self { stage: Stage::Idle, percent: 0.0, eta: String::new(), rate: 0.0, auto_pause: true, waiting: false }
    }
}

#[derive(Clone, Default)]
pub struct Pregen(Arc<Mutex<Progress>>);

pub fn installed(folder: &Path) -> bool {
    let chunky = |n: &str| n.starts_with("chunky") && n.ends_with(".jar");
    std::fs::read_dir(folder)
        .is_ok_and(|d| d.flatten().any(|e| chunky(&e.file_name().to_string_lossy().to_lowercase())))
}

/// Chunky'nin beklediği ad: Bukkit'te dünya klasörü, diğerlerinde boyut kimliği. `dim`: overworld | nether | end
pub fn world_name(software: &str, level: &str, dim: &str) -> Option<String> {
    let (folder, id) = match dim {
        "overworld" => ("", "overworld"),
        "nether" => ("_nether", "the_nether"),
        "end" => ("_the_end", "the_end"),
        _ => return None,
    };
    Some(if BUKKIT.contains(&software) { format!("{level}{folder}") } else { format!("minecraft:{id}") })
}

pub fn start_commands(world: &str, x: i64, z: i64, radius: i64) -> Vec<String> {
    vec![
        format!("chunky world {world}"),
        "chunky shape square".into(),
        format!("chunky center {x} {z}"),
        format!("chunky radius {radius}"),
        "chunky start".into(),
    ]
}

impl Pregen {
    pub fn get(&self) -> Progress {
        self.0.lock().unwrap().clone()
    }

    pub fn set_auto_pause(&self, on: bool) {
        self.0.lock().unwrap().auto_pause = on;
    }

    /// Panelden başlatıldı, duraklatıldı ya da iptal edildi.
    pub fn set(&self, stage: Stage) {
        let mut p = self.0.lock().unwrap();
        if stage == Stage::Running && p.stage != Stage::Paused {
            (p.percent, p.eta) = (0.0, String::new());
        }
        (p.stage, p.waiting) = (stage, false);
    }

    /// Konsol satırı.
    pub fn feed(&self, line: &str) {
        static STEP: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"(?i)\[Chunky\] Task running for \S+\. Processed: \d+ chunks \(([\d.,]+)%\), ETA: ([\d:]+), Rate: ([\d.,]+) cps")
                .unwrap()
        });
        static DONE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\[Chunky\] Task finished for").unwrap());
        static STOP: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"(?i)\[Chunky\] Task (paused|stopped|cancell?ed) for").unwrap());
        let unknown = line.contains("Unknown or incomplete command") || line.contains("Unknown command");
        if !line.contains("hunky] ") && !unknown {
            return;
        }
        let mut p = self.0.lock().unwrap();
        if unknown {
            // Chunky kurulmuş ama sunucu o zamandan beri yeniden başlatılmamış: başlamış gibi görünmesin
            if p.stage == Stage::Running && p.percent == 0.0 {
                p.stage = Stage::Idle;
            }
            return;
        }
        let n = |s: &str| s.replace(',', ".").parse().unwrap_or(0.0);
        if let Some(c) = STEP.captures(line) {
            (p.percent, p.eta, p.rate) = (n(&c[1]), c[2].to_owned(), n(&c[3]));
            if p.stage != Stage::Paused {
                p.stage = Stage::Running;
            }
        } else if DONE.is_match(line) {
            (p.stage, p.percent, p.eta) = (Stage::Done, 100.0, String::new());
        } else if let Some(c) = STOP.captures(line) {
            let word = c[1].to_lowercase();
            if word == "paused" {
                p.stage = Stage::Paused;
            } else if !(word == "stopped" && p.stage == Stage::Paused) {
                p.stage = Stage::Idle; // duraklatınca Chunky ardından "stopped" da yazar
            }
        }
    }

    /// Her saniye: oyuncu girince duraklat, boşalınca sürdür. Sunucu kapanınca durum sıfırlanır.
    pub fn tick(&self, server: &ServerProcess, online: impl Fn() -> usize) {
        let now = self.get();
        if !matches!(now.stage, Stage::Running | Stage::Paused) {
            return;
        }
        if !server.is_running() {
            return self.set(Stage::Idle);
        }
        if !now.auto_pause {
            return;
        }
        let (cmd, stage) = match (online() > 0, now.stage) {
            (true, Stage::Running) => ("chunky pause", Stage::Paused),
            (false, Stage::Paused) if now.waiting => ("chunky continue", Stage::Running),
            _ => return,
        };
        if server.send(cmd).is_ok() {
            let mut p = self.0.lock().unwrap();
            (p.stage, p.waiting) = (stage, stage == Stage::Paused);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_is_read_from_the_console() {
        let p = Pregen::default();
        p.set(Stage::Running);
        p.feed("[12:00:00 INFO]: Unknown or incomplete command, see below for error");
        assert_eq!(p.get().stage, Stage::Idle);
        p.feed("[12:00:00 INFO]: [Chunky] Task running for world. Processed: 1200 chunks (12,50%), ETA: 0:10:05, Rate: 85.5 cps, Current: 1, 2");
        let g = p.get();
        assert_eq!((g.stage, g.percent, g.eta.as_str(), g.rate), (Stage::Running, 12.5, "0:10:05", 85.5));
        p.feed("[Chunky] Task paused for world.");
        p.feed("[Chunky] Task stopped for world.");
        assert_eq!(p.get().stage, Stage::Paused);
        p.set(Stage::Running);
        assert_eq!((p.get().stage, p.get().percent), (Stage::Running, 12.5));
        p.feed("[Chunky] Task cancelled for world.");
        assert_eq!(p.get().stage, Stage::Idle);
        p.feed("<Ali> Task finished for");
        assert_eq!(p.get().stage, Stage::Idle);
        p.feed("[Chunky] Task finished for world. Processed: 1 chunks (100.00%)");
        assert_eq!((p.get().stage, p.get().percent), (Stage::Done, 100.0));
        assert_eq!(world_name("Paper", "dünya", "nether").unwrap(), "dünya_nether");
        assert_eq!(world_name("Fabric", "world", "end").unwrap(), "minecraft:the_end");
        assert_eq!(world_name("Fabric", "world", "x; op Ali"), None);
    }
}
