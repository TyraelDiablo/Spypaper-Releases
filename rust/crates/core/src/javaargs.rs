//! Kullanıcının sunucu için yazdığı ek Java parametreleri (core/javaargs.py).
use crate::{Error, Result};

const WITH_VALUE: [&str; 11] = [
    "--add-opens",
    "--add-exports",
    "--add-reads",
    "--add-modules",
    "--limit-modules",
    "--module-path",
    "-p",
    "--upgrade-module-path",
    "--patch-module",
    "--enable-native-access",
    "--source",
];
const LAUNCH: [&str; 13] = [
    "-jar",
    "-cp",
    "-classpath",
    "--class-path",
    "-m",
    "--module",
    "-version",
    "--version",
    "-help",
    "--help",
    "-?",
    "-h",
    "--dry-run",
];

/// Boşluktan böler; "tırnak içi" tek parça kalır. Ters bölü Windows yolu olduğundan kaçış sayılmaz.
pub fn split(text: &str) -> Result<Vec<String>> {
    let (mut out, mut cur, mut quoted, mut started) = (Vec::new(), String::new(), false, false);
    for ch in text.chars() {
        if ch == '"' {
            quoted = !quoted;
            started = true;
        } else if ch.is_whitespace() && !quoted {
            if started {
                out.push(std::mem::take(&mut cur));
            }
            started = false;
        } else {
            cur.push(ch);
            started = true;
        }
    }
    if quoted {
        return Err(Error::new("Ek Java parametrelerinde kapanmamış tırnak var."));
    }
    if started {
        out.push(cur);
    }
    Ok(out)
}

fn panel_owned(a: &str) -> bool {
    let low = a.to_ascii_lowercase();
    ["-xmx", "-xms", "-xx:maxheapsize=", "-xx:initialheapsize="].iter().any(|p| low.starts_with(p))
}

/// Doğrulanmış parametre listesi; sunucunun açılmasını bozacak olanlarda hata.
pub fn parse(text: &str) -> Result<Vec<String>> {
    let args = split(text)?;
    let mut value = false;
    for a in &args {
        if value {
            value = false;
            continue;
        }
        if panel_owned(a) {
            return Err(Error::new("{a}: RAM'i bu kutudan değil, RAM (min / max) alanından ayarla.").with("a", a));
        }
        if LAUNCH.contains(&a.to_lowercase().as_str()) {
            return Err(Error::new("{a} burada kullanılamaz; sunucunun jar'ını Spypaper başlatır.").with("a", a));
        }
        if !a.starts_with(['-', '@']) {
            return Err(Error::new(
                "\"{a}\" bir Java parametresi değil. Parametreler - ile başlar; boşluk içeren yolları tırnak içine al.",
            )
            .with("a", a));
        }
        value = WITH_VALUE.contains(&a.as_str());
    }
    if value {
        return Err(Error::new("{a} parametresinin değeri eksik.").with("a", args.last().unwrap()));
    }
    Ok(args)
}
