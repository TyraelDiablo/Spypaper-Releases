//! TPS / MSPT ölçümü (core/perf.py). Panel sunucunun dışında olduğu için değerleri sunucuya kendi komutuyla sorar
//! (`tps`, `mspt`, `tick query`, `forge tps`…) ve yanıtı konsoldan okur; yanıt satırları konsolda gösterilmez.
//! Kullanıcı o sırada kendisi bir komut gönderirse gizleme hemen biter.
use crate::logwatch;
use crate::settings::truthy;
use crate::{detect, ServerProcess, State};
use chrono::NaiveDateTime;
use regex::Regex;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

pub const INTERVAL: Duration = Duration::from_secs(15);
/// Yanıt bekleme ve gizleme süresi.
const WINDOW: Duration = Duration::from_secs(4);
const KEEP: usize = 6 * 3600 / 15;
/// Art arda bu kadar yanıtsız sorgudan sonra ölçüm durur.
const FAIL_LIMIT: u32 = 3;

const PAPER: [&str; 7] = ["Paper", "Purpur", "Folia", "Pufferfish", "Leaf", "Leaves", "Gale"];
const SPIGOT: [&str; 3] = ["Spigot", "CraftBukkit", "Bukkit"];

// Java sistem diline göre ondalık nokta ya da virgül yazar (20,0)
macro_rules! rx {
    ($name:ident, $pat:expr) => {
        static $name: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(&$pat.replace("NUM", r"(\d+(?:[.,]\d+)?)")).unwrap());
    };
}
rx!(COLOR, r"\x1b\[[0-9;]*[A-Za-z]|§.");
rx!(PAPER_TPS, r"TPS from last [\dsm, ]+:\s*\*?NUM");
rx!(MSPT_HEAD, r"Server tick times \(avg/min/max\)");
rx!(MSPT_VALS, r"NUM/NUM/NUM");
rx!(QUERY_AVG, r"Average time per tick:\s*NUM\s*ms");
rx!(QUERY_RATE, r"Target tick rate:\s*NUM");
rx!(FORGE, r"Overall\s*:.*?Mean tick time:\s*NUM\s*ms.*?Mean TPS:\s*NUM");
rx!(NEO, r"Overall\s*:\s*NUM\s*TPS\s*\(NUM\s*ms/tick\)");
rx!(
    HIDE,
    concat!(
        r"^(?:TPS from last|Server tick times|\s*[◴⏲]?\s*[\d.,]+/[\d.,]+/[\d.,]+|The game is running|The game is sprinting|",
        r"The game is frozen|Target tick rate|Average time per tick|Percentiles|Dim(?:ension)?\s|Overall\s*:|",
        r".*\bTPS\s*\([\d.,]+\s*ms/tick\)|.*Mean tick time:|",
        r"Unknown or incomplete command|Unknown command|.*<--\[HERE\]|Incorrect argument)"
    )
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Ok,
    Waiting,
    Unsupported,
    Off,
    Stopped,
}

impl Status {
    /// Arayüzde gösterilecek metin (çeviri anahtarı); ölçüm varsa boş.
    pub fn label(self) -> &'static str {
        match self {
            Status::Ok => "",
            Status::Waiting => "Ölçüm bekleniyor…",
            Status::Unsupported => "Bu sunucu TPS bilgisi vermiyor (1.20.3'ten eski vanilla ya da Fabric).",
            Status::Off => "TPS ölçümü kapalı.",
            Status::Stopped => "Sunucu kapalı.",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    pub time: NaiveDateTime,
    /// İkisi de boşsa: sunucu yeniden başladı, grafikte boşluk.
    pub tps: Option<f64>,
    pub mspt: Option<f64>,
}

/// Bir sorgunun yanıtından okunanlar.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Reply {
    pub tps: Option<f64>,
    pub mspt: Option<f64>,
    rate: Option<f64>,
    unknown: bool,
    mspt_next: bool,
}

/// Yazılım ve sürüme göre gönderilecek komutlar; boşsa ölçülemez.
pub fn probes(software: &str, version: &str) -> &'static [&'static str] {
    let v: Vec<u32> = version.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse().ok()).take(3).collect();
    match software {
        s if s.starts_with("Bedrock") => &[],
        s if PAPER.contains(&s) => &["tps", "mspt"],
        s if SPIGOT.contains(&s) => &["tps"],
        "Forge" => &["forge tps"],
        "NeoForge" => &["neoforge tps"],
        _ if version.is_empty() || v.as_slice() >= [1, 20, 3].as_slice() => &["tick query"],
        _ => &[],
    }
}

impl Reply {
    /// Konsol satırı yanıtın parçasıysa `true`.
    pub fn read_line(&mut self, line: &str) -> bool {
        let clean = COLOR.replace_all(line, "");
        self.read(logwatch::message(&clean).trim())
    }

    fn read(&mut self, msg: &str) -> bool {
        if !HIDE.is_match(msg) {
            return false;
        }
        let num = |s: &str| s.replace(',', ".").parse::<f64>().ok();
        let one = |r: &Regex| r.captures(msg).and_then(|c| num(&c[1]));
        let two = |r: &Regex| r.captures(msg).and_then(|c| Some((num(&c[1])?, num(&c[2])?)));
        if std::mem::take(&mut self.mspt_next) {
            if let Some(v) = one(&MSPT_VALS) {
                self.mspt = Some(v);
                return true;
            }
        }
        if let Some(v) = one(&PAPER_TPS) {
            self.tps = Some(v.min(20.0));
        } else if MSPT_HEAD.is_match(msg) {
            self.mspt_next = true;
        } else if let Some(v) = one(&QUERY_RATE) {
            self.rate = Some(v);
        } else if let Some(v) = one(&QUERY_AVG) {
            self.mspt = Some(v);
        } else if let Some((ms, tps)) = two(&FORGE) {
            (self.mspt, self.tps) = (Some(ms), Some(tps.min(20.0)));
        } else if let Some((tps, ms)) = two(&NEO) {
            (self.mspt, self.tps) = (Some(ms), Some(tps.min(20.0)));
        } else if ["Unknown or incomplete command", "Unknown command", "Incorrect argument"]
            .iter()
            .any(|p| msg.starts_with(p))
        {
            self.unknown = true;
        }
        true
    }

    /// `tick query` TPS yazmaz: ortalama süreden hesaplanır.
    pub fn tps(&self) -> Option<f64> {
        self.tps.or_else(|| {
            let (ms, rate) = (self.mspt?, self.rate.unwrap_or(20.0));
            let t = if ms > 0.0 { rate.min(1000.0 / ms) } else { rate };
            Some((t * 100.0).round() / 100.0)
        })
    }
}

struct Shared {
    /// Yanıt penceresinin sonu; yalnızca bu süre içinde satır gizlenir.
    until: Option<Instant>,
    reply: Reply,
}

struct Monitor {
    status: Status,
    samples: VecDeque<Sample>,
    probes: Option<&'static [&'static str]>,
    next: Instant,
    fails: u32,
    run: u64,
}

pub struct Perf {
    server: ServerProcess,
    shared: Arc<Mutex<Shared>>,
    /// Gönderilen komut panelin kendi sorgusu mu?
    asking: Arc<AtomicBool>,
    mon: Mutex<Monitor>,
}

impl Perf {
    pub fn new(server: &ServerProcess) -> Self {
        let shared = Arc::new(Mutex::new(Shared { until: None, reply: Reply::default() }));
        let asking = Arc::new(AtomicBool::new(false));
        let s = shared.clone();
        server.add_filter(move |line| {
            let mut s = s.lock().unwrap();
            if s.until.is_none_or(|u| Instant::now() > u + Duration::from_secs(1)) {
                return false;
            }
            s.reply.read_line(line)
        });
        let (s, a) = (shared.clone(), asking.clone());
        server.on_send(move |_| {
            if !a.load(Ordering::SeqCst) {
                s.lock().unwrap().until = None;
            }
        });
        let mon = Monitor {
            status: Status::Stopped,
            samples: VecDeque::new(),
            probes: None,
            next: Instant::now(),
            fails: 0,
            run: 0,
        };
        Self { server: server.clone(), shared, asking, mon: Mutex::new(mon) }
    }

    pub fn enabled(&self) -> bool {
        let v = self.server.profile().get("perf_monitor");
        v.is_null() || truthy(&v)
    }

    pub fn status(&self) -> Status {
        self.mon.lock().unwrap().status
    }

    /// Son 6 saatin örnekleri, eskiden yeniye.
    pub fn samples(&self) -> Vec<Sample> {
        self.mon.lock().unwrap().samples.iter().copied().collect()
    }

    pub fn latest(&self) -> Option<Sample> {
        self.mon.lock().unwrap().samples.back().copied()
    }

    /// Saniyede bir çağrılır.
    pub fn tick(&self, now: Instant, time: NaiveDateTime) {
        let mut m = self.mon.lock().unwrap();
        let run = self.server.run_id();
        if m.run != run {
            m.run = run;
            (m.probes, m.fails, m.next) = (None, 0, now + Duration::from_secs(5));
            self.shared.lock().unwrap().until = None;
            if !m.samples.is_empty() {
                m.push(Sample { time, tps: None, mspt: None });
            }
        }
        if !self.enabled() {
            m.status = Status::Off;
            return;
        }
        if self.server.state() != State::Running || !self.server.can_send() {
            m.status = Status::Stopped;
            return;
        }
        let probes = match m.probes {
            Some(p) => p,
            None => {
                let sw = detect::software(&self.server.profile().path());
                let p = probes(&sw.name, &sw.version);
                m.probes = Some(p);
                m.status = if p.is_empty() { Status::Unsupported } else { Status::Waiting };
                p
            }
        };
        if probes.is_empty() || m.status == Status::Unsupported {
            return;
        }
        if m.status == Status::Stopped || m.status == Status::Off {
            m.status = Status::Waiting; // ölçüm yeniden açıldı
        }
        let open = {
            let mut s = self.shared.lock().unwrap();
            match s.until {
                Some(u) if now > u => {
                    s.until = None;
                    Some(std::mem::take(&mut s.reply))
                }
                Some(_) => return,
                None => None,
            }
        };
        if let Some(reply) = open {
            m.finish(&reply, time);
        }
        if now < m.next || m.status == Status::Unsupported {
            return;
        }
        m.next = now + INTERVAL;
        drop(m); // gönderirken kilit tutulmaz: yanıt satırı başka iş parçacığında hemen gelebilir
        *self.shared.lock().unwrap() = Shared { until: Some(now + WINDOW), reply: Reply::default() };
        self.asking.store(true, Ordering::SeqCst);
        for cmd in probes {
            let _ = self.server.send(cmd);
        }
        self.asking.store(false, Ordering::SeqCst);
    }
}

impl Monitor {
    fn push(&mut self, s: Sample) {
        if self.samples.len() == KEEP {
            self.samples.pop_front();
        }
        self.samples.push_back(s);
    }

    fn finish(&mut self, r: &Reply, time: NaiveDateTime) {
        if r.tps.is_some() || r.mspt.is_some() {
            self.fails = 0;
            self.status = Status::Ok;
            self.push(Sample { time, tps: r.tps(), mspt: r.mspt });
        } else {
            self.fails += 1;
            if r.unknown || self.fails >= FAIL_LIMIT {
                self.status = Status::Unsupported;
            }
        }
    }
}
