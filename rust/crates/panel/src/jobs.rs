//! Uzun süren işler (indirme, kurulum). Arayüz işi başlatır, aldığı kimlikle ilerlemeyi sorar; sayfa yenilense ya da
//! bağlantı kopsa da iş sürer.
use crate::call::{fail, Res};
use crate::Panel;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

/// Sonucu okunmamış olsa da tutulan en çok iş.
const KEEP: usize = 20;

#[derive(Default)]
pub(crate) struct Jobs(Mutex<Vec<(String, Arc<Job>)>>);

#[derive(Default)]
pub(crate) struct Job {
    cancelled: AtomicBool,
    now: Mutex<Now>,
}

#[derive(Default)]
struct Now {
    got: u64,
    total: u64,
    log: String,
    /// Çok adımlı işte şu an yapılan.
    stage: String,
    /// Sayılan bayt değil dosya.
    files: bool,
    done: Option<Res>,
}

impl Job {
    /// `Net::download`un ilerleme işlevi olarak kullanılır; iptal edildiyse `false`.
    pub fn progress(&self, got: u64, total: u64) -> bool {
        let mut n = self.now.lock().unwrap();
        (n.got, n.total) = (got, total);
        !self.cancelled.load(Ordering::SeqCst)
    }

    /// İptal edilmediyse `true`; uzun beklemelerde bakılır.
    pub fn alive(&self) -> bool {
        !self.cancelled.load(Ordering::SeqCst)
    }

    /// Dosya dosya ilerleyen, yarıda kesilemeyen işler (yedek, geri yükleme).
    pub fn step(&self, i: usize, n: usize) {
        let mut now = self.now.lock().unwrap();
        (now.got, now.total, now.files) = (i as u64, n as u64, true);
    }

    /// Yeni adım: ilerleme baştan başlar.
    pub fn stage(&self, text: &str) {
        let mut n = self.now.lock().unwrap();
        *n = Now { stage: text.to_owned(), ..Now::default() };
    }

    pub fn log(&self, line: &str) {
        if !line.trim().is_empty() {
            self.now.lock().unwrap().log = line.chars().take(200).collect();
        }
    }
}

impl Jobs {
    pub fn cancel(&self, id: &str) {
        if let Some((_, j)) = self.0.lock().unwrap().iter().find(|(k, _)| k == id) {
            j.cancelled.store(true, Ordering::SeqCst);
        }
    }

    fn add(&self) -> (String, Arc<Job>) {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::SeqCst).to_string();
        let job = Arc::new(Job::default());
        let mut all = self.0.lock().unwrap();
        if all.len() >= KEEP {
            if let Some(i) = all.iter().position(|(_, j)| j.now.lock().unwrap().done.is_some()) {
                all.remove(i);
            }
        }
        all.push((id.clone(), job.clone()));
        (id, job)
    }
}

impl Panel {
    /// İşi başlatır ve kimliğini döndürür.
    pub(crate) fn job(&self, work: impl FnOnce(&Panel, &Job) -> Res + Send + 'static) -> Value {
        let (id, job) = self.0.jobs.add();
        let me = self.clone();
        thread::spawn(move || {
            // iş panikle biterse arayüz sonsuza dek beklemesin
            let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&me, &job)));
            job.now.lock().unwrap().done = Some(out.unwrap_or_else(|_| fail("Beklenmeyen bir hata oluştu.")));
        });
        json!(id)
    }

    pub(crate) fn job_state(&self, id: &str) -> Res {
        let job = self.0.jobs.0.lock().unwrap().iter().find(|(k, _)| k == id).map(|(_, j)| j.clone());
        let Some(job) = job else { return fail("İşlem bulunamadı.") };
        let n = job.now.lock().unwrap();
        match &n.done {
            Some(Ok(v)) => Ok(json!({"done": v})),
            Some(Err(e)) => Err(e.clone()),
            None => Ok(json!({"got": n.got, "total": n.total, "log": n.log, "stage": n.stage, "files": n.files})),
        }
    }
}
