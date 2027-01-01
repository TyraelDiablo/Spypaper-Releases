//! Sunucu log iletilerinin çevirisi; çevrimdışı çalışır (core/logtrans.py).
//!
//! Ölüm, giriş, başarım ve komut yanıtları oyunun kendi dil dosyalarından üretilir: İngilizce şablonla eşleşen ileti,
//! hedef dildeki şablona aynı argümanlarla yazılır. Sunucunun (Paper/Spigot/vanilla) kendi satırları hazır tablodan
//! (`logtable.json`, tools/gen_logtable.py) panel diline çevrilir. Eklenti satırlarına dokunulmaz.
use crate::gamelang::GameLang;
use crate::i18n;
use crate::Lang;
use regex::Regex;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, OnceLock, RwLock};

/// Argümanlı şablonun en az bu kadar sabit metni olmalı ("%s" tek başına her şeye uyar).
const MIN_FIXED: usize = 6;
const TEMPLATES: [&str; 9] = [
    "death.",
    "multiplayer.player.joined",
    "multiplayer.player.left",
    "chat.type.advancement.",
    "multiplayer.disconnect.",
    "commands.",
    "command.",
    "permissions.requires.",
    "argument.",
];
const EXACT: [&str; 6] =
    ["multiplayer.disconnect.", "disconnect.", "command.", "commands.", "permissions.", "argument."];
const NAMES: [&str; 7] = [
    "entity.minecraft.",
    "item.minecraft.",
    "block.minecraft.",
    "gameMode.",
    "options.difficulty.",
    "effect.minecraft.",
    "enchantment.minecraft.",
];
const CACHE: usize = 5000;

static ADMIN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\[([^\]:]+): (.+)\]$").unwrap());
static LOGGER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\[([^\]]+)\] (.*)$").unwrap());
static PREFIX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(\[\d{4}-\d{2}-\d{2} [^\]]+\]\s?|(?:\[[^\]]*\]\s*)+:\s?)(.*)$").unwrap()
    // ilk seçenek: Bedrock
});

// ------------------------------------------------------------------ sunucunun kendi satırları
#[derive(Deserialize)]
struct RawTable {
    loggers: Vec<String>,
    logger_prefixes: Vec<String>,
    rows: Vec<(String, String, Vec<usize>)>,
}

struct Row {
    /// Düzenli ifadenin başındaki düz metin; tutmuyorsa ifade hiç derlenmez.
    head: String,
    pattern: String,
    regex: OnceLock<Regex>,
    template: String,
    /// Yeniden çevrilecek gruplar (0'dan), ör. bağlantı kopma nedeni.
    again: Vec<usize>,
}

struct Table {
    loggers: Vec<String>,
    logger_prefixes: Vec<String>,
    rows: Vec<Row>,
}

static TABLE: LazyLock<Table> = LazyLock::new(|| {
    let raw: RawTable = serde_json::from_str(include_str!("logtable.json")).expect("logtable.json");
    let row = |(pattern, template, again): (String, String, Vec<usize>)| Row {
        head: literal_head(&pattern),
        regex: OnceLock::new(),
        pattern,
        template,
        again,
    };
    Table { loggers: raw.loggers, logger_prefixes: raw.logger_prefixes, rows: raw.rows.into_iter().map(row).collect() }
});

/// `^Saved \(x` -> "Saved (": ifadenin her eşleşmesinin başlaması gereken metin.
fn literal_head(pattern: &str) -> String {
    let Some(body) = pattern.strip_prefix('^') else { return String::new() };
    let (mut depth, mut esc) = (0i32, false);
    for c in body.chars() {
        match c {
            _ if esc => esc = false,
            '\\' => esc = true,
            '(' => depth += 1,
            ')' => depth -= 1,
            '|' if depth == 0 => return String::new(),
            _ => {}
        }
    }
    let mut out: Vec<char> = Vec::new();
    let mut it = body.chars().peekable();
    while let Some(c) = it.next() {
        let lit = match c {
            '\\' => match it.next() {
                Some(e) if !e.is_ascii_alphanumeric() => e,
                _ => break,
            },
            '.' | '[' | '(' | '*' | '+' | '?' | '{' | '|' | '$' | '^' => break,
            c => c,
        };
        match it.peek() {
            Some('?' | '*' | '{') => break, // bu harf isteğe bağlı
            _ => out.push(lit),
        }
    }
    out.into_iter().collect()
}

impl Row {
    fn captures<'t>(&self, msg: &'t str) -> Option<Vec<&'t str>> {
        if !msg.starts_with(self.head.as_str()) {
            return None;
        }
        let re = self.regex.get_or_init(|| Regex::new(&self.pattern).expect("logtable.json ifadesi"));
        let c = re.captures(msg)?;
        Some(c.iter().skip(1).map(|g| g.map_or("", |m| m.as_str())).collect())
    }
}

// ------------------------------------------------------------------ oyunun şablonları
/// "%1$s was slain by %2$s": sabit parçalar ve aradaki argüman numaraları.
struct Template {
    fixed: usize,
    parts: Vec<String>,
    order: Vec<usize>,
    key: String,
}

/// (sabit parçalar, argüman sırası); parça sayısı argümandan bir fazladır.
fn split_template(tpl: &str) -> (Vec<String>, Vec<usize>) {
    static ARG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"%(?:(\d+)\$)?s").unwrap());
    let (mut parts, mut order, mut pos, mut seq) = (Vec::new(), Vec::new(), 0, 0);
    for c in ARG.captures_iter(tpl) {
        let m = c.get(0).unwrap();
        parts.push(tpl[pos..m.start()].to_owned());
        order.push(c.get(1).and_then(|n| n.as_str().parse().ok()).unwrap_or_else(|| {
            seq += 1;
            seq
        }));
        pos = m.end();
    }
    parts.push(tpl[pos..].to_owned());
    (parts, order)
}

fn fill(tpl: &str, args: &HashMap<usize, String>) -> String {
    let (parts, order) = split_template(tpl);
    let mut out = parts[0].clone();
    for (n, part) in order.iter().zip(&parts[1..]) {
        out.push_str(args.get(n).map_or("", String::as_str));
        out.push_str(part);
    }
    out
}

/// Sabit parçalar sırayla bulunur; aradaki her argüman en az bir harftir ve olabildiğince kısadır.
fn match_parts<'t>(parts: &[String], msg: &'t str) -> Option<Vec<&'t str>> {
    let mut rest = msg.strip_prefix(parts[0].as_str())?;
    let mut out = Vec::with_capacity(parts.len() - 1);
    for (i, part) in parts[1..].iter().enumerate() {
        let min = rest.chars().next()?.len_utf8();
        let at = if i + 2 == parts.len() {
            rest.len().checked_sub(part.len()).filter(|&a| a >= min && rest.ends_with(part.as_str()))?
        } else {
            min + rest[min..].find(part.as_str())?
        };
        out.push(&rest[..at]);
        rest = &rest[at + part.len()..];
    }
    rest.is_empty().then_some(out)
}

#[derive(Default)]
struct Game {
    lang: GameLang,
    templates: Vec<Template>,
    exact: HashMap<String, String>,
    /// İngilizce ad -> anahtar ("Zombie" -> entity.minecraft.zombie)
    names: HashMap<String, String>,
}

impl Game {
    fn new(lang: GameLang) -> Self {
        let mut g = Self::default();
        let starts = |k: &str, list: &[&str]| list.iter().any(|p| k.starts_with(p));
        for (k, v) in &lang.en {
            let Some(v) = v.as_str() else { continue };
            if v.contains('%') {
                if starts(k, &TEMPLATES) {
                    let (parts, order) = split_template(v);
                    let fixed = parts.concat().trim().chars().count();
                    if fixed >= MIN_FIXED {
                        g.templates.push(Template { fixed, parts, order, key: k.clone() });
                    }
                }
            } else if v.chars().count() >= MIN_FIXED && starts(k, &EXACT) {
                g.exact.entry(v.to_owned()).or_insert_with(|| k.clone());
            }
            if starts(k, &NAMES) || (k.starts_with("advancements.") && k.ends_with(".title")) {
                g.names.entry(v.to_owned()).or_insert_with(|| k.clone());
            }
        }
        g.templates.sort_by_key(|t| std::cmp::Reverse(t.fixed)); // en özel şablon önce
        g.lang = lang;
        g
    }

    fn active(&self) -> bool {
        !self.lang.en.is_empty() && self.lang.code != "en_us"
    }

    /// Argüman bir varlık, eşya ya da başarım adıysa o da çevrilir: "[Stone Age]" -> "[Taş Devri]".
    fn name(&self, a: &str) -> String {
        let inner = a.strip_prefix('[').and_then(|s| s.strip_suffix(']'));
        let core = inner.unwrap_or(a);
        let out = self.names.get(core).and_then(|k| self.lang.data.get(k)?.as_str()).unwrap_or(core);
        if inner.is_some() {
            format!("[{out}]")
        } else {
            out.to_owned()
        }
    }
}

// ------------------------------------------------------------------ çevirmen
#[derive(Clone)]
pub struct LogTranslator(Arc<Inner>);

struct Inner {
    ui: Lang,
    game: RwLock<Arc<Game>>,
    /// Sonuçlar ve hangi panel dilinde üretildikleri.
    cache: Mutex<(String, HashMap<String, String>)>,
}

impl LogTranslator {
    pub fn new(ui: &Lang) -> Self {
        Self(Arc::new(Inner { ui: ui.clone(), game: RwLock::default(), cache: Mutex::default() }))
    }

    pub fn set_game(&self, lang: GameLang) {
        let game = Arc::new(Game::new(lang));
        *self.0.game.write().unwrap() = game;
        self.0.cache.lock().unwrap().1.clear();
    }

    /// Saat önekinden sonraki ileti; çevrilemiyorsa olduğu gibi döner.
    pub fn message(&self, msg: &str) -> String {
        let ui = self.0.ui.get();
        {
            let mut c = self.0.cache.lock().unwrap();
            if c.0 != ui.lang() {
                *c = (ui.lang().to_owned(), HashMap::new());
            }
            if let Some(hit) = c.1.get(msg) {
                return hit.clone();
            }
        }
        let game = self.0.game.read().unwrap().clone();
        let out = translate(&game, &ui, msg, 0);
        let mut c = self.0.cache.lock().unwrap();
        // bu arada dil ya da oyun dosyaları değiştiyse eski sonuç saklanmaz
        if c.0 == ui.lang() && Arc::ptr_eq(&game, &self.0.game.read().unwrap()) {
            if c.1.len() >= CACHE {
                c.1.clear();
            }
            c.1.insert(msg.to_owned(), out.clone());
        }
        out
    }

    /// Bütün log satırı; saat ve düzey öneki korunur.
    pub fn line(&self, raw: &str) -> String {
        match PREFIX.captures(raw) {
            Some(c) => format!("{}{}", &c[1], self.message(&c[2])),
            None => self.message(raw),
        }
    }

    /// Başarım, varlık ya da eşya adı; bilinmiyorsa olduğu gibi.
    pub fn title(&self, text: &str) -> String {
        let game = self.0.game.read().unwrap().clone();
        if game.active() {
            game.name(text)
        } else {
            text.to_owned()
        }
    }
}

fn translate(game: &Game, ui: &i18n::Translator, msg: &str, depth: u8) -> String {
    if depth > 3 || msg.is_empty() {
        return msg.to_owned();
    }
    let again = |m: &str| translate(game, ui, m, depth + 1);
    if let Some(rest) = msg.strip_prefix("System chat: ") {
        return again(rest); // Paper 26.x öneki
    }
    if let Some(c) = LOGGER.captures(msg) {
        let (name, rest) = (&c[1], c.get(2).unwrap().as_str());
        if name == "Not Secure" {
            return format!("[{}] {rest}", ui.t("Doğrulanmamış")); // imzasız sohbet: yalnızca etiket çevrilir
        }
        if TABLE.loggers.iter().any(|l| l == name) || TABLE.logger_prefixes.iter().any(|p| name.starts_with(p.as_str()))
        {
            return format!("[{name}] {}", again(rest));
        }
    }
    if game.active() {
        // oyunun bu dildeki çevirisi yoksa (İngilizce kaldıysa) hazır tabloya da bakılır
        if let Some(out) = from_game(game, msg, &again).filter(|out| out != msg) {
            return out;
        }
    }
    if ui.lang().starts_with("en") {
        return msg.to_owned(); // sunucu zaten İngilizce yazıyor
    }
    for row in &TABLE.rows {
        let Some(groups) = row.captures(msg) else { continue };
        let args: Vec<(String, String)> = groups
            .iter()
            .enumerate()
            .map(|(i, g)| (i.to_string(), if row.again.contains(&i) { again(g) } else { (*g).to_owned() }))
            .collect();
        let out = ui.tf(&row.template, &args);
        let width = msg.chars().count();
        if width > 2 && msg.starts_with('#') && msg.ends_with('#') {
            return format!("#{}#", center(out.trim_matches('#').trim(), width - 2));
            // çerçeveli başlık
        }
        return out;
    }
    msg.to_owned()
}

fn from_game(game: &Game, msg: &str, again: &dyn Fn(&str) -> String) -> Option<String> {
    let data = |k: &str| game.lang.data.get(k).and_then(|v| v.as_str());
    if game.lang.en.contains_key("chat.type.admin") {
        if let Some(c) = ADMIN.captures(msg) {
            let inner = again(&c[2]);
            if inner != c[2] {
                let args = HashMap::from([(1, c[1].to_owned()), (2, inner)]);
                return Some(fill(data("chat.type.admin").unwrap_or("[%s: %s]"), &args));
            }
        }
    }
    for t in &game.templates {
        if let Some(groups) = match_parts(&t.parts, msg) {
            let args = t.order.iter().copied().zip(groups.into_iter().map(|g| game.name(g))).collect();
            return Some(fill(data(&t.key)?, &args));
        }
    }
    data(game.exact.get(msg)?).map(str::to_owned)
}

/// Python'daki `str.center`.
fn center(s: &str, width: usize) -> String {
    let pad = width.saturating_sub(s.chars().count());
    let left = pad / 2 + (pad & width & 1);
    format!("{}{s}{}", " ".repeat(left), " ".repeat(pad - left))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heads() {
        assert_eq!(literal_head(r"^Saved the game$"), "Saved the game");
        assert_eq!(literal_head(r"^Done \(([\d.,]+)s\)!"), "Done (");
        assert_eq!(literal_head(r"^Initialized (\d+) plugins?$"), "Initialized ");
        assert_eq!(literal_head(r"^plugins?$"), "plugin");
        assert_eq!(literal_head(r"^a|b$"), "");
        assert_eq!(literal_head(r"^(a|b) c$"), "");
        assert_eq!(literal_head(r"x"), "");
    }

    /// Her satırın ifadesi derleniyor ve şablondaki {n} sayısı gruplarla uyuşuyor mu?
    #[test]
    fn table_is_sound() {
        static N: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{(\d+)\}").unwrap());
        for r in &TABLE.rows {
            let re = Regex::new(&r.pattern).unwrap_or_else(|e| panic!("{}: {e}", r.pattern));
            let groups = re.captures_len() - 1;
            for c in N.captures_iter(&r.template) {
                assert!(c[1].parse::<usize>().unwrap() < groups, "{}", r.template);
            }
            assert!(r.again.iter().all(|&i| i < groups), "{}", r.template);
        }
        assert!(TABLE.rows.len() > 800);
    }

    #[test]
    fn template_matching_is_shortest() {
        let m = |tpl: &str, msg: &str| {
            let (parts, _) = split_template(tpl);
            match_parts(&parts, msg).map(|v| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>())
        };
        assert_eq!(m("%s was slain by %s", "Ali was slain by a was slain by b").unwrap(), ["Ali", "a was slain by b"]);
        assert_eq!(m("%s%s fell", "ğüş fell").unwrap(), ["ğ", "üş"]);
        assert_eq!(m("%s fell", " fell"), None);
        assert_eq!(m("Set %s to %s", "Set x to "), None);
        assert_eq!(m("a%sa", "aa"), None);
    }
}
