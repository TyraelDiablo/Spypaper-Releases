//! Java Yöneticisi: sunucuya uygun Java'yı seçer ya da Temurin'i indirir.
use crate::call::{fail, writable, Args, Res};
use crate::Panel;
use serde_json::{json, Value};
use spypaper_core::error::Error;
use spypaper_core::java::{self, JavaManager, Source};
use spypaper_core::ServerProfile;
use std::path::Path;

fn source(s: Source) -> &'static str {
    match s {
        Source::Spypaper => "spypaper",
        Source::System => "system",
        Source::JavaHome => "JAVA_HOME",
        Source::Path => "PATH",
        Source::Minecraft => "minecraft",
    }
}

pub fn list(p: &Panel, s: &ServerProfile) -> Value {
    let need = java::check(s);
    let required = need.as_ref().and_then(|n| n.required);
    let m = JavaManager::new(&p.0.base);
    let all = m.find();
    let best = m.best(required).map(|j| j.path);
    let current = need.and_then(|n| n.selected).map(|(path, _)| path);
    // /usr/bin/java gibi kısayollar listedeki gerçek kurulumla eşleşsin
    let real = |p: &Path| std::fs::canonicalize(p).ok();
    let chosen = current.as_deref().and_then(real);
    let full = current.as_deref().and_then(java::info);
    let rows = all.iter().map(|j| {
        json!({"path": j.path, "major": j.major, "version": j.version, "vendor": j.vendor, "source": source(j.source),
            "best": Some(&j.path) == best.as_ref(), "current": chosen.is_some() && real(&j.path) == chosen})
    });
    json!({
        "mc": java::mc_version(&s.path(), &s.text("jar_name")),
        "required": required,
        "recommended": java::recommended(required),
        "selected": s.text("java_path"),
        "current": full.map(|(major, version, _)| json!({"path": current, "major": major, "version": version})),
        "javas": rows.collect::<Vec<_>>(),
    })
}

/// Eski Java seçilirse önce sorulsun diye `{"old": sürüm}` döner.
pub fn choose(s: &ServerProfile, a: &Args) -> Res {
    writable(s)?;
    let exe = java::resolve(a.text("path")).filter(|p| java::info(p).is_some());
    let Some((exe, major)) = exe.and_then(|e| java::info(&e).map(|(v, _, _)| (e, v))) else {
        return fail("Bu dosya çalışan bir Java değil.");
    };
    let required = java::check(s).and_then(|n| n.required);
    if required.is_some_and(|r| major < r) && !a.flag("anyway") {
        return Ok(json!({"old": major, "required": required}));
    }
    s.set("java_path", exe.to_string_lossy().into_owned())?;
    Ok(json!({"path": exe}))
}

pub fn download(p: &Panel, s: &ServerProfile) -> Res {
    writable(s)?;
    if cfg!(target_os = "android") {
        let n = java::recommended(java::check(s).and_then(|n| n.required));
        return Err(Error::new("Telefonda Java'yı Termux'a kendin kur: pkg install openjdk-{n}").with("n", n).into());
    }
    let s = s.clone();
    Ok(p.job(move |p, job| {
        let major = java::recommended(java::check(&s).and_then(|n| n.required));
        let m = JavaManager::new(Path::new(&p.0.base));
        let exe = m.download(&p.net(), major, &mut |a, b| job.progress(a, b))?;
        s.set("java_path", exe.to_string_lossy().into_owned())?;
        Ok(json!({"path": exe}))
    }))
}
