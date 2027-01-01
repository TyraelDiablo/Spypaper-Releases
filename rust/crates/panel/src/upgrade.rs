//! Sunucu Yazılımı penceresi: güncelleme ve yazılım değiştirme.
use crate::call::{fail, writable, Args, Res};
use crate::create::required_java;
use crate::jobs::Job;
use crate::slot::Slot;
use crate::Panel;
use serde_json::{json, Value};
use spypaper_core::error::{Error, Text};
use spypaper_core::java::{self, JavaManager};
use spypaper_core::software::{self, Build, Installed, Kind, Latest};
use spypaper_core::upgrade::{self, Options, Outcome, Watch};
use spypaper_core::ServerProfile;
use std::sync::Arc;

fn now(p: &ServerProfile) -> Installed {
    software::installed(&p.path(), &p.text("jar_name"))
}

pub fn load(slot: &Slot) -> Value {
    let (p, now) = (slot.app.profile(), now(slot.app.profile()));
    // Bedrock, Velocity ve Java sunucuları birbirine dönüşmez
    let group = |k: Kind| (k.is_bedrock(), k == Kind::Velocity);
    let kinds = Kind::ALL.iter().filter(|k| group(**k) == group(now.kind));
    json!({
        "jar": p.text("jar_name"), "kind": now.kind.key(), "name": now.kind.name(), "version": now.version, "label": now.label,
        "kinds": kinds.map(|k| json!([k.key(), k.name()])).collect::<Vec<_>>(),
        "trial": !now.kind.is_bedrock(),
    })
}

fn pick(p: &Panel, a: &Args) -> Res<Result<Build, Error>> {
    let Some(kind) = Kind::from_key(a.text("kind")) else { return fail("Geçersiz değer.") };
    Ok(match software::latest(&p.net(), kind, a.text("version"), a.flag("experimental"))? {
        Latest::Build(b) => Ok(b),
        Latest::OnlyExperimental(e) => Err(e),
    })
}

/// Seçilen sürüm için en yeni derleme ve uyarılar. Yalnızca deneysel sürüm varsa `{"experimental": açıklama}`.
pub fn check(p: &Panel, slot: &Slot, a: &Args) -> Res {
    let b = match pick(p, a)? {
        Ok(b) => b,
        Err(e) => return Ok(json!({"experimental": p.lang().text(&e)})),
    };
    let s = slot.app.profile();
    let now = now(s);
    let mut warn = upgrade::warnings(&s.path(), &slot.app.properties().level_name()?, &now, &b)?;
    if let Some(n) = missing_java(s, &b) {
        warn.push(
            Text::new("Bu sürüm için Java {n} gerekiyor; bilgisayarında yoksa indirilip bu sunucu için seçilir.")
                .with("n", n),
        );
    }
    let other = b.version != now.version || b.kind != now.kind;
    Ok(json!({
        "version": b.version, "label": b.label, "beta": b.beta, "installer": b.kind.has_installer(),
        "same": !other && !b.label.is_empty() && b.label == now.label,
        "switch": b.kind != now.kind, "trial": other,
        "warnings": warn.iter().map(|t| p.lang().text(t)).collect::<Vec<_>>(),
    }))
}

/// Sunucunun seçili Java'sı yeni sürüme yetmiyorsa gereken Java.
fn missing_java(s: &ServerProfile, b: &Build) -> Option<u32> {
    let need = required_java(b.kind, &b.version)?;
    let have = java::resolve(&s.text("java_path")).and_then(|e| java::info(&e)).map_or(0, |(v, _, _)| v);
    (have < need).then_some(need)
}

struct Progress<'a>(&'a Panel, &'a Job);

impl Watch for Progress<'_> {
    fn progress(&self, got: u64, total: u64) -> bool {
        self.1.progress(got, total)
    }

    fn files(&self, n: usize, total: usize) {
        self.1.step(n, total);
    }

    fn stage(&self, text: Text) {
        self.1.stage(&self.0.lang().text(&text));
    }

    fn log(&self, line: &str) {
        self.1.log(line);
    }

    fn alive(&self) -> bool {
        self.1.alive()
    }
}

/// İşin sonucu: `{"jar": dosya, "moved": yedek klasörü}` ya da `{"failed": son satırlar, "suspects": [dosya, …]}`.
pub fn install(p: &Panel, slot: &Arc<Slot>, a: &Args) -> Res {
    writable(slot.app.profile())?;
    if slot.app.server.is_running() {
        return fail("Önce sunucuyu durdur.");
    }
    let o = Options { migrate: a.flag("migrate"), trial: a.flag("trial"), backup: a.flag("backup") };
    let (slot, params) = (slot.clone(), a.0.clone());
    Ok(p.job(move |p, job| {
        let b = pick(p, &Args(&params))??;
        let s = slot.app.profile();
        let mut exe = s.text("java_path");
        let missing = missing_java(s, &b);
        if let Some(n) = missing {
            let m = JavaManager::new(&p.0.base);
            let found = match m.best(Some(n)) {
                Some(j) => j.path,
                None if cfg!(target_os = "android") => {
                    let e = Error::new("Telefonda Java'yı Termux'a kendin kur: pkg install openjdk-{n}");
                    return Err(e.with("n", java::recommended(Some(n))).into());
                }
                None => m.download(&p.net(), java::recommended(Some(n)), &mut |a, b| job.progress(a, b))?,
            };
            exe = found.to_string_lossy().into_owned();
        }
        let out = upgrade::run(&p.net(), &slot.app, &b, &exe, o, &Progress(p, job))?;
        Ok(match out {
            Outcome::Done { jar, moved } => {
                if missing.is_some() {
                    s.set("java_path", exe)?;
                }
                p.servers_changed();
                json!({"jar": jar, "moved": moved})
            }
            Outcome::TrialFailed { lines, suspects } => {
                json!({"failed": lines, "suspects": suspects.iter().map(|x| &x.file).collect::<Vec<_>>()})
            }
        })
    }))
}
