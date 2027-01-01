//! Oyuncu kafaları: skin dosyası Mojang'dan indirilir ve `<Spypaper>/cache/skins/` altında 1 gün saklanır.
//! Lisanslı hesap UUID'siyle, lisanssız hesap aynı adlı Mojang hesabıyla aranır. Yüz arayüzde kesilir.
use crate::net::Net;
use crate::players::{account_type, Account};
use crate::util::write_atomic;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::Value;
use sha1::{Digest, Sha1};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const KEEP: Duration = Duration::from_secs(86400);
const LIMIT: Duration = Duration::from_secs(8);

pub struct Skins {
    dir: PathBuf,
}

fn plain(uuid: &str) -> Option<String> {
    let u = uuid.replace('-', "").to_lowercase();
    (u.len() == 32 && u.bytes().all(|b| b.is_ascii_hexdigit())).then_some(u)
}

fn png(data: Vec<u8>) -> Option<Vec<u8>> {
    data.starts_with(b"\x89PNG\r\n\x1a\n").then_some(data)
}

fn fresh(p: &Path) -> bool {
    let age = |t| SystemTime::now().duration_since(t).unwrap_or_default();
    fs::metadata(p).and_then(|m| m.modified()).is_ok_and(|t| age(t) < KEEP)
}

fn json(net: &Net, url: &str) -> Option<Value> {
    serde_json::from_slice(&net.bytes(url, LIMIT).ok()?).ok()
}

fn by_uuid(net: &Net, uuid: &str) -> Option<Vec<u8>> {
    let v = json(net, &format!("https://sessionserver.mojang.com/session/minecraft/profile/{uuid}"))?;
    let t = v["properties"].as_array()?.iter().find(|p| p["name"] == "textures")?;
    let t: Value = serde_json::from_slice(&STANDARD.decode(t["value"].as_str()?).ok()?).ok()?;
    let (_, rest) = t["textures"]["SKIN"]["url"].as_str()?.split_once("://")?;
    let url = rest.starts_with("textures.minecraft.net/").then(|| format!("https://{rest}"))?;
    png(net.bytes(&url, LIMIT).ok()?)
}

fn by_name(net: &Net, name: &str) -> Option<Vec<u8>> {
    let ok = (1..=16).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    let v = ok.then(|| json(net, &format!("https://api.mojang.com/users/profiles/minecraft/{name}")))??;
    by_uuid(net, &plain(v["id"].as_str()?)?)
}

impl Skins {
    /// `base`: Spypaper'ın klasörü.
    pub fn new(base: &Path) -> Self {
        Self { dir: base.join("cache").join("skins") }
    }

    /// Skin Değiştir'le verilen skin ayrı dosyada durur ki değişince eskisi gösterilmesin.
    fn file(&self, uuid: &str, custom: Option<&str>) -> PathBuf {
        match custom {
            Some(src) => {
                let id: String = Sha1::digest(src.as_bytes()).iter().take(5).map(|b| format!("{b:02x}")).collect();
                self.dir.join(format!("{uuid}.{id}.png"))
            }
            None => self.dir.join(format!("{uuid}.png")),
        }
    }

    /// Ağa çıkmadan: önbellekteki skin ve yeniden sorulması gerekip gerekmediği.
    pub fn cached(&self, uuid: &str, custom: Option<&str>) -> (Option<Vec<u8>>, bool) {
        let Some(u) = plain(uuid) else { return (None, false) };
        let file = self.file(&u, custom);
        let known = fresh(&file) || fresh(&file.with_extension("none"));
        (fs::read(file).ok(), !known)
    }

    /// Skin'i indirir. Bulunamayan da 1 gün hatırlanır ki her açılışta Mojang'a yeniden sorulmasın.
    pub fn fetch(&self, net: &Net, uuid: &str, name: &str, custom: Option<&str>) -> Option<Vec<u8>> {
        let u = plain(uuid)?;
        let (old, ask) = self.cached(uuid, custom);
        if !ask {
            return old;
        }
        let got = match custom {
            Some(src) if src.starts_with("https://") => net.bytes(src, LIMIT).ok().and_then(png),
            Some(src) => by_name(net, src),
            None if account_type(&u) == Account::Premium => by_uuid(net, &u),
            None => by_name(net, name),
        };
        let file = self.file(&u, custom);
        let _ = fs::create_dir_all(&self.dir);
        match got {
            Some(data) => {
                let _ = write_atomic(&file, &data);
                Some(data)
            }
            None => {
                let _ = fs::write(file.with_extension("none"), "");
                old // ağ yoksa eski skin gösterilir
            }
        }
    }
}
