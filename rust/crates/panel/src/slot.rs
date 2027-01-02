//! Açık panelin bir sunucu için tuttukları: servisler, numaralı konsol satırları, son 10 dakikanın kaynak kullanımı.
use crate::esplora::Chat;
use spypaper_core::logline::{self, Kind};
use spypaper_core::App;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

pub struct Line {
    pub n: u64,
    pub kind: Kind,
    /// Sunucunun yazdığı hâli; çeviri gösterilirken yapılır (dil ve ayar değişebilir).
    pub raw: String,
}

#[derive(Default)]
pub struct Console {
    pub last: u64,
    pub lines: VecDeque<Line>,
    /// Arayüze henüz gönderilmemiş ilk satırın numarası.
    pub unsent: u64,
}

impl Console {
    pub fn push(&mut self, raw: String, limit: usize) {
        self.last += 1;
        while self.lines.len() >= limit.max(1) {
            self.lines.pop_front();
        }
        self.lines.push_back(Line { n: self.last, kind: logline::classify(&raw), raw });
    }
}

#[derive(Clone, Copy)]
pub struct Usage {
    /// Unix zamanı, ms.
    pub at: i64,
    pub ram_bytes: u64,
    pub cpu: f32,
}

pub struct Slot {
    pub app: Arc<App>,
    pub console: Mutex<Console>,
    pub usage: Mutex<VecDeque<Usage>>,
    /// Son bildirilen olay sayısı ve log nesli: değişince arayüze haber verilir.
    pub seen: Mutex<(u32, usize)>,
    pub esplora: Mutex<Chat>,
}

impl Slot {
    pub fn new(app: Arc<App>) -> Arc<Self> {
        Arc::new(Self {
            app,
            console: Mutex::default(),
            usage: Mutex::default(),
            seen: Mutex::default(),
            esplora: Mutex::default(),
        })
    }
}
