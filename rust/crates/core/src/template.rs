//! Sunucu şablonu, .spytemplate (core/srvtemplate.py): bir sunucunun ayarlarını başka bir sunucuya taşır. Dünya, oyuncu
//! verisi, .jar dosyaları, portlar, parolalar, Discord adresi ve PIN'ler girmez; eklentiler Modrinth'ten indirilir.
use crate::error::{Error, Result};
use crate::modrinth;
use crate::net::Net;
use crate::properties::Properties;
use crate::ServerProfile;
use serde_json::{json, Map, Value};
use std::fs;
use std::io::{Read, Write};
use std::path::Path;
use walkdir::WalkDir;
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

const FORMAT: i64 = 1;
pub const EXT: &str = ".spytemplate";
const SKIP_PROPS: [&str; 8] = [
    "server-port",
    "query.port",
    "rcon.port",
    "rcon.password",
    "server-ip",
    "level-seed",
    "resource-pack-sha1",
    "management-server-secret",
];
const PROFILE: [&str; 11] = [
    "ram_min",
    "ram_max",
    "scheduled_tasks",
    "maintenance_schedule",
    "guard",
    "auto_restart",
    "backup_keep",
    "safe_mode",
    "perf_monitor",
    "world_border",
    "esplora_knowledge",
];
const TEXT: [&str; 11] =
    [".yml", ".yaml", ".json", ".json5", ".toml", ".properties", ".txt", ".conf", ".cfg", ".ini", ".snbt"];
const SECRET: [&str; 7] = ["token", "password", "secret", "webhook", "apikey", "api-key", "api_key"];
const MAX_FILE: u64 = 512 * 1024;
const MAX_TOTAL: u64 = 20 * 1024 * 1024;

fn fail(e: impl std::fmt::Display) -> Error {
    Error::new("İşlem başarısız: {e}").with("e", e)
}

fn jar_folder(modded: bool) -> &'static str {
    if modded {
        "mods"
    } else {
        "plugins"
    }
}

fn is_text(name: &str) -> bool {
    let n = name.to_lowercase();
    TEXT.iter().any(|t| n.ends_with(t))
}

pub struct About<'a> {
    pub software: &'a str,
    pub mc: &'a str,
    pub modded: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Exported {
    pub plugins: usize,
    /// Modrinth'te bulunanlar.
    pub known: usize,
    pub files: usize,
}

pub fn export(net: &Net, p: &ServerProfile, b: &About, dest: &Path) -> Result<Exported> {
    let path = p.path();
    let known = modrinth::identify(net, &path.join(jar_folder(b.modded))).unwrap_or_default();
    let mut jars: Vec<String> = fs::read_dir(path.join(jar_folder(b.modded)))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.ends_with(".jar"))
        .collect();
    jars.sort();
    let plugins: Vec<Value> = jars
        .iter()
        .map(|j| match known.get(j) {
            Some((project, version)) => json!({"file": j, "project": project, "version": version}),
            None => json!({"file": j}),
        })
        .collect();
    let props: Map<String, Value> = Properties::new(&path)
        .load()
        .into_iter()
        .filter(|(k, _)| !SKIP_PROPS.contains(&k.as_str()))
        .map(|(k, v)| (k, v.into()))
        .collect();
    let profile: Map<String, Value> = PROFILE.iter().map(|k| ((*k).to_owned(), p.get(k))).collect();
    let mut out = Exported { plugins: jars.len(), known: known.len().min(jars.len()), files: 0 };
    let part = dest.with_extension("part");
    let write = |out: &mut Exported| -> Result<()> {
        let mut z = ZipWriter::new(fs::File::create(&part).map_err(fail)?);
        let o = SimpleFileOptions::default();
        let (mut total, skip) = (0, ["logs", "cache", "data", "libs", "libraries"]);
        for root in if b.modded { &["config", "defaultconfigs"][..] } else { &["plugins"] } {
            let wanted = |e: &walkdir::DirEntry| {
                let n = e.file_name().to_string_lossy().to_lowercase();
                e.depth() == 0 || !(e.file_type().is_dir() && (n.starts_with('.') || skip.contains(&n.as_str())))
            };
            for e in WalkDir::new(path.join(root)).sort_by_file_name().into_iter().filter_entry(wanted).flatten() {
                let (name, size) =
                    (e.file_name().to_string_lossy().to_lowercase(), e.metadata().map_or(0, |m| m.len()));
                let secret = SECRET.iter().any(|w| name.contains(w));
                if !e.file_type().is_file() || !is_text(&name) || secret || size > MAX_FILE || total + size > MAX_TOTAL
                {
                    continue;
                }
                let (Ok(rel), Ok(data)) = (e.path().strip_prefix(&path), fs::read(e.path())) else { continue };
                let rel: Vec<_> = rel.components().map(|c| c.as_os_str().to_string_lossy()).collect();
                z.start_file(format!("files/{}", rel.join("/")), o).map_err(fail)?;
                z.write_all(&data).map_err(fail)?;
                total += size;
                out.files += 1;
            }
        }
        let manifest = json!({"format": FORMAT, "name": p.name(), "software": b.software, "mc": b.mc, "modded": b.modded,
            "properties": props, "profile": profile, "plugins": plugins});
        z.start_file("manifest.json", o).map_err(fail)?;
        z.write_all(&serde_json::to_vec_pretty(&manifest).unwrap_or_default()).map_err(fail)?;
        z.finish().map_err(fail)?;
        fs::rename(&part, dest).map_err(fail)
    };
    let done = write(&mut out);
    if done.is_err() {
        let _ = fs::remove_file(&part);
    }
    done.map(|()| out)
}

pub struct Template {
    zip: ZipArchive<fs::File>,
    pub manifest: Value,
}

impl Template {
    pub fn open(path: &Path) -> Result<Self> {
        let read = || -> Option<Self> {
            let mut zip = ZipArchive::new(fs::File::open(path).ok()?).ok()?;
            let mut text = String::new();
            zip.by_name("manifest.json").ok()?.take(4 * 1024 * 1024).read_to_string(&mut text).ok()?;
            let manifest: Value = serde_json::from_str(&text).ok()?;
            manifest.is_object().then_some(Self { zip, manifest })
        };
        let me = read().ok_or_else(|| Error::new("Bu dosya bir Spypaper sunucu şablonu değil."))?;
        if me.manifest["format"].as_i64().unwrap_or(0) > FORMAT {
            return Err(Error::new(
                "Bu şablon Spypaper'ın daha yeni bir sürümüyle yapılmış; önce Spypaper'ı güncelle.",
            ));
        }
        Ok(me)
    }

    fn plugins(&self) -> &[Value] {
        self.manifest["plugins"].as_array().map_or(&[], Vec::as_slice)
    }

    /// Uygulamadan önce gösterilen özet.
    pub fn summary(&self) -> Value {
        let m = &self.manifest;
        json!({
            "name": m["name"].as_str().unwrap_or(""), "software": m["software"].as_str().unwrap_or(""),
            "mc": m["mc"].as_str().unwrap_or(""), "props": m["properties"].as_object().map_or(0, Map::len),
            "plugins": self.plugins().len(), "known": self.plugins().iter().filter(|p| p["version"].is_string()).count(),
            "tasks": m["profile"]["scheduled_tasks"].as_array().map_or(0, Vec::len),
        })
    }

    /// Kapalı sunucuya uygular. `modded`: eklentilerin gideceği klasör.
    pub fn apply(
        &mut self,
        net: &Net,
        p: &ServerProfile,
        modded: bool,
        step: &mut dyn FnMut(usize, usize) -> bool,
    ) -> Result<Applied> {
        let (path, mut out) = (p.path(), Applied::default());
        let props: Vec<(&str, &str)> = self.manifest["properties"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(k, v)| Some((k.as_str(), v.as_str()?)))
            .filter(|(k, v)| !SKIP_PROPS.contains(k) && !format!("{k}{v}").contains(['\n', '\r']))
            .collect();
        let file = Properties::new(&path);
        if !props.is_empty() && file.exists() {
            file.save(&props)?;
            out.props = props.len();
        }
        for k in PROFILE {
            // türü uymayan bir değer ayarları bozmasın
            let (new, old) = (&self.manifest["profile"][k], p.get(k));
            if !new.is_null() && (old.is_null() || std::mem::discriminant(new) == std::mem::discriminant(&old)) {
                p.set(k, new.clone())?;
            }
        }
        for i in 0..self.zip.len() {
            let mut f = self.zip.by_index(i).map_err(fail)?;
            let Some(rel) = f.enclosed_name().and_then(|n| n.strip_prefix("files").ok().map(Path::to_owned)) else {
                continue;
            };
            let roots = ["plugins", "config", "defaultconfigs"];
            let inside = rel.components().all(|c| matches!(c, std::path::Component::Normal(_)));
            let known = inside && rel.components().next().is_some_and(|c| roots.iter().any(|r| c.as_os_str() == *r));
            if f.is_dir() || !known || !is_text(&rel.to_string_lossy()) || f.size() > MAX_FILE {
                continue;
            }
            let (to, mut data) = (path.join(&rel), Vec::new());
            f.by_ref().take(MAX_FILE).read_to_end(&mut data).map_err(fail)?;
            fs::create_dir_all(to.parent().unwrap_or(&path)).map_err(fail)?;
            crate::util::write_atomic(&to, &data).map_err(fail)?;
            out.files += 1;
        }
        let folder = path.join(jar_folder(modded));
        fs::create_dir_all(&folder).map_err(fail)?;
        for (i, x) in self.plugins().iter().enumerate() {
            let name = x["file"].as_str().unwrap_or("?").to_owned();
            if folder.join(&name).exists() {
                out.skipped.push(name);
            } else {
                match x["version"].as_str().map(|v| modrinth::install_exact(net, &folder, v)) {
                    Some(Ok(f)) => out.installed.push(f),
                    _ => out.missing.push(name),
                }
            }
            if !step(i + 1, self.plugins().len()) {
                break;
            }
        }
        Ok(out)
    }
}

#[derive(Debug, Default)]
pub struct Applied {
    pub props: usize,
    pub files: usize,
    pub installed: Vec<String>,
    /// Modrinth'te olmayan ya da indirilemeyenler: elle eklenmeli.
    pub missing: Vec<String>,
    pub skipped: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Settings;

    #[test]
    fn settings_travel_without_secrets() {
        let d = tempfile::tempdir().unwrap();
        let put = |f: &str, t: &str| {
            fs::create_dir_all(d.path().join(f).parent().unwrap()).unwrap();
            fs::write(d.path().join(f), t).unwrap();
        };
        put("a/server.properties", "motd=Merhaba\nserver-port=1\nrcon.password=gizli\nlevel-seed=5\n");
        put("a/plugins/Shop.jar", "x");
        put("a/plugins/Shop/config.yml", "a: 1");
        put("a/plugins/Shop/discord-token.yml", "gizli");
        put("a/plugins/Shop/data/x.yml", "veri");
        put("a/plugins/Shop/resim.png", "x");
        put("b/server.properties", "motd=x\nserver-port=2\n");
        let s = Settings::open(d.path().join("config.json")).unwrap();
        let of = |n: &str| s.add_server(d.path().join(n).to_str().unwrap(), n).unwrap();
        let (a, b) = (of("a"), of("b"));
        a.set("ram_max", "7G").unwrap();
        a.set("pin_hash", "gizli").unwrap();
        let (net, file) = (Net::new("").with_mirror("http://127.0.0.1:9"), d.path().join("x.spytemplate"));
        let r = export(&net, &a, &About { software: "Paper", mc: "26.4", modded: false }, &file).unwrap();
        assert_eq!(r, Exported { plugins: 1, known: 0, files: 1 });
        let mut t = Template::open(&file).unwrap();
        assert!(!t.manifest.to_string().contains("gizli"));
        assert_eq!(t.summary()["props"], 1);
        let r = t.apply(&net, &b, false, &mut |_, _| true).unwrap();
        assert_eq!((r.props, r.files, r.missing), (1, 1, vec!["Shop.jar".to_owned()]));
        let p = Properties::new(&d.path().join("b"));
        assert_eq!((p.get("motd").unwrap(), p.get("server-port").unwrap()), ("Merhaba".into(), "2".into()));
        assert_eq!((b.text("ram_max"), b.text("pin_hash")), ("7G".into(), String::new()));
        assert!(d.path().join("b/plugins/Shop/config.yml").is_file());

        // klasör dışına yazan ya da başka yere dosya koyan şablon
        let mut z = ZipWriter::new(fs::File::create(&file).unwrap());
        for (n, t) in [
            ("manifest.json", r#"{"format": 1, "profile": {"ram_max": 5}}"#),
            ("files/../../disari.yml", "x"),
            ("files/ops.json", "x"),
            ("files/plugins/../../disari.yml", "x"),
            ("files/plugins/a.jar", "x"),
        ] {
            z.start_file(n, SimpleFileOptions::default()).unwrap();
            z.write_all(t.as_bytes()).unwrap();
        }
        z.finish().unwrap();
        assert_eq!(Template::open(&file).unwrap().apply(&net, &b, false, &mut |_, _| true).unwrap().files, 0);
        assert!(!d.path().join("disari.yml").exists() && b.text("ram_max") == "7G");
        fs::write(&file, "x").unwrap();
        assert!(Template::open(&file).is_err());
    }
}
