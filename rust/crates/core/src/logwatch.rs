//! logs/latest.log takibi: olay ayrıştırma, çevrimiçi oyuncular, geçmiş (core/logwatch.py).
//! Sunucuyu Spypaper başlatmamış olsa bile çalışır; yalnızca log dosyasını okur.
use chrono::{DateTime, Duration, Local, NaiveDate, NaiveDateTime, NaiveTime, Timelike};
use regex::Regex;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

const NAME: &str = r"([A-Za-z0-9_.*~-]{2,32})";

fn rx(p: &str) -> Regex {
    Regex::new(&p.replace("NAME", NAME)).unwrap()
}

static LINES: LazyLock<[Regex; 3]> = LazyLock::new(|| {
    [
        // Vanilla/Paper/Fabric dosyası "[17:01:02] [Server thread/INFO]: x"; Forge/NeoForge
        // "[17Nov2026 17:01:02.123] [Server thread/INFO] [minecraft/DedicatedServer]: x"
        rx(
            r"^\[(?:\d{1,2}[A-Za-z]{3}\d{4} )?([0-9]{2}):([0-9]{2}):([0-9]{2})(?:[.,]\d+)?\]\s*\[[^\]]*?/(\w+)\](?:\s*\[[^\]]*\])*:\s?(.*)$",
        ),
        // Paper konsolu "[17:01:02 INFO]: x"
        rx(r"^\[([0-9]{2}):([0-9]{2}):([0-9]{2})\s+(\w+)\]:\s?(.*)$"),
        // Bedrock "[2026-11-26 22:00:00:123 INFO] x"
        rx(r"^\[\d{4}-\d{2}-\d{2} ([0-9]{2}):([0-9]{2}):([0-9]{2})(?:[:.,]\d+)?\s+(\w+)\]\s?(.*)$"),
    ]
});
static JOIN: LazyLock<Regex> = LazyLock::new(|| rx(r"^NAME joined the game"));
static LEAVE: LazyLock<Regex> = LazyLock::new(|| rx(r"^NAME left the game"));
static BE_JOIN: LazyLock<Regex> = LazyLock::new(|| rx(r"^Player connected:\s*([^,]{1,32}),\s*xuid"));
static BE_LEAVE: LazyLock<Regex> = LazyLock::new(|| rx(r"^Player disconnected:\s*([^,]{1,32}),\s*xuid"));
static CHAT: LazyLock<Regex> = LazyLock::new(|| rx(r"^(?:\[Not Secure\]\s*)?<([^>]+)>\s?(.*)$"));
static CMD: LazyLock<Regex> = LazyLock::new(|| rx(r"^NAME issued server command:\s*(.*)$"));
static ADV: LazyLock<Regex> =
    LazyLock::new(|| rx(r"^NAME has (?:made the advancement|completed the challenge|reached the goal) \[(.+)\]"));
static DONE: LazyLock<Regex> = LazyLock::new(|| rx(r"^Done \(([\d.,]+)s\)"));
static LAG: LazyLock<Regex> = LazyLock::new(|| rx(r"Can't keep up!.*?(\d+)ms or (\d+) ticks behind"));
/// Paper 26.x sistem mesajlarının başına ekliyor: "System chat: Steve joined the game".
static SYS: LazyLock<Regex> = LazyLock::new(|| rx(r"^System chat:\s*"));
static DATE: LazyLock<Regex> = LazyLock::new(|| rx(r"^([0-9]{4})-([0-9]{2})-([0-9]{2})"));

const DEATHS: [&str; 42] = [
    "was slain by",
    "was shot by",
    "was killed",
    "was blown up",
    "blew up",
    "drowned",
    "died",
    "fell ",
    "hit the ground",
    "burned to death",
    "went up in flames",
    "walked into fire",
    "tried to swim in lava",
    "discovered the floor was lava",
    "walked into danger zone",
    "was struck by lightning",
    "starved to death",
    "suffocated",
    "was squished",
    "was squashed",
    "was pricked to death",
    "walked into a cactus",
    "froze to death",
    "was frozen",
    "withered away",
    "was fireballed",
    "was pummeled",
    "was impaled",
    "was stung to death",
    "was obliterated",
    "experienced kinetic energy",
    "didn't want to live",
    "left the confines",
    "was poked to death",
    "was skewered",
    "was roasted",
    "was doomed to fall",
    "was sniped",
    "was spitballed",
    "went off with a bang",
    "was killed by magic",
    "was struck",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Join,
    Leave,
    Chat,
    Death,
    Adv,
    Cmd,
    Lag,
    Warn,
    Error,
    Start,
    Stop,
    Info,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Join => "join",
            Kind::Leave => "leave",
            Kind::Chat => "chat",
            Kind::Death => "death",
            Kind::Adv => "adv",
            Kind::Cmd => "cmd",
            Kind::Lag => "lag",
            Kind::Warn => "warn",
            Kind::Error => "error",
            Kind::Start => "start",
            Kind::Stop => "stop",
            Kind::Info => "info",
        }
    }

    /// Arayüzde gösterilen ad (çeviri anahtarı).
    pub fn label(self) -> &'static str {
        match self {
            Kind::Join => "Giriş",
            Kind::Leave => "Çıkış",
            Kind::Chat => "Sohbet",
            Kind::Death => "Ölüm",
            Kind::Adv => "Başarım",
            Kind::Cmd => "Komut",
            Kind::Lag => "Gecikme",
            Kind::Warn => "Uyarı",
            Kind::Error => "Hata",
            Kind::Start => "Başladı",
            Kind::Stop => "Durdu",
            Kind::Info => "Bilgi",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogEvent {
    pub time: NaiveDateTime,
    pub kind: Kind,
    /// Olayın oyuncusu; yoksa boş.
    pub player: String,
    pub text: String,
    pub raw: String,
}

struct Parsed<'a> {
    time: NaiveTime,
    level: String,
    msg: &'a str,
}

fn parse_line(line: &str) -> Option<Parsed<'_>> {
    let c = LINES.iter().find_map(|r| r.captures(line))?;
    let n = |i: usize| c[i].parse::<u32>().ok();
    Some(Parsed {
        time: NaiveTime::from_hms_opt(n(1)?, n(2)?, n(3)?)?,
        level: c[4].to_uppercase(),
        msg: c.get(5)?.as_str(),
    })
}

/// Saat ve düzey önekinden (26.x'te "System chat: " da) sonraki ileti; önek tanınmazsa satırın kendisi.
pub(crate) fn message(line: &str) -> &str {
    let msg = parse_line(line).map_or(line, |p| p.msg);
    SYS.find(msg).map_or(msg, |m| &msg[m.end()..])
}

/// Konsol satırı oyuncu sohbetiyse (oyuncu, metin).
pub(crate) fn chat(line: &str) -> Option<(&str, &str)> {
    let c = CHAT.captures(message(line))?;
    Some((c.get(1)?.as_str().trim(), c.get(2)?.as_str().trim()))
}

/// (tür, oyuncu, metin). Ölüm iletisi yalnızca daha önce girdiği görülen oyuncular için tanınır.
fn classify<'a>(level: &str, msg: &'a str, known: &mut HashSet<String>) -> (Kind, &'a str, &'a str) {
    let msg = SYS.find(msg).map_or(msg, |m| &msg[m.end()..]);
    let first = |r: &Regex| r.captures(msg).map(|c| c.get(1).unwrap().as_str());
    let pair = |r: &Regex| r.captures(msg).map(|c| (c.get(1).unwrap().as_str(), c.get(2).unwrap().as_str()));
    if let Some(p) = first(&JOIN).or_else(|| first(&BE_JOIN)) {
        known.insert(p.to_owned());
        return (Kind::Join, p, msg);
    }
    if let Some(p) = first(&LEAVE).or_else(|| first(&BE_LEAVE)) {
        return (Kind::Leave, p, msg);
    }
    for (r, kind) in [(&*CHAT, Kind::Chat), (&*CMD, Kind::Cmd), (&*ADV, Kind::Adv)] {
        if let Some((p, t)) = pair(r) {
            return (kind, p, t);
        }
    }
    if DONE.is_match(msg) || msg == "Server started." {
        return (Kind::Start, "", msg);
    }
    if msg.starts_with("Stopping server") || msg.starts_with("Stopping the server") || msg == "Server stop requested." {
        return (Kind::Stop, "", msg);
    }
    if LAG.is_match(msg) {
        return (Kind::Lag, "", msg);
    }
    if let Some((who, rest)) = msg.split_once(' ') {
        if known.contains(who) && DEATHS.iter().any(|d| rest.starts_with(d)) {
            return (Kind::Death, who, msg);
        }
    }
    let kind = match level {
        "WARN" => Kind::Warn,
        "ERROR" | "FATAL" | "SEVERE" => Kind::Error,
        _ => Kind::Info,
    };
    (kind, "", msg)
}

/// Tek bir konsol satırının olayı (tür, oyuncu, metin). `known`: girdiği görülen oyuncular.
pub(crate) fn event(line: &str, known: &mut HashSet<String>) -> Option<(Kind, String, String)> {
    let p = parse_line(line)?;
    let (kind, player, text) = classify(&p.level, p.msg, known);
    Some((kind, player.to_owned(), text.to_owned()))
}

/// Açılış iletisindeki süre: "Done (12.345s)!" -> "12.345"
pub(crate) fn boot_time(msg: &str) -> Option<String> {
    Some(DONE.captures(msg)?.get(1)?.as_str().replace(',', "."))
}

/// Logda yalnızca saat yazar; saat geriye gidince gece yarısı geçilmiş demektir.
struct Parser {
    day: NaiveDate,
    last: Option<NaiveDateTime>,
    known: HashSet<String>,
}

impl Parser {
    fn new(day: NaiveDate) -> Self {
        Self { day, last: None, known: HashSet::new() }
    }

    fn feed(&mut self, line: &str) -> Option<LogEvent> {
        let line = line.trim_end_matches(['\r', '\n']);
        let p = parse_line(line)?;
        let mut t = self.day.and_time(p.time);
        if self.last.is_some_and(|l| t < l - Duration::minutes(5)) {
            self.day += Duration::days(1);
            t += Duration::days(1);
        }
        self.last = Some(t);
        let (kind, player, text) = classify(&p.level, p.msg, &mut self.known);
        Some(LogEvent { time: t, kind, player: player.into(), text: text.into(), raw: line.into() })
    }
}

fn midnights(lines: &[String]) -> i64 {
    let (mut n, mut last) = (0, None);
    for p in lines.iter().filter_map(|l| parse_line(l)) {
        let sec = p.time.num_seconds_from_midnight();
        if last.is_some_and(|l: u32| sec + 300 < l) {
            n += 1;
        }
        last = Some(sec);
    }
    n
}

/// `end`: son satırın tarihi (dosyanın tarihi).
fn parse_from(lines: &[String], end: NaiveDate) -> (Vec<LogEvent>, Parser) {
    let mut p = Parser::new(end - Duration::days(midnights(lines)));
    (lines.iter().filter_map(|l| p.feed(l)).collect(), p)
}

pub fn parse_lines(lines: &[String], end: NaiveDate) -> Vec<LogEvent> {
    parse_from(lines, end).0
}

fn modified(path: &Path) -> io::Result<NaiveDateTime> {
    Ok(DateTime::<Local>::from(fs::metadata(path)?.modified()?).naive_local())
}

/// "2026-11-12-1.log.gz" -> 2026-11-12
pub fn archive_date(file_name: &str) -> Option<NaiveDate> {
    let c = DATE.captures(file_name)?;
    NaiveDate::from_ymd_opt(c[1].parse().ok()?, c[2].parse().ok()?, c[3].parse().ok()?)
}

/// Düz ya da .gz log dosyasının bütün olayları.
pub fn parse_file(path: &Path) -> io::Result<Vec<LogEvent>> {
    let mut raw = Vec::new();
    let mut f = File::open(path)?;
    if path.extension().is_some_and(|e| e == "gz") {
        flate2::read::MultiGzDecoder::new(f).read_to_end(&mut raw)?;
    } else {
        f.read_to_end(&mut raw)?;
    }
    let day = match path.file_name().and_then(|n| archive_date(&n.to_string_lossy())) {
        Some(d) => d,
        None => modified(path)?.date(),
    };
    let lines: Vec<String> = String::from_utf8_lossy(&raw).lines().map(str::to_owned).collect();
    Ok(parse_lines(&lines, day))
}

// ------------------------------------------------------------------ istatistik
/// (zaman, çevrimiçi sayısı) çizgisi ve şu an çevrimiçi olanlar.
pub fn online_timeline(events: &[LogEvent]) -> (Vec<(NaiveDateTime, usize)>, BTreeSet<String>) {
    let (mut online, mut out) = (BTreeSet::new(), Vec::new());
    for e in events {
        match e.kind {
            Kind::Join => {
                online.insert(e.player.clone());
            }
            Kind::Leave => {
                online.remove(&e.player);
            }
            Kind::Start | Kind::Stop => online.clear(),
            _ => continue,
        }
        out.push((e.time, online.len()));
    }
    (out, online)
}

fn secs(d: Duration) -> f64 {
    d.num_milliseconds() as f64 / 1000.0
}

/// Oyuncu başına toplam oynama süresi (saniye); açık oturumlar `now`a kadar sayılır.
pub fn sessions(events: &[LogEvent], now: NaiveDateTime) -> HashMap<String, f64> {
    let (mut open, mut total) = (HashMap::<&str, NaiveDateTime>::new(), HashMap::<String, f64>::new());
    let mut add =
        |p: &str, from: NaiveDateTime, to: NaiveDateTime| *total.entry(p.into()).or_default() += secs(to - from);
    for e in events {
        match e.kind {
            Kind::Join => {
                open.insert(&e.player, e.time);
            }
            Kind::Leave => {
                if let Some(t) = open.remove(e.player.as_str()) {
                    add(&e.player, t, e.time);
                }
            }
            Kind::Start | Kind::Stop => open.drain().for_each(|(p, t)| add(p, t, e.time)),
            _ => {}
        }
    }
    open.drain().for_each(|(p, t)| add(p, t, now));
    total
}

/// Bir günün saatlerine göre oyuncu olayı sayısı.
pub fn hourly_counts(events: &[LogEvent], day: NaiveDate) -> [u32; 24] {
    let mut c = [0; 24];
    for e in events.iter().filter(|e| e.time.date() == day) {
        if matches!(e.kind, Kind::Join | Kind::Chat | Kind::Death | Kind::Adv | Kind::Cmd) {
            c[e.time.hour() as usize] += 1;
        }
    }
    c
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Day {
    pub date: NaiveDate,
    pub players: usize,
    pub joins: u32,
    pub deaths: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlayerHistory {
    /// (giriş, çıkış) yeniden eskiye; çıkış yoksa oturum sürüyor.
    pub sessions: Vec<(NaiveDateTime, Option<NaiveDateTime>)>,
    /// Son 7 gün ve istenen dönemin tamamı (saniye).
    pub week: f64,
    pub period: f64,
    /// Günün saatlerine göre oynanan dakika.
    pub hours: [f64; 24],
}

// ------------------------------------------------------------------ izleyici
#[derive(Default)]
pub struct LogWatcher {
    dir: PathBuf,
    /// latest.log'un şu ana kadarki olayları.
    pub events: Vec<LogEvent>,
    /// Dosya yenilenince artar; arayüz baştan çizeceğini bundan anlar.
    pub generation: u32,
    pos: u64,
    partial: Vec<u8>,
    parser: Option<Parser>,
    file_id: Option<FileId>,
    cache: HashMap<(PathBuf, u64), Vec<LogEvent>>,
}

type FileId = (u64, Option<std::time::SystemTime>);

#[cfg(unix)]
fn file_id(_f: &File, m: &fs::Metadata) -> FileId {
    (std::os::unix::fs::MetadataExt::ino(m), m.created().ok())
}

/// Oluşturma zamanı tek başına yetmez: Windows, silinip hemen yeniden oluşturulan dosyaya eskisinin zamanını verir.
#[cfg(windows)]
fn file_id(f: &File, m: &fs::Metadata) -> FileId {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION};
    // SAFETY: yapı yalnızca sayılardan oluşur, sıfırla başlatılabilir; tanıtıcı `f` yaşadığı sürece geçerli.
    let index = unsafe {
        let mut i: BY_HANDLE_FILE_INFORMATION = std::mem::zeroed();
        GetFileInformationByHandle(f.as_raw_handle(), &mut i);
        (u64::from(i.nFileIndexHigh) << 32) | u64::from(i.nFileIndexLow)
    };
    (index, m.created().ok())
}

impl LogWatcher {
    pub fn new(server_path: &Path) -> Self {
        Self { dir: server_path.join("logs"), ..Self::default() }
    }

    fn reset(&mut self) {
        self.generation += 1;
        self.events.clear();
        self.pos = 0;
        self.partial.clear();
        self.parser = None;
        self.file_id = None;
    }

    /// Yeni olayları okur ve kaç tane geldiğini döndürür. Dosya yenilendiyse (sunucu yeniden başladı) baştan okur.
    pub fn poll(&mut self) -> usize {
        let path = self.dir.join("latest.log");
        let opened = File::open(&path).and_then(|f| f.metadata().map(|m| (f, m)));
        let (mut f, meta) = match opened {
            Ok(x) => x,
            Err(e) => {
                if e.kind() == io::ErrorKind::NotFound && !self.events.is_empty() {
                    self.reset();
                }
                return 0;
            }
        };
        let id = file_id(&f, &meta);
        if self.file_id.is_some_and(|old| old != id) || meta.len() < self.pos {
            self.reset();
        }
        self.file_id = Some(id);
        if meta.len() == self.pos || f.seek(SeekFrom::Start(self.pos)).is_err() {
            return 0;
        }
        self.pos += f.read_to_end(&mut self.partial).unwrap_or(0) as u64;
        let Some(end) = self.partial.iter().rposition(|&b| b == b'\n') else { return 0 };
        let whole: Vec<u8> = self.partial.drain(..=end).collect();
        let lines: Vec<String> = String::from_utf8_lossy(&whole).lines().map(str::to_owned).collect();
        let new = match &mut self.parser {
            Some(p) => lines.iter().filter_map(|l| p.feed(l)).collect(),
            None => {
                let day = modified(&path).map_or_else(|_| Local::now().date_naive(), |t| t.date());
                let (ev, p) = parse_from(&lines, day);
                self.parser = Some(p);
                ev
            }
        };
        self.events.extend(new.iter().cloned());
        new.len()
    }

    /// Log'a göre şu an içeride olanlar.
    pub fn online(&self) -> Vec<String> {
        online_timeline(&self.events).1.into_iter().collect()
    }

    /// (dosya, tarih) yeniden eskiye.
    pub fn archives(&self) -> Vec<(PathBuf, NaiveDate)> {
        let Ok(dir) = fs::read_dir(&self.dir) else { return Vec::new() };
        let mut v: Vec<_> = dir
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().into_string().ok().filter(|n| n.ends_with(".log.gz"))?;
                Some((e.path(), archive_date(&name)?))
            })
            .collect();
        v.sort_by(|a, b| (b.1, &b.0).cmp(&(a.1, &a.0)));
        v
    }

    /// `first` gününden (bir gün pay ile) bugüne arşiv + latest.log olayları.
    pub(crate) fn since(&mut self, first: NaiveDate) -> Vec<LogEvent> {
        let mut out = Vec::new();
        for (path, d) in self.archives() {
            if d < first - Duration::days(1) {
                continue;
            }
            let size = fs::metadata(&path).map_or(0, |m| m.len());
            let ev = self.cache.entry((path.clone(), size)).or_insert_with(|| parse_file(&path).unwrap_or_default());
            out.extend(ev.iter().cloned());
        }
        out.extend(self.events.iter().cloned());
        out
    }

    /// Son `days` gün, eskiden yeniye.
    pub fn daily_history(&mut self, days: u32, today: NaiveDate) -> Vec<Day> {
        let first = today - Duration::days(i64::from(days) - 1);
        let evs = self.since(first);
        (0..i64::from(days))
            .map(|i| {
                let date = first + Duration::days(i);
                let of = |k: Kind| evs.iter().filter(move |e| e.kind == k && e.time.date() == date);
                let players: HashSet<&str> = of(Kind::Join).map(|e| e.player.as_str()).collect();
                let (joins, deaths) = (of(Kind::Join).count() as u32, of(Kind::Death).count() as u32);
                Day { date, players: players.len(), joins, deaths }
            })
            .collect()
    }

    /// Bir oyuncunun son `days` gündeki oturumları.
    pub fn player_history(&mut self, player: &str, days: u32, now: NaiveDateTime) -> PlayerHistory {
        let first = (now - Duration::days(days.into())).date();
        let mut evs = self.since(first);
        evs.sort_by_key(|e| e.time);
        let low = player.to_lowercase();
        let (mut out, mut open) = (Vec::new(), None);
        for e in &evs {
            let mine = e.player.to_lowercase() == low;
            match (e.kind, open) {
                (Kind::Join, _) if mine => {
                    out.extend(open.map(|a| (a, Some(e.time))));
                    open = Some(e.time);
                }
                (Kind::Leave, Some(a)) if mine => {
                    out.push((a, Some(e.time)));
                    open = None;
                }
                (Kind::Start | Kind::Stop, Some(a)) => {
                    out.push((a, Some(e.time)));
                    open = None;
                }
                _ => {}
            }
        }
        out.extend(open.map(|a| (a, None)));
        out.retain(|(a, _)| a.date() >= first);
        let week_start = now - Duration::days(7);
        let mut h = PlayerHistory { sessions: Vec::new(), week: 0.0, period: 0.0, hours: [0.0; 24] };
        for &(a, b) in &out {
            let end = b.unwrap_or(now);
            h.period += secs(end - a).max(0.0);
            if end > week_start {
                h.week += secs(end - a.max(week_start)).max(0.0);
            }
            let mut t = a;
            while t < end {
                let hour = t.date().and_hms_opt(t.hour(), 0, 0).unwrap();
                let next = end.min(hour + Duration::hours(1));
                h.hours[t.hour() as usize] += secs(next - t) / 60.0;
                t = next;
            }
        }
        out.reverse();
        h.sessions = out;
        h
    }
}
