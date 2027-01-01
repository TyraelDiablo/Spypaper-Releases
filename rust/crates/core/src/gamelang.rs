//! Minecraft'ın kendi dil dosyaları (`Translation/<kod>.json`): eşya, büyü ve başarım adları (core/players.py).
//! Dosyalar Mojang'ındır; Spypaper ile dağıtılmaz, kullanıcı kendi oyunundan aldırır.
use crate::util::read_text;
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

pub type Table = Map<String, Value>;

/// Panel dili -> Minecraft dil kodu.
pub fn mc_code(ui_lang: &str) -> String {
    const CODES: [(&str, &str); 16] = [
        ("tr", "tr_tr"),
        ("en", "en_us"),
        ("de", "de_de"),
        ("fr", "fr_fr"),
        ("es", "es_es"),
        ("pt_BR", "pt_br"),
        ("it", "it_it"),
        ("nl", "nl_nl"),
        ("pl", "pl_pl"),
        ("ru", "ru_ru"),
        ("uk", "uk_ua"),
        ("az", "az_az"),
        ("ja", "ja_jp"),
        ("ko", "ko_kr"),
        ("zh_CN", "zh_cn"),
        ("ar", "ar_sa"),
    ];
    CODES.iter().find(|(c, _)| *c == ui_lang).map_or_else(|| ui_lang.to_lowercase(), |(_, m)| (*m).to_owned())
}

/// Dil dosyalarının arandığı klasörler (öncelik sırasıyla). `base`: Spypaper'ın klasörü.
pub fn dirs(base: &Path, server_path: &Path) -> Vec<PathBuf> {
    let mut all = vec![base.join("Translation")];
    all.extend(base.parent().map(|p| p.join("Translation")));
    all.extend([server_path.join("Translation"), server_path.to_owned()]);
    all.retain(|d| d.is_dir());
    all
}

fn find(dirs: &[PathBuf], code: &str) -> Option<PathBuf> {
    let want = format!("{code}.json");
    dirs.iter().find_map(|d| {
        fs::read_dir(d)
            .ok()?
            .flatten()
            .map(|e| e.path())
            .find(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.to_lowercase() == want))
    })
}

fn read(path: &Path) -> Table {
    match read_text(path).map_err(|e| e.to_string()).and_then(|t| serde_json::from_str(&t).map_err(|e| e.to_string())) {
        Ok(Value::Object(m)) => m,
        Ok(_) => Table::new(),
        Err(e) => {
            eprintln!("[oyun dili] {} okunamadı: {e}", path.display());
            Table::new()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Status {
    Ok,
    /// Seçili dilin dosyası yok, İngilizce kullanılıyor.
    English,
    /// Hiç dosya yok; adlar kimlikten üretilir.
    #[default]
    Missing,
}

#[derive(Debug, Clone, Default)]
pub struct GameLang {
    pub code: String,
    pub status: Status,
    /// Seçili dil (eksikler İngilizce).
    pub data: Table,
    pub en: Table,
}

impl GameLang {
    pub fn load(dirs: &[PathBuf], code: &str) -> Self {
        let en_file = find(dirs, "en_us");
        let en = en_file.as_deref().map(read).unwrap_or_default();
        let mut data = en.clone();
        let own = if code == "en_us" { None } else { find(dirs, code) };
        let status = match (&own, &en_file) {
            (Some(p), _) => {
                data.extend(read(p));
                Status::Ok
            }
            (None, Some(_)) if code == "en_us" => Status::Ok,
            (None, Some(_)) => Status::English,
            (None, None) => Status::Missing,
        };
        Self { code: code.to_owned(), status, data, en }
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.data.get(key).and_then(Value::as_str).filter(|s| !s.is_empty())
    }

    pub fn item_name(&self, id: &str) -> String {
        let id = id.replace("minecraft:", "");
        self.get(&format!("item.minecraft.{id}"))
            .or_else(|| self.get(&format!("block.minecraft.{id}")))
            .map_or_else(|| title(&id.replace('_', " ")), str::to_owned)
    }

    pub fn enchant_name(&self, id: &str, level: i64) -> String {
        // tek düzeyli büyülerde düzey yazılmaz
        const SINGLE: [&str; 9] = [
            "mending",
            "silk_touch",
            "infinity",
            "flame",
            "channeling",
            "multishot",
            "aqua_affinity",
            "binding_curse",
            "vanishing_curse",
        ];
        let mut name = self
            .get(&format!("enchantment.minecraft.{id}"))
            .map_or_else(|| title(&id.replace('_', " ")), str::to_owned);
        if level != 0 && (level > 1 || !SINGLE.contains(&id)) {
            name.push(' ');
            match self.get(&format!("enchantment.level.{level}")) {
                Some(l) => name.push_str(l),
                None => name.push_str(&level.to_string()),
            }
        }
        name
    }

    pub fn trim_text(&self, pattern: &str, material: &str) -> String {
        let name =
            |kind: &str, id: &str| self.get(&format!("{kind}.minecraft.{id}")).map_or_else(|| title(id), str::to_owned);
        format!("{} · {}", name("trim_pattern", pattern), name("trim_material", material))
    }

    /// (kimlik, ad); ad ya da kimlik `text` içerenler.
    pub fn search_items(&self, text: &str, limit: usize) -> Vec<(String, String)> {
        let text = text.trim().to_lowercase();
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for (key, value) in &self.data {
            let id = key.strip_prefix("item.minecraft.").or_else(|| key.strip_prefix("block.minecraft."));
            let (Some(id), Some(name)) = (id, value.as_str()) else { continue };
            // noktalı anahtarlar açıklama vb. alt metinlerdir
            if id.contains('.') || seen.contains(id) {
                continue;
            }
            if text.is_empty() || name.to_lowercase().contains(&text) || id.contains(&text) {
                seen.insert(id);
                out.push((id.to_owned(), name.to_owned()));
                if out.len() >= limit {
                    break;
                }
            }
        }
        out
    }
}

/// Python'daki `str.title()`: her kelimenin ilk harfi büyük.
fn title(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut inside = false;
    for c in s.chars() {
        if inside {
            out.extend(c.to_lowercase());
        } else {
            out.extend(c.to_uppercase());
        }
        inside = c.is_alphabetic();
    }
    out
}
