//! Sunucu yazılımını kurma, güncelleme ve değiştirme: istenirse önce kopyada denenir, dünya yedeklenir, klasör yeni
//! yazılıma hazırlanır (ui/update_dialog.py'nin yaptığı sıra).
use crate::blame::Suspect;
use crate::error::{Error, Result, Text};
use crate::net::Net;
use crate::software::{self, newer, Build, Installed, Kind};
use crate::trial::Trial;
use crate::{switch, App};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, Default)]
pub struct Options {
    /// Uyumsuz eklenti ve modlar yedeğe taşınsın, dünya dönüştürülsün.
    pub migrate: bool,
    /// Önce sunucunun kopyasında denensin.
    pub trial: bool,
    pub backup: bool,
}

/// İşin ilerlemesini izleyen taraf.
pub trait Watch {
    /// İndirilen ya da kopyalanan; iptal edildiyse `false`.
    fn progress(&self, got: u64, total: u64) -> bool;
    fn files(&self, n: usize, total: usize);
    fn stage(&self, text: Text);
    fn log(&self, line: &str);
    fn alive(&self) -> bool;
}

#[derive(Debug)]
pub enum Outcome {
    Done {
        jar: String,
        moved: Option<PathBuf>,
    },
    /// Kopya açılmadı; asıl sunucuya dokunulmadı.
    TrialFailed {
        lines: Vec<String>,
        suspects: Vec<Suspect>,
    },
}

/// Kurulu yazılımdan `b`ye geçerken kullanıcının bilmesi gerekenler.
pub fn warnings(path: &Path, level: &str, now: &Installed, b: &Build) -> Result<Vec<Text>> {
    let mut out = Vec::new();
    if now.kind != b.kind {
        let steps = switch::plan(path, level, now.kind, b.kind)?;
        if b.kind.is_bedrock() {
            out.push(Text::new(if b.kind == Kind::BedrockPreview {
                "Preview (beta) dünyayı dönüştürür; normal sürüme dönünce dünya açılmayabilir. Önce yedek al."
            } else {
                "Preview'dan normal sürüme geçiliyor. Preview'da açılmış dünya bu sürümde açılmayabilir; yedeğin olduğundan emin ol."
            }));
        } else {
            let t = Text::new("Yazılım değiştiriliyor ({old} → {new}).");
            out.push(t.with("old", now.kind.name()).with("new", b.kind.name()));
        }
        out.extend(steps);
    }
    if !now.version.is_empty() && now.version != b.version && b.kind != Kind::Velocity {
        out.push(Text::new(if newer(&b.version, &now.version) {
            "Minecraft sürümü yükseltiliyor. Dünya yeni sürüme dönüştürülür ve geri alınamaz; eklentilerin uyumlu olduğundan emin ol."
        } else {
            "Eski bir Minecraft sürümüne geçmek dünyayı bozabilir. Önerilmez."
        }));
    }
    if b.kind.has_installer() {
        out.push(Text::new("Kurulum programı indirilip Java ile çalıştırılacak; bu birkaç dakika sürebilir."));
    }
    if b.beta {
        out.push(Text::new("Bu Minecraft sürümü için yalnızca beta sürüm var."));
        if matches!(b.kind, Kind::Paper | Kind::Folia | Kind::Velocity) {
            out.push(Text::new(
                "Deneysel sürüm: oynanan bir sunucuda kullanma. Kararlı sürüm çıkınca Güncelle ile geç.",
            ));
        }
    }
    Ok(out)
}

/// Kurar ve `jar_name`i yazar. Sunucu kapalı olmalı; iş bitene kadar başlatılamaz.
pub fn run(net: &Net, app: &App, b: &Build, java: &str, o: Options, w: &dyn Watch) -> Result<Outcome> {
    let _hold = app.server.hold()?;
    let (p, path) = (app.profile(), app.profile().path());
    let (old, now) = (p.text("jar_name"), software::installed(&path, &p.text("jar_name")));
    let level = app.properties().level_name()?;
    let install =
        |to: &Path| software::install(net, b, to, &old, java, &mut |a, b| w.progress(a, b), &mut |l| w.log(l));
    let prepare = |dir: &Path| {
        switch::mirror_settings(&dir.join(&level));
        if o.migrate {
            switch::apply(dir, &level, now.kind, b.kind)
        } else {
            Ok(None)
        }
    };
    if o.trial && !b.kind.is_bedrock() {
        w.stage(Text::new("Deneme için sunucunun kopyası alınıyor…"));
        let copy = Trial::copy(&path, &mut |n, total| {
            w.files(n, total);
            w.alive()
        })?;
        w.stage(Text::new("Kopyaya yeni yazılım kuruluyor…"));
        let jar = install(copy.path())?;
        prepare(copy.path())?;
        w.stage(Text::new("Kopya açılıyor; sunucu hazır olana kadar bekleniyor…"));
        let r = copy.run(p, &jar, java, &mut |l| w.log(l), &|| w.alive())?;
        if !r.ok {
            return Ok(Outcome::TrialFailed { lines: r.lines, suspects: r.suspects });
        }
        w.stage(Text::new("Deneme başarılı; asıl sunucu güncelleniyor…"));
    }
    if !w.alive() {
        return Err(Error::new("İptal edildi."));
    }
    if o.backup {
        w.stage(Text::new("Yedek alınıyor…"));
        let keep = p.get("backup_keep").as_u64().unwrap_or(0) as usize;
        app.backups().create("world_backup", keep, |i, n| w.files(i, n))?;
    }
    w.stage(Text::new("İndiriliyor…"));
    let jar = install(&path)?;
    p.set("jar_name", jar.as_str())?;
    let moved = prepare(&path)?;
    Ok(Outcome::Done { jar, moved })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::Check;

    #[test]
    fn the_user_is_told_what_changes() {
        let d = tempfile::tempdir().unwrap();
        let now = Installed { kind: Kind::Paper, version: "1.21.4".into(), label: "5".into() };
        let b = |kind, version: &str| Build {
            kind,
            version: version.into(),
            label: "6".into(),
            url: String::new(),
            file: String::new(),
            check: Check::None,
            size: 0,
            beta: false,
        };
        let w = |b: &Build| {
            warnings(d.path(), "world", &now, b).unwrap().iter().map(|t| t.template.to_owned()).collect::<Vec<_>>()
        };
        assert!(w(&b(Kind::Paper, "1.21.4")).is_empty());
        assert!(w(&b(Kind::Purpur, "1.21.10"))[1].starts_with("Minecraft sürümü yükseltiliyor"));
        assert!(w(&b(Kind::Paper, "1.9"))[0].starts_with("Eski bir Minecraft"));
        assert_eq!(w(&b(Kind::NeoForge, "1.21.4")).len(), 3);
        assert_eq!(w(&Build { beta: true, ..b(Kind::Paper, "1.21.4") }).len(), 2);
        assert!(warnings(d.path(), "world", &now, &b(Kind::Velocity, "3.4")).is_err());
    }
}
