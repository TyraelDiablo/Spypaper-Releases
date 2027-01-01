//! Velocity proxy (core/velocity.py): velocity.toml'daki ayarlar, bağlı sunucular ve Paper sunucularını ağa bağlama.
//! Dosyanın yorumları ve geri kalanı olduğu gibi kalır. velocity.toml'u Velocity ilk açılışta kendisi yazdığı için
//! oluştururken seçilen ayarlar bir dosyada bekler ve sonraki başlatmadan önce uygulanır.
use crate::properties::Properties;
use crate::util::{random_bytes, write_atomic};
use crate::{configs, Error, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::Path;
use std::sync::LazyLock;
use toml_edit::{value, Array, DocumentMut, Item, Table};

const TOML: &str = "velocity.toml";
const PENDING: &str = ".spypaper-velocity.json";
const SECRET: &str = "forwarding.secret";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Backend {
    pub name: String,
    pub address: String,
    /// Oyuncular girişte bu sunucuya yönlendirilir mi (`try` listesi)?
    pub entry: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Config {
    pub bind: String,
    pub motd: String,
    pub online_mode: bool,
    /// modern | legacy | bungeeguard | none
    pub forwarding: String,
    /// Giriş sırasıyla.
    pub servers: Vec<Backend>,
}

fn fail(e: std::io::Error) -> Error {
    Error::new("Kaydedilemedi: {e}").with("e", e)
}

fn document(path: &Path) -> Result<DocumentMut> {
    let text = fs::read_to_string(path.join(TOML)).map_err(|_| {
        Error::new("velocity.toml henüz yok. Proxy'yi bir kez başlatıp durdur; Velocity dosyayı oluşturur.")
    })?;
    text.parse().map_err(|e: toml_edit::TomlError| {
        Error::new("{file} okunamadı: {e}").with("file", TOML).with("e", e.message())
    })
}

fn store(path: &Path, doc: &DocumentMut) -> Result<()> {
    write_atomic(&path.join(TOML), doc.to_string().as_bytes()).map_err(fail)
}

pub fn load(path: &Path) -> Result<Config> {
    let d = document(path)?;
    let text = |k: &str, default: &str| d.get(k).and_then(Item::as_str).unwrap_or(default).to_owned();
    let none = Table::new();
    let servers = d.get("servers").and_then(Item::as_table).unwrap_or(&none);
    let tries: Vec<&str> =
        servers.get("try").and_then(Item::as_array).into_iter().flatten().filter_map(|v| v.as_str()).collect();
    let all: Vec<(&str, &str)> = servers.iter().filter_map(|(k, v)| Some((k, v.as_str()?))).collect();
    let first = tries.iter().filter_map(|t| all.iter().find(|(n, _)| n == t));
    let rest = all.iter().filter(|(n, _)| !tries.contains(n));
    let backend =
        |(n, a): &(&str, &str)| Backend { name: (*n).to_owned(), address: (*a).to_owned(), entry: tries.contains(n) };
    Ok(Config {
        bind: text("bind", "0.0.0.0:25577"),
        motd: text("motd", ""),
        online_mode: d.get("online-mode").and_then(Item::as_bool).unwrap_or(true),
        forwarding: text("player-info-forwarding-mode", "none").to_lowercase(),
        servers: first.chain(rest).map(backend).collect(),
    })
}

/// Değeri değiştirir; satırdaki yorum ve boşluklar kalır.
fn put(t: &mut Table, key: &str, new: impl Into<toml_edit::Value>) {
    let mut new = new.into();
    match t.get_mut(key).and_then(Item::as_value_mut) {
        Some(old) => {
            *new.decor_mut() = old.decor().clone();
            *old = new;
        }
        None => {
            t.insert(key, value(new));
        }
    }
}

fn valid_address(a: &str) -> bool {
    a.rsplit_once(':').is_some_and(|(h, p)| !h.is_empty() && p.parse::<u16>().is_ok_and(|p| p > 0)) && !a.contains(' ')
}

pub fn save(path: &Path, c: &Config) -> Result<()> {
    let bad = |a: &str| Error::new("Geçersiz adres: {a} (ör. 127.0.0.1:25566)").with("a", a);
    for a in c.servers.iter().map(|s| &s.address).chain([&c.bind]) {
        if !valid_address(a) {
            return Err(bad(a));
        }
    }
    let twice = |i: usize| c.servers[..i].iter().any(|s| s.name == c.servers[i].name);
    if (0..c.servers.len()).any(|i| twice(i) || c.servers[i].name.trim().is_empty() || c.servers[i].name == "try") {
        return Err(Error::new("Sunucu adları boş ya da aynı olamaz."));
    }
    let mut d = document(path)?;
    basics(&mut d, &c.bind, &c.motd, c.online_mode, &c.forwarding);
    if !d.contains_table("servers") {
        d.insert("servers", Item::Table(Table::new()));
    }
    let t = d["servers"].as_table_mut().unwrap();
    let gone: Vec<String> = t.iter().map(|(k, _)| k.to_owned()).filter(|k| k != "try").collect();
    let gone = gone.into_iter().filter(|k| !c.servers.iter().any(|s| s.name == *k)).collect::<Vec<_>>();
    gone.iter().for_each(|k| drop(t.remove(k)));
    c.servers.iter().for_each(|s| put(t, &s.name, s.address.as_str()));
    put(t, "try", c.servers.iter().filter(|s| s.entry).map(|s| s.name.as_str()).collect::<Array>());
    // olmayan sunucuya giden alan adı kaydı kalırsa Velocity açılmaz
    if let Some(hosts) = d.get_mut("forced-hosts").and_then(Item::as_table_mut) {
        let mut empty = Vec::new();
        for (host, list) in hosts.iter_mut() {
            let Some(list) = list.as_array_mut() else { continue };
            list.retain(|v| v.as_str().is_some_and(|n| c.servers.iter().any(|s| s.name == n)));
            list.fmt();
            if list.is_empty() {
                empty.push(host.get().to_owned());
            }
        }
        empty.iter().for_each(|h| drop(hosts.remove(h)));
    }
    store(path, &d)?;
    if c.forwarding == "modern" {
        secret(path)?;
    }
    Ok(())
}

fn basics(d: &mut DocumentMut, bind: &str, motd: &str, online_mode: bool, forwarding: &str) {
    put(d, "bind", bind);
    put(d, "motd", motd);
    put(d, "online-mode", online_mode);
    put(d, "player-info-forwarding-mode", forwarding);
}

/// Proxy'nin sunucularla paylaştığı gizli anahtar; yoksa üretilir.
fn secret(path: &Path) -> Result<String> {
    let file = path.join(SECRET);
    if let Some(s) = fs::read_to_string(&file).ok().map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()) {
        return Ok(s);
    }
    let s = URL_SAFE_NO_PAD.encode(random_bytes::<12>());
    write_atomic(&file, s.as_bytes()).map_err(fail)?;
    Ok(s)
}

pub fn backend_port(server: &Path) -> u16 {
    Properties::new(server).get("server-port").and_then(|p| p.trim().parse().ok()).unwrap_or(25565)
}

/// "Ana Sunucu" -> "ana-sunucu"; varsa sonuna sayı eklenir.
pub fn unique_name(name: &str, taken: &[String]) -> String {
    static BAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^a-z0-9_-]+").unwrap());
    let base = BAD.replace_all(&name.to_lowercase(), "-").trim_matches('-').to_owned();
    let base = if base.is_empty() { "server".to_owned() } else { base };
    let free = |n: &String| !taken.contains(n) && n != "try";
    std::iter::once(base.clone()).chain((2..).map(|i| format!("{base}-{i}"))).find(free).unwrap()
}

/// paper-global.yml'deki proxies.velocity bölümünü ayarlar; gerisi olduğu gibi kalır.
fn with_velocity(text: &str, secret: &str) -> String {
    static PROXIES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^proxies:[ \t]*\n").unwrap());
    static NEXT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^\S").unwrap());
    static BLOCK: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?m)^  velocity:[ \t]*\n(?:    .*\n|[ \t]*\n)*").unwrap());
    let secret = secret.replace('\'', "''");
    let block = format!("  velocity:\n    enabled: true\n    online-mode: true\n    secret: '{secret}'\n");
    let Some(m) = PROXIES.find(text) else { return format!("{}\nproxies:\n{block}", text.trim_end_matches('\n')) };
    let end = NEXT.find(&text[m.end()..]).map_or(text.len(), |n| m.end() + n.start());
    let section = &text[m.end()..end];
    let section = match BLOCK.find(section) {
        Some(b) => format!("{}{block}{}", &section[..b.start()], &section[b.end()..]),
        None => format!("{section}{block}"),
    };
    format!("{}{section}{}", &text[..m.end()], &text[end..])
}

/// Paper/Purpur/Folia sunucusunu ağa bağlar: Velocity desteği açılır, hesap doğrulamasını proxy üstlenir.
pub fn link(proxy: &Path, server: &Path) -> Result<()> {
    const FILE: &str = "config/paper-global.yml";
    if !server.join(FILE).is_file() {
        return Err(Error::new(
            "Bu sunucuda config/paper-global.yml yok. Sunucuyu (Paper, Purpur ya da Folia) bir kez başlatıp durdur, sonra tekrar dene.",
        ));
    }
    let old = configs::read(server, FILE)?;
    let new = with_velocity(&old.text, &secret(proxy)?);
    if new != old.text {
        configs::save(server, FILE, &new, "")?; // eski hâli yedeklenir
    }
    let props = Properties::new(server);
    if props.exists() && props.get("online-mode").is_none_or(|v| !v.eq_ignore_ascii_case("false")) {
        props.save(&[("online-mode", "false")])?;
    }
    Ok(())
}

// ------------------------------------------------------------------ oluşturma sonrası
/// Yeni proxy: ayarlar ilk açılıştan sonra uygulanmak üzere saklanır, sunucularla paylaşılacak anahtar üretilir.
pub(crate) fn prepare(path: &Path, motd: &str, port: u16, online_mode: bool) -> Result<()> {
    let o =
        json!({"bind": format!("0.0.0.0:{port}"), "motd": motd, "online_mode": online_mode, "forwarding": "modern"});
    write_atomic(&path.join(PENDING), o.to_string().as_bytes()).map_err(fail)?;
    secret(path).map(drop)
}

/// Bekleyen ayarları uygular; uygulandıysa `true`. Bekleyen yoksa ya da velocity.toml henüz oluşmadıysa bir şey yapmaz.
pub fn apply_pending(path: &Path) -> Result<bool> {
    let pending = path.join(PENDING);
    let Ok(o) = fs::read_to_string(&pending) else { return Ok(false) };
    if !path.join(TOML).is_file() {
        return Ok(false);
    }
    let o: Value = serde_json::from_str(&o).unwrap_or_default();
    let old = load(path)?;
    let text = |k: &str, old: &str| o[k].as_str().unwrap_or(old).to_owned();
    let mut d = document(path)?;
    let online = o["online_mode"].as_bool().unwrap_or(old.online_mode);
    basics(&mut d, &text("bind", &old.bind), &text("motd", &old.motd), online, &text("forwarding", &old.forwarding));
    store(path, &d)?;
    fs::remove_file(pending).map_err(fail)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_settings_wait_for_velocity_to_write_its_file() {
        let d = tempfile::tempdir().unwrap();
        prepare(d.path(), "Ağ \"1\"", 25577, true).unwrap();
        assert!(!apply_pending(d.path()).unwrap());
        let toml = d.path().join(TOML);
        fs::write(&toml, "# not\nbind = \"0.0.0.0:25565\" # port\nonline-mode = false\n\n[servers]\nmotd = \"x:1\"\n")
            .unwrap();
        assert!(apply_pending(d.path()).unwrap());
        let text = fs::read_to_string(&toml).unwrap();
        assert!(text.starts_with("# not\nbind = \"0.0.0.0:25577\" # port\nonline-mode = true\n"), "{text}");
        let c = load(d.path()).unwrap();
        assert_eq!((c.motd.as_str(), c.forwarding.as_str(), c.servers.len()), ("Ağ \"1\"", "modern", 1));
        assert!(!d.path().join(PENDING).exists() && !apply_pending(d.path()).unwrap());
        assert_eq!(fs::read_to_string(d.path().join(SECRET)).unwrap().len(), 16);
    }

    #[test]
    fn servers_are_saved_without_touching_the_rest() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path();
        assert!(load(p).is_err());
        let text = "config-version = \"2.7\"\n# adres\nbind = \"0.0.0.0:25577\"\nmotd = \"<#09add3>A\"\n\n[servers]\n# yorum\n\
                    lobby = \"127.0.0.1:30066\"\nfactions = \"127.0.0.1:30067\"\ntry = [\n    \"factions\"\n]\n\n[forced-hosts]\n\
                    \"a.com\" = [\"lobby\", \"factions\"]\n\"b.com\" = [\"lobby\"]\n\n[advanced]\nx = 1 # kalsın\n";
        fs::write(p.join(TOML), text).unwrap();
        let mut c = load(p).unwrap();
        let names = |c: &Config| c.servers.iter().map(|s| format!("{}{}", s.name, s.entry)).collect::<Vec<_>>();
        assert_eq!(names(&c), ["factionstrue", "lobbyfalse"]);
        c.servers.retain(|s| s.name != "lobby");
        c.servers.insert(0, Backend { name: "ana.1".into(), address: "127.0.0.1:25566".into(), entry: true });
        c.forwarding = "modern".into();
        save(p, &c).unwrap();
        assert_eq!(load(p).unwrap(), c);
        let out = fs::read_to_string(p.join(TOML)).unwrap();
        for keep in ["# adres\n", "x = 1 # kalsın", "\"a.com\" = [\"factions\"]", "\"ana.1\" = \"127.0.0.1:25566\""] {
            assert!(out.contains(keep), "{keep}\n{out}");
        }
        assert!(!out.contains("lobby") && !out.contains("b.com") && p.join(SECRET).exists());
        c.servers[0].address = "yok".into();
        assert!(save(p, &c).is_err());
        assert_eq!(unique_name("Ana Sunucu!", &["ana-sunucu".into()]), "ana-sunucu-2");
        assert_eq!(unique_name("ğş", &[]), "server");
    }

    #[test]
    fn a_paper_server_is_linked() {
        let d = tempfile::tempdir().unwrap();
        let (proxy, server) = (d.path().join("p"), d.path().join("s"));
        fs::create_dir_all(&proxy).unwrap();
        fs::create_dir_all(server.join("config")).unwrap();
        fs::write(server.join("server.properties"), "online-mode=true\nserver-port=25570\n").unwrap();
        assert!(link(&proxy, &server).is_err());
        let file = server.join("config/paper-global.yml");
        fs::write(&file, "# a\nproxies:\n  bungee-cord:\n    online-mode: true\n  velocity:\n    enabled: false\n    secret: ''\nscoreboards:\n  x: 1\n")
            .unwrap();
        link(&proxy, &server).unwrap();
        let key = fs::read_to_string(proxy.join(SECRET)).unwrap();
        let want = format!("# a\nproxies:\n  bungee-cord:\n    online-mode: true\n  velocity:\n    enabled: true\n    online-mode: true\n    secret: '{key}'\nscoreboards:\n  x: 1\n");
        assert_eq!(fs::read_to_string(&file).unwrap(), want);
        assert_eq!(Properties::new(&server).get("online-mode").unwrap(), "false");
        assert_eq!(backend_port(&server), 25570);
        assert_eq!(
            with_velocity("a: 1\n", "k"),
            "a: 1\nproxies:\n  velocity:\n    enabled: true\n    online-mode: true\n    secret: 'k'\n"
        );
    }
}
