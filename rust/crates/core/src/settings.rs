//! config.json: genel ayarlar ve kayıtlı sunucular. Biçim Python sürümüyle aynıdır; bu sürümün tanımadığı
//! alanlar da olduğu gibi korunur.
use crate::util::{hide_file, read_text, short_id, write_atomic};
use crate::{detect, Error, Result};
use regex::Regex;
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};

type Obj = Map<String, Value>;

static DEFAULTS: LazyLock<Value> = LazyLock::new(|| serde_json::from_str(include_str!("defaults.json")).unwrap());
static SECRET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        "(?i)(password|passwd|pin_hash|_pin$|^pin$|secret|totp|recovery|panel_auth|^hash$|token|api_key|^key$|_key$|\
         webhook|cookie)",
    )
    .unwrap()
});

pub fn app_defaults() -> &'static Obj {
    DEFAULTS["app"].as_object().unwrap()
}

pub fn server_defaults() -> &'static Obj {
    DEFAULTS["server"].as_object().unwrap()
}

/// Şifre, PIN, anahtar, webhook gibi gizli alanları her düzeyde çıkarır.
pub fn strip_secrets(v: &Value) -> Value {
    match v {
        Value::Object(m) => Value::Object(
            m.iter().filter(|(k, _)| !SECRET.is_match(k)).map(|(k, v)| (k.clone(), strip_secrets(v))).collect(),
        ),
        Value::Array(a) => Value::Array(a.iter().map(strip_secrets).collect()),
        other => other.clone(),
    }
}

fn now() -> String {
    chrono::Local::now().format("%Y-%m-%dT%H:%M:%S").to_string()
}

/// Python'daki `json.dump(..., ensure_ascii=False, indent=4)` ile aynı biçim.
fn to_json(v: &Obj) -> Vec<u8> {
    let mut out = Vec::new();
    let fmt = serde_json::ser::PrettyFormatter::with_indent(b"    ");
    v.serialize(&mut serde_json::Serializer::with_formatter(&mut out, fmt)).expect("JSON yazımı");
    out
}

fn beside(path: &Path, suffix: &str) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(suffix);
    p.into()
}

fn folder_name(path: &str) -> &str {
    let p = path.trim_end_matches(['/', '\\']);
    let name = p.rsplit(['/', '\\']).next().unwrap_or("");
    if name.is_empty() {
        "Sunucu"
    } else {
        name
    }
}

/// Dosya içeriği -> ayarlar. Sözlük değilse ya da sunucu listesi liste/sözlük değilse geçersiz.
fn parse(text: &str) -> std::result::Result<Obj, String> {
    let Value::Object(m) = serde_json::from_str(text).map_err(|e| e.to_string())? else {
        return Err("kök öğe sözlük değil".into());
    };
    match m.get("servers") {
        None => Ok(m),
        Some(Value::Array(a)) if a.iter().all(Value::is_object) => Ok(m),
        _ => Err("\"servers\" geçersiz".into()),
    }
}

struct Inner {
    path: PathBuf,
    data: Mutex<Obj>,
    broken_copy: Option<PathBuf>,
}

/// Kopyalanabilir; bütün kopyalar aynı ayarları paylaşır.
#[derive(Clone)]
pub struct Settings(Arc<Inner>);

impl Settings {
    /// Dosya yoksa varsayılanlarla başlar. İçerik bozuksa kopyası saklanır ([`Settings::broken_copy`]) ve boş başlar.
    /// Dosya var ama *okunamıyorsa* (izin, kilit) hata döner: boş ayarları üzerine yazmaktansa açılmamak yeğdir.
    pub fn open(path: impl Into<PathBuf>) -> Result<Self> {
        let path = path.into();
        let fail = |e: io::Error| Error::new("{file} okunamadı: {e}").with("file", "config.json").with("e", e);
        let text = match read_text(&path) {
            Ok(t) => Some(t),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(fail(e)),
        };
        let mut broken_copy = None;
        let mut raw = match text.as_deref().map(parse) {
            None => Obj::new(),
            Some(Ok(m)) => m,
            Some(Err(_)) => {
                let keep = beside(&path, &format!(".bozuk-{}", chrono::Local::now().format("%Y%m%d-%H%M%S")));
                std::fs::copy(&path, &keep).map_err(fail)?;
                broken_copy = Some(keep);
                Obj::new()
            }
        };
        migrate_single_server(&mut raw);
        let s = Self(Arc::new(Inner { path, data: Mutex::new(complete(raw)), broken_copy }));
        if text.map(String::into_bytes) != Some(to_json(&s.lock())) {
            s.save()?;
        }
        Ok(s)
    }

    pub fn path(&self) -> &Path {
        &self.0.path
    }

    /// Açılışta config.json okunamadıysa kenara konan kopyası.
    pub fn broken_copy(&self) -> Option<&Path> {
        self.0.broken_copy.as_deref()
    }

    fn lock(&self) -> MutexGuard<'_, Obj> {
        self.0.data.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Veriyi kilit altında değiştirir ve kaydeder.
    fn edit<R>(&self, f: impl FnOnce(&mut Obj) -> R) -> Result<R> {
        let mut d = self.lock();
        let r = f(&mut d);
        self.write(&d)?;
        Ok(r)
    }

    pub fn save(&self) -> Result<()> {
        self.write(&self.lock())
    }

    fn write(&self, data: &Obj) -> Result<()> {
        let path = &self.0.path;
        hide_file(path, false, false); // Windows gizli dosyanın üzerine yazdırmaz: önce aç, sonra gizle
        let r = write_atomic(path, &to_json(data));
        hide_file(path, true, true);
        r.map_err(|e| Error::new("Kaydedilemedi: {e}").with("e", e))
    }

    pub fn get(&self, key: &str) -> Value {
        self.lock().get(key).or_else(|| app_defaults().get(key)).cloned().unwrap_or(Value::Null)
    }

    pub fn set(&self, key: &str, value: impl Into<Value>) -> Result<()> {
        self.edit(|d| {
            d.insert(key.to_owned(), value.into());
        })
    }

    // ---- sunucular
    pub fn servers(&self) -> Vec<ServerProfile> {
        let ids: Vec<String> = list(&self.lock()).iter().filter_map(|s| Some(s["id"].as_str()?.to_owned())).collect();
        ids.into_iter().map(|id| ServerProfile { settings: self.clone(), id }).collect()
    }

    pub fn server(&self, id: &str) -> Option<ServerProfile> {
        self.servers().into_iter().find(|s| s.id == id)
    }

    pub fn add_server(&self, path: &str, name: &str) -> Result<ServerProfile> {
        let mut extra = Obj::new();
        extra.insert("server_path".into(), path.into());
        extra.insert("name".into(), name.into());
        let s = new_server(extra);
        let id = s["id"].as_str().unwrap().to_owned();
        self.edit(|d| list_mut(d).push(Value::Object(s)))?;
        Ok(ServerProfile { settings: self.clone(), id })
    }

    /// Yalnızca listeden çıkarır; sunucu klasörüne dokunmaz.
    pub fn remove_server(&self, id: &str) -> Result<()> {
        self.edit(|d| {
            list_mut(d).retain(|s| s["id"] != id);
            if d.get("last_server").is_some_and(|v| v == id) {
                d.insert("last_server".into(), "".into());
            }
        })
    }

    /// Son açılan sunucu olarak işaretler.
    pub fn touch(&self, id: &str) -> Result<()> {
        self.edit(|d| {
            if let Some(s) = find_mut(d, id) {
                s.insert("last_opened".into(), now().into());
                d.insert("last_server".into(), id.into());
            }
        })
    }

    // ---- dışa / içe aktarma
    pub fn export(&self, path: &Path, keep_secrets: bool) -> Result<()> {
        let all = Value::Object(self.lock().clone());
        let out = if keep_secrets { all } else { strip_secrets(&all) };
        let Value::Object(mut out) = out else { unreachable!() };
        out.insert("_spypaper_export".into(), json!({ "secrets": keep_secrets }));
        write_atomic(path, &to_json(&out)).map_err(|e| Error::new("Kaydedilemedi: {e}").with("e", e))
    }

    /// Dışa aktarılmış ayarları yükler; önce geçerli ayarları `config.json.bak`'a yedekler. Sunucu sayısını döndürür.
    pub fn import(&self, path: &Path) -> Result<usize> {
        let text = read_text(path)
            .map_err(|e| Error::new("{file} okunamadı: {e}").with("file", "config.json").with("e", e))?;
        self.import_text(&text)
    }

    pub fn import_text(&self, text: &str) -> Result<usize> {
        let mut new = parse(text).map_err(|_| Error::new("Bu bir Spypaper ayar dosyası değil."))?;
        new.remove("_spypaper_export");
        let new = complete(new);
        let mut d = self.lock();
        let bak = beside(&self.0.path, ".bak");
        hide_file(&bak, false, false);
        write_atomic(&bak, &to_json(&d)).map_err(|e| Error::new("Kaydedilemedi: {e}").with("e", e))?;
        hide_file(&bak, true, true);
        self.write(&new)?;
        *d = new;
        Ok(list(&d).len())
    }
}

fn list(d: &Obj) -> &[Value] {
    d.get("servers").and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn list_mut(d: &mut Obj) -> &mut Vec<Value> {
    let v = d.entry("servers").or_insert_with(|| json!([]));
    if !v.is_array() {
        *v = json!([]);
    }
    v.as_array_mut().unwrap()
}

fn find_mut<'a>(d: &'a mut Obj, id: &str) -> Option<&'a mut Obj> {
    list_mut(d).iter_mut().find(|s| s["id"] == id).and_then(Value::as_object_mut)
}

/// Eksik alanları varsayılanlarla, eksik kimlikleri yenisiyle tamamlar.
fn complete(raw: Obj) -> Obj {
    let mut d = app_defaults().clone();
    d.extend(raw);
    for s in list_mut(&mut d) {
        let s = s.as_object_mut().expect("parse() denetledi");
        for (k, v) in server_defaults() {
            s.entry(k.as_str()).or_insert_with(|| v.clone());
        }
        if !s.get("id").is_some_and(|v| v.as_str().is_some_and(|x| !x.is_empty())) {
            s.insert("id".into(), short_id().into());
        }
    }
    d
}

/// İlk sürümlerin tek sunuculu config.json'ı ({"server_path": …}) -> sunucu listesi.
fn migrate_single_server(raw: &mut Obj) {
    if !raw.contains_key("server_path") || !list(raw).is_empty() {
        return;
    }
    let mut old = Obj::new();
    for k in server_defaults().keys() {
        if let Some(v) = raw.shift_remove(k) {
            old.insert(k.clone(), v);
        }
    }
    if old["server_path"].as_str().is_some_and(|p| !p.is_empty()) {
        let s = new_server(old);
        raw.insert("last_server".into(), s["id"].clone());
        raw.insert("servers".into(), json!([s]));
    }
}

fn new_server(extra: Obj) -> Obj {
    let mut d = server_defaults().clone();
    d.extend(extra);
    d.insert("id".into(), short_id().into());
    let blank = |d: &Obj, k: &str| d.get(k).and_then(Value::as_str).unwrap_or("").is_empty();
    if blank(&d, "created") {
        d.insert("created".into(), now().into());
    }
    let path = d["server_path"].as_str().unwrap_or("").to_owned();
    if blank(&d, "name") {
        d.insert("name".into(), folder_name(&path).into());
    }
    let jars = detect::jars(Path::new(&path));
    if let Some(first) = jars.first() {
        if !jars.iter().any(|j| d["jar_name"] == *j) {
            d.insert("jar_name".into(), first.as_str().into());
        }
    }
    d
}

/// Kayıtlı tek bir sunucu. Değerler her okunuşta güncel ayarlardan gelir.
#[derive(Clone)]
pub struct ServerProfile {
    settings: Settings,
    id: String,
}

impl ServerProfile {
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn get(&self, key: &str) -> Value {
        let d = self.settings.lock();
        list(&d)
            .iter()
            .find(|s| s["id"] == self.id.as_str())
            .and_then(|s| s.get(key))
            .or_else(|| server_defaults().get(key))
            .cloned()
            .unwrap_or(Value::Null)
    }

    /// Kayıtlı bütün alanlar.
    pub fn all(&self) -> Value {
        list(&self.settings.lock()).iter().find(|s| s["id"] == self.id.as_str()).cloned().unwrap_or(Value::Null)
    }

    /// Metin alanı; yoksa ya da metin değilse boş.
    pub fn text(&self, key: &str) -> String {
        self.get(key).as_str().unwrap_or_default().to_owned()
    }

    pub fn set(&self, key: &str, value: impl Into<Value>) -> Result<()> {
        self.settings.edit(|d| {
            if let Some(s) = find_mut(d, &self.id) {
                s.insert(key.to_owned(), value.into());
            }
        })
    }

    pub fn name(&self) -> String {
        let n = self.text("name");
        if n.is_empty() {
            folder_name(&self.text("server_path")).to_owned()
        } else {
            n
        }
    }

    pub fn path(&self) -> PathBuf {
        self.text("server_path").into()
    }
}

/// Python'daki doğruluk: 0, "", [], {} ve null yanlıştır.
pub(crate) fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// Tam sayı: sayı (kesri atılır) ya da sayı yazan metin. Eski ayar dosyalarında ikisi de var.
pub(crate) fn whole(v: &Value) -> Option<i64> {
    match v {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Value::String(s) => s.trim().parse().ok(),
        Value::Bool(b) => Some(i64::from(*b)),
        _ => None,
    }
}
