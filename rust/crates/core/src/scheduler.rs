//! Zamanlanmış görevler (core/scheduler.py): belirli gün ve saatte ya da belli aralıklarla yeniden başlatma, durdurma,
//! başlatma, yedek, komut, duyuru ve rapor.
//!
//! Görevler yalnızca Spypaper açıkken çalışır; kapalıyken ya da bilgisayar uykudayken kaçanlar sonradan çalıştırılmaz.
//! Komut ve duyurular güvenli moddan geçer; yeniden başlatma, durdurma, başlatma ve yedek panelin kendi işidir.
use crate::backup::{Backups, SavePause};
use crate::error::Text;
use crate::safemode::{self, Verdict};
use crate::settings::{truthy, whole};
use crate::util::random_bytes;
use crate::{playermsg, Lang, Result, ServerProcess};
use chrono::{Datelike, Duration, NaiveDateTime, NaiveTime, Timelike};
use serde_json::{json, Map, Value};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex, RwLock};
use std::thread;

const WARN_AT: [u32; 4] = [600, 300, 60, 10];
/// Bundan geç fark edilen çalışma (uyku, donma) atlanır.
const LATE_LIMIT: i64 = 120;
const STOP_WAIT: std::time::Duration = std::time::Duration::from_secs(180);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Restart,
    Stop,
    Start,
    Backup,
    Command,
    Announce,
    Report,
}

impl Action {
    pub const ALL: [(Action, &'static str, &'static str); 7] = [
        (Action::Restart, "restart", "Yeniden başlat"),
        (Action::Stop, "stop", "Durdur"),
        (Action::Start, "start", "Başlat"),
        (Action::Backup, "backup", "Yedek al"),
        (Action::Command, "command", "Komut çalıştır"),
        (Action::Announce, "announce", "Duyuru yap"),
        (Action::Report, "report", "Esplora raporu"),
    ];

    fn row(self) -> (Action, &'static str, &'static str) {
        Self::ALL.into_iter().find(|r| r.0 == self).unwrap()
    }

    pub fn as_str(self) -> &'static str {
        self.row().1
    }

    /// Arayüzde gösterilen ad (çeviri anahtarı).
    pub fn label(self) -> &'static str {
        self.row().2
    }
}

/// Hazır görevler: ad (çeviri anahtarı) ve görev. Duyurunun metni de çeviri anahtarıdır.
pub fn presets() -> Vec<(&'static str, Task)> {
    let daily = |action, time| Task { time, ..Task::new(action) };
    let every = |action, every| Task { interval: true, every, ..Task::new(action) };
    let hello = "Sunucumuza hoş geldin! Kurallar için /rules yaz.";
    vec![
        ("Her gece 04:00'te yeniden başlat", Task { countdown: true, ..daily(Action::Restart, (4, 0)) }),
        ("Her 6 saatte bir yedek al", every(Action::Backup, 360)),
        ("Her 30 dakikada bir duyuru", Task { message: hello.into(), ..every(Action::Announce, 30) }),
        ("Her gece 03:55'te yedek al", daily(Action::Backup, (3, 55))),
        ("Her sabah 09:00'da Esplora raporu", daily(Action::Report, (9, 0))),
    ]
}

#[derive(Debug, Clone, PartialEq)]
pub struct Task {
    pub id: String,
    pub enabled: bool,
    pub name: String,
    pub action: Action,
    /// true: gece yarısından başlayarak her `every` dakikada; false: `days` günlerinde `time` saatinde.
    pub interval: bool,
    /// 0 = Pazartesi … 6 = Pazar
    pub days: BTreeSet<u8>,
    pub time: (u32, u32),
    pub every: u32,
    pub countdown: bool,
    pub command: String,
    pub message: String,
    pub last_run: String,
    /// Bu sürümün tanımadığı alanlar; kaybolmasın diye taşınır.
    extra: Map<String, Value>,
}

/// "HH:MM" -> sınırlar içine alınmış (saat, dakika).
pub(crate) fn clock(v: &Value, default: (u32, u32)) -> (u32, u32) {
    let parse = |s: &str| s.trim().parse::<i64>().ok();
    v.as_str()
        .and_then(|s| s.split_once(':'))
        .and_then(|(h, m)| Some((parse(h)?.clamp(0, 23) as u32, parse(m)?.clamp(0, 59) as u32)))
        .unwrap_or(default)
}

pub(crate) fn week_days(v: &Value) -> BTreeSet<u8> {
    let list = v.as_array().map(Vec::as_slice).unwrap_or_default();
    list.iter().filter_map(whole).filter(|d| (0..7).contains(d)).map(|d| d as u8).collect()
}

fn clip(v: Option<&Value>, max: usize) -> String {
    v.and_then(Value::as_str).unwrap_or_default().chars().take(max).collect()
}

impl Task {
    pub fn new(action: Action) -> Self {
        Self::from_value(&json!({ "action": action.as_str() }))
    }

    /// Eksik ya da geçersiz alanlar varsayılana döner.
    pub fn from_value(v: &Value) -> Self {
        let mut m = v.as_object().cloned().unwrap_or_default();
        let mut take = |k: &str| m.shift_remove(k);
        let (id, enabled, name, action, mode) =
            (take("id"), take("enabled"), take("name"), take("action"), take("mode"));
        let (days, time, every, countdown) = (take("days"), take("time"), take("every"), take("countdown"));
        let (command, message, last_run) = (take("command"), take("message"), take("last_run"));
        let id = clip(id.as_ref(), usize::MAX);
        let action = action.as_ref().and_then(Value::as_str).unwrap_or_default();
        Self {
            id: if id.is_empty() { random_bytes::<4>().iter().map(|b| format!("{b:02x}")).collect() } else { id },
            enabled: enabled.as_ref().is_none_or(truthy),
            name: clip(name.as_ref(), 60),
            action: Action::ALL.iter().find(|r| r.1 == action).map_or(Action::Restart, |r| r.0),
            interval: mode.is_some_and(|m| m == "interval"),
            days: days.as_ref().map_or_else(|| (0..7).collect(), week_days),
            time: clock(time.as_ref().unwrap_or(&Value::Null), (4, 0)),
            every: every.as_ref().and_then(whole).unwrap_or(60).clamp(5, 24 * 60) as u32,
            countdown: countdown.as_ref().is_none_or(truthy),
            command: clip(command.as_ref(), 4000),
            message: clip(message.as_ref(), 256),
            last_run: clip(last_run.as_ref(), usize::MAX),
            extra: m,
        }
    }

    pub fn to_value(&self) -> Value {
        let mut v = json!({
            "enabled": self.enabled,
            "name": self.name,
            "action": self.action.as_str(),
            "mode": if self.interval { "interval" } else { "weekly" },
            "days": self.days,
            "time": format!("{:02}:{:02}", self.time.0, self.time.1),
            "every": self.every,
            "countdown": self.countdown,
            "command": self.command,
            "message": self.message,
            "last_run": self.last_run,
            "id": self.id,
        });
        v.as_object_mut().unwrap().extend(self.extra.clone());
        v
    }

    fn counts_down(&self) -> bool {
        self.countdown && matches!(self.action, Action::Restart | Action::Stop)
    }

    /// `start < T <= end` aralığındaki çalışma zamanları, sırayla.
    pub fn occurrences(&self, start: NaiveDateTime, end: NaiveDateTime) -> Vec<NaiveDateTime> {
        let mut out = Vec::new();
        let first = if self.interval { start.date() } else { start.date() - Duration::days(1) };
        for day in first.iter_days().take_while(|d| *d <= end.date()) {
            if self.interval {
                let step = self.every as usize;
                let times =
                    (0..24 * 60).step_by(step).map(|m| day.and_time(NaiveTime::MIN) + Duration::minutes(m as i64));
                out.extend(times.filter(|t| *t > start && *t <= end));
            } else if self.days.contains(&(day.weekday().num_days_from_monday() as u8)) {
                let t = day.and_hms_opt(self.time.0, self.time.1, 0).unwrap();
                if t > start && t <= end {
                    out.push(t);
                }
            }
        }
        out
    }

    /// Sıradaki çalışma; kapalıysa ya da gün seçilmemişse yok.
    pub fn next_run(&self, now: NaiveDateTime) -> Option<NaiveDateTime> {
        if !self.enabled {
            return None;
        }
        self.occurrences(now, now + Duration::days(8)).first().copied()
    }
}

/// Raporu üretir: kaç saatlik dönem -> hazır mı.
type Reporter = Arc<dyn Fn(i64) -> Result<()> + Send + Sync>;
/// Görev sonucu bildirimi (Discord): (görev adı, durum).
type Notify = Arc<dyn Fn(&str, &str) + Send + Sync>;

struct Inner {
    server: ServerProcess,
    lang: Lang,
    last: Mutex<Option<NaiveDateTime>>,
    busy: Mutex<HashSet<String>>,
    results: Mutex<HashMap<String, (NaiveDateTime, Text)>>,
    reporter: RwLock<Option<Reporter>>,
    notify: RwLock<Option<Notify>>,
}

#[derive(Clone)]
pub struct Scheduler(Arc<Inner>);

pub fn local_now() -> NaiveDateTime {
    chrono::Local::now().naive_local()
}

fn iso(t: NaiveDateTime) -> String {
    t.format("%Y-%m-%dT%H:%M:%S").to_string()
}

impl Scheduler {
    pub fn new(server: &ServerProcess, lang: &Lang) -> Self {
        Self(Arc::new(Inner {
            server: server.clone(),
            lang: lang.clone(),
            last: Mutex::default(),
            busy: Mutex::default(),
            results: Mutex::default(),
            reporter: RwLock::default(),
            notify: RwLock::default(),
        }))
    }

    pub fn set_reporter(&self, f: impl Fn(i64) -> Result<()> + Send + Sync + 'static) {
        *self.0.reporter.write().unwrap() = Some(Arc::new(f));
    }

    pub fn set_notify(&self, f: impl Fn(&str, &str) + Send + Sync + 'static) {
        *self.0.notify.write().unwrap() = Some(Arc::new(f));
    }

    // ---- görev listesi
    pub fn tasks(&self) -> Vec<Task> {
        let v = self.0.server.profile().get("scheduled_tasks");
        v.as_array().map(Vec::as_slice).unwrap_or_default().iter().map(Task::from_value).collect()
    }

    fn save(&self, tasks: &[Task]) -> Result<()> {
        let v: Vec<Value> = tasks.iter().map(Task::to_value).collect();
        self.0.server.profile().set("scheduled_tasks", v)
    }

    /// Aynı kimlikli görevi değiştirir, yoksa ekler.
    pub fn upsert(&self, task: Task) -> Result<()> {
        let mut tasks = self.tasks();
        match tasks.iter_mut().find(|t| t.id == task.id) {
            Some(t) => *t = task,
            None => tasks.push(task),
        }
        self.save(&tasks)
    }

    pub fn remove(&self, id: &str) -> Result<()> {
        let mut tasks = self.tasks();
        tasks.retain(|t| t.id != id);
        self.0.results.lock().unwrap().remove(id);
        self.save(&tasks)
    }

    /// Bu oturumdaki son sonuç.
    pub fn result(&self, id: &str) -> Option<(NaiveDateTime, Text)> {
        self.0.results.lock().unwrap().get(id).cloned()
    }

    pub fn title(&self, t: &Task) -> String {
        if t.name.is_empty() {
            self.0.lang.t(t.action.label())
        } else {
            t.name.clone()
        }
    }

    /// Arka planda süren görev (yeniden başlatma, yedek) var mı?
    pub fn is_busy(&self) -> bool {
        !self.0.busy.lock().unwrap().is_empty()
    }

    // ---- zamanlayıcı
    /// Her saniye çağrılır. Bir görev çalıştıysa true.
    pub fn tick(&self, now: NaiveDateTime) -> bool {
        let Some(prev) = self.0.last.lock().unwrap().replace(now) else { return false };
        // saat geri alındıysa ya da uzun süre uyunduysa aradaki her şey atlanır
        if now <= prev || (now - prev).num_seconds() > LATE_LIMIT {
            return false;
        }
        let mut ran = false;
        for task in self.tasks().into_iter().filter(|t| t.enabled) {
            if task.counts_down() && self.0.server.is_running() {
                for s in WARN_AT {
                    let d = Duration::seconds(s.into());
                    for _ in task.occurrences(prev + d, now + d) {
                        playermsg::announce(&self.0.server, playermsg::warning(task.action.as_str(), s), &self.0.lang);
                    }
                }
            }
            for t in task.occurrences(prev, now) {
                self.run(&task, t);
                ran = true;
            }
        }
        ran
    }

    /// Görevi şimdi çalıştırır, sonucunu döndürür. Uzun işler arka planda sürer.
    pub fn run(&self, task: &Task, when: NaiveDateTime) -> Text {
        let status = match task.action {
            Action::Restart => self.restart(task),
            Action::Stop => self.stop(),
            Action::Start => self.start(),
            Action::Backup => self.backup(task),
            Action::Command => self.command(task),
            Action::Announce => self.announce(task),
            Action::Report => self.report(task, when),
        }
        .unwrap_or_else(|e| self.failure(&e));
        let mut tasks = self.tasks();
        if let Some(t) = tasks.iter_mut().find(|t| t.id == task.id) {
            t.last_run = iso(when);
            if let Err(e) = self.save(&tasks) {
                eprintln!("[görev] {e}");
            }
        }
        // yedeğin sonucu bitince, raporunki kendi bildirimiyle gider
        self.finish(task, &status, !matches!(task.action, Action::Backup | Action::Report));
        self.log(task, &status);
        status
    }

    fn failure(&self, e: &Text) -> Text {
        Text::new("Hata: {error}").with("error", self.0.lang.text(e))
    }

    fn finish(&self, task: &Task, status: &Text, notify: bool) {
        self.0.results.lock().unwrap().insert(task.id.clone(), (local_now(), status.clone()));
        let f = self.0.notify.read().unwrap().clone();
        if let Some(f) = f.filter(|_| notify) {
            f(&self.title(task), &self.0.lang.text(status));
        }
    }

    fn log(&self, task: &Task, status: &Text) {
        let line = Text::new("Zamanlanmış görev '{name}': {status}")
            .with("name", self.title(task))
            .with("status", self.0.lang.text(status));
        self.0.server.note(&self.0.lang.text(&line));
    }

    /// İşi arka planda yürütür; aynı görevin önceki çalışması sürüyorsa false.
    fn background(&self, task: &Task, job: impl FnOnce(&Self, &Task) + Send + 'static) -> bool {
        if !self.0.busy.lock().unwrap().insert(task.id.clone()) {
            return false;
        }
        let (me, task) = (self.clone(), task.clone());
        thread::spawn(move || {
            job(&me, &task);
            me.0.busy.lock().unwrap().remove(&task.id);
        });
        true
    }

    fn restart(&self, task: &Task) -> Result<Text> {
        if !self.0.server.is_running() {
            return Ok(Text::new("Atlandı: sunucu kapalı."));
        }
        let started = self.background(task, |me, task| {
            if let Err(e) = me.0.server.restart(STOP_WAIT) {
                let status = me.failure(&e);
                me.finish(task, &status, false);
                me.log(task, &status);
            }
        });
        Ok(Text::new(if started { "Yeniden başlatılıyor." } else { "Atlandı: önceki çalışma sürüyor." }))
    }

    fn stop(&self) -> Result<Text> {
        if !self.0.server.is_running() {
            return Ok(Text::new("Atlandı: sunucu kapalı."));
        }
        self.0.server.stop().map(|()| Text::new("Durduruldu."))
    }

    fn start(&self) -> Result<Text> {
        if self.0.server.is_running() {
            return Ok(Text::new("Atlandı: sunucu zaten açık."));
        }
        self.0.server.start().map(|()| Text::new("Başlatıldı."))
    }

    fn backup(&self, task: &Task) -> Result<Text> {
        let started = self.background(task, |me, task| {
            let server = &me.0.server;
            let p = server.profile();
            let keep = whole(&p.get("backup_keep")).unwrap_or(0).max(0) as usize;
            let pause = SavePause::begin(server);
            let made = Backups::new(&p.path()).create("world_backup", keep, |_, _| {});
            drop(pause);
            let status = match &made {
                Ok(c) => Text::new("Yedek alındı: {file}")
                    .with("file", c.path.file_name().unwrap_or_default().to_string_lossy()),
                Err(e) => Text::new("Yedek alınamadı: {err}").with("err", me.0.lang.text(e)),
            };
            me.finish(task, &status, true);
            me.log(task, &status);
        });
        Ok(Text::new(if started { "Yedek alınıyor…" } else { "Atlandı: önceki yedek sürüyor." }))
    }

    /// Güvenli modun izin verdiği komutu gönderir; engellenirse nedeni.
    fn send_checked(&self, cmd: &str) -> Result<Option<&'static str>> {
        let level = whole(&self.0.server.profile().get("safe_mode")).unwrap_or(0);
        if let Verdict::Block(why) = safemode::check(level, cmd) {
            return Ok(Some(why));
        }
        self.0.server.send(cmd).map(|()| None)
    }

    fn command(&self, task: &Task) -> Result<Text> {
        if !self.0.server.is_running() {
            return Ok(Text::new("Atlandı: sunucu kapalı."));
        }
        let cmds: Vec<&str> = task.command.lines().map(str::trim).filter(|c| !c.is_empty()).collect();
        if cmds.is_empty() {
            return Ok(Text::new("Atlandı: komut yok."));
        }
        let mut blocked = 0;
        for c in &cmds {
            blocked += usize::from(self.send_checked(c)?.is_some());
        }
        Ok(match blocked {
            0 => Text::new("{n} komut gönderildi.").with("n", cmds.len()),
            k => Text::new("{n} komut gönderildi, {k} komut güvenli mod yüzünden engellendi.")
                .with("n", cmds.len() - k)
                .with("k", k),
        })
    }

    fn announce(&self, task: &Task) -> Result<Text> {
        if !self.0.server.is_running() {
            return Ok(Text::new("Atlandı: sunucu kapalı."));
        }
        let msg = task.message.trim();
        if msg.is_empty() {
            return Ok(Text::new("Atlandı: mesaj yok."));
        }
        Ok(Text::new(self.send_checked(&format!("say {msg}"))?.unwrap_or("Duyuru gönderildi.")))
    }

    /// Dönem: son çalışmadan bu yana (1 saat – 7 gün); ilk çalışmada 24 saat.
    fn report(&self, task: &Task, now: NaiveDateTime) -> Result<Text> {
        let Some(f) = self.0.reporter.read().unwrap().clone() else {
            return Ok(Text::new("Atlandı: rapor hazır değil."));
        };
        let last = NaiveDateTime::parse_from_str(&task.last_run, "%Y-%m-%dT%H:%M:%S").ok();
        let hours = last.map_or(24, |t| ((now - t).num_minutes() + 30).div_euclid(60)).clamp(1, 24 * 7);
        f(hours)?;
        Ok(Text::new("Rapor hazırlandı ({n} saat).").with("n", hours))
    }
}

/// Saniyenin kesri atılmış şimdi: kaydedilen zamanlarla birebir karşılaştırılabilsin.
pub(crate) fn whole_second(t: NaiveDateTime) -> NaiveDateTime {
    t.with_nanosecond(0).unwrap_or(t)
}
