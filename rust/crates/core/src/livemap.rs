//! Canlı Harita'nın arka plan işleri: yapı işaretleri ve Bedrock haritasının yenilenmesi. Sunucu kapanınca (dosyalar
//! tam yazılmışken) ve açıkken yarım saatte bir kendiliğinden çalışır.
use crate::bedrock_map;
use crate::bluemap;
use crate::error::{Error, Result};
use crate::java::JavaManager;
use crate::server::WeakServer;
use crate::structures::{self, NEW_GROUPS};
use crate::{bedrock, Lang, ServerProcess, ServerProfile, State};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const EVERY: Duration = Duration::from_secs(30 * 60);

type Players = Box<dyn Fn() -> Vec<String> + Send + Sync>;

#[derive(Clone)]
pub struct LiveMap(Arc<Inner>);

struct Inner {
    server: WeakServer,
    profile: ServerProfile,
    lang: Lang,
    /// Çevrimiçi gerçek oyuncular.
    players: Players,
    st: Mutex<St>,
    answers: Arc<Mutex<Option<Sender<String>>>>,
}

#[derive(Default)]
struct St {
    /// Spypaper'ın klasörü; indirilen Java'lar orada aranır.
    base: PathBuf,
    busy: bool,
    reloading: bool,
    next: Option<Instant>,
}

struct Busy<'a>(&'a LiveMap);

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.0 .0.st.lock().unwrap().busy = false;
    }
}

impl LiveMap {
    pub(crate) fn new(
        server: &ServerProcess,
        lang: &Lang,
        players: impl Fn() -> Vec<String> + Send + Sync + 'static,
    ) -> Self {
        let answers: Arc<Mutex<Option<Sender<String>>>> = Arc::default();
        let a = answers.clone();
        server.add_filter(move |line| {
            let a = a.lock().unwrap();
            let Some(tx) = a.as_ref().filter(|_| bedrock_map::is_answer(line)) else { return false };
            tx.send(line.to_owned()).is_ok()
        });
        let me = Self(Arc::new(Inner {
            server: server.downgrade(),
            profile: server.profile().clone(),
            lang: lang.clone(),
            players: Box::new(players),
            st: Mutex::default(),
            answers,
        }));
        let m = me.clone();
        server.on_state(move |s| match s {
            State::Running => m.0.st.lock().unwrap().next = Some(Instant::now() + EVERY),
            State::Stopped => {
                m.0.st.lock().unwrap().next = None;
                m.in_background();
            }
            _ => {}
        });
        me
    }

    pub fn set_base(&self, base: &Path) {
        self.0.st.lock().unwrap().base = base.to_owned();
    }

    pub(crate) fn tick(&self, now: Instant) {
        let mut st = self.0.st.lock().unwrap();
        if st.next.is_some_and(|t| now >= t) {
            st.next = Some(now + EVERY);
            drop(st);
            self.in_background();
        }
    }

    fn in_background(&self) {
        let path = self.0.profile.path();
        let wanted = if bedrock::is_bedrock(&path) {
            let s = bedrock_map::status(&path);
            s.tools && s.accepted && s.drawn.is_some()
        } else {
            self.groups().is_some() && bluemap::config_dir(&path).is_some()
        };
        if wanted {
            let m = self.clone();
            thread::spawn(move || {
                if let Err(e) = m.update(&mut |_| {}) {
                    eprintln!("[harita] {}: {e}", m.0.profile.name());
                }
            });
        }
    }

    /// Gösterilecek yapı grupları; yapılar kapalıysa yok.
    pub fn groups(&self) -> Option<Vec<String>> {
        let p = &self.0.profile;
        if p.get("map_structures") != true {
            return None;
        }
        let list = |k: &str| -> Vec<String> {
            p.get(k).as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_owned)).collect()
        };
        let (mut on, mut seen) = (list("map_structure_groups"), list("map_structure_seen"));
        for g in NEW_GROUPS {
            if !seen.iter().any(|s| s == g) {
                seen.push(g.to_owned());
                if !on.iter().any(|s| s == g) {
                    on.push(g.to_owned());
                }
                let _ =
                    p.set("map_structure_groups", json!(on)).and_then(|()| p.set("map_structure_seen", json!(seen)));
            }
        }
        Some(on)
    }

    pub fn java(&self) -> Option<PathBuf> {
        let base = self.0.st.lock().unwrap().base.clone();
        JavaManager::new(&base).best(Some(bedrock_map::JAVA)).map(|j| j.path)
    }

    pub fn is_busy(&self) -> bool {
        self.0.st.lock().unwrap().busy
    }

    /// Yapı işaretlerini yeniler; Bedrock'ta haritayı yeniden çizer. İşaretlenen yapı sayısı (Bedrock'ta 0).
    pub fn update(&self, log: &mut dyn FnMut(&str)) -> Result<usize> {
        {
            let mut st = self.0.st.lock().unwrap();
            if st.busy {
                return Err(Error::new("Harita zaten güncelleniyor."));
            }
            st.busy = true;
        }
        let _busy = Busy(self);
        let server = self.0.server.upgrade().ok_or_else(|| Error::new("Sunucu bulunamadı."))?;
        let (path, groups, tr) = (self.0.profile.path(), self.groups(), self.0.lang.get());
        if !bedrock::is_bedrock(&path) {
            let failed = |e| Error::new("Yapılar okunamadı: {e}").with("e", e);
            let n = structures::update(&path, groups.as_deref(), &tr).map_err(failed)?;
            self.reload();
            return Ok(n);
        }
        let java = self.java().ok_or_else(|| Error::new("Harita için Java 21 veya üstü gerekiyor."))?;
        let players = (self.0.players)();
        if let Some(g) = groups.as_ref().filter(|_| !players.is_empty() && server.state() == State::Running) {
            log(tr.t("Oyuncuların çevresindeki yapılar aranıyor…"));
            let (tx, rx) = channel();
            *self.0.answers.lock().unwrap() = Some(tx);
            let done = bedrock_map::locate(&server, &players, g, &rx);
            *self.0.answers.lock().unwrap() = None;
            done?;
        }
        bedrock_map::draw(&server, &java, groups.as_deref(), &tr, log)?;
        Ok(0)
    }

    /// Çalışan sunucuda BlueMap'e ayarları yeniden okutur; BlueMap yükleniyorsa bitmesini bekler.
    pub fn reload(&self) {
        {
            let mut st = self.0.st.lock().unwrap();
            if st.reloading || !self.0.server.upgrade().is_some_and(|s| s.is_running()) {
                return;
            }
            st.reloading = true;
        }
        let m = self.clone();
        thread::spawn(move || {
            for i in 0..200 {
                let Some(s) = m.0.server.upgrade().filter(ServerProcess::is_running) else { break };
                let loading = if s.state() == State::Running { bluemap::loading(&s.history()) } else { Some(true) };
                // iz yoksa az sonra başlayabilir ya da satırları geçmişten düşmüştür: bir dakika beklenir
                if loading == Some(false) || (loading.is_none() && i > 20) {
                    let _ = s.send("bluemap reload");
                    break;
                }
                drop(s);
                thread::sleep(Duration::from_secs(3));
            }
            m.0.st.lock().unwrap().reloading = false;
        });
    }
}
