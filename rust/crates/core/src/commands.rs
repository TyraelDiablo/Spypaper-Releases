//! Konsol komut önerileri (core/commands.py). Sözdizimi `commands.json`dadır (tools/commands.py üretir):
//! "kelime" sabit, `<ad:tür>` zorunlu, `[ad:tür]` isteğe bağlı parça; `text` türü satırın kalanıdır.
use crate::i18n::Translator;
use serde::Serialize;
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::sync::LazyLock;

const MAX: usize = 8;

static DATA: LazyLock<Value> = LazyLock::new(|| serde_json::from_str(include_str!("commands.json")).unwrap());

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part<'a> {
    Word(&'a str),
    Arg { name: &'a str, kind: &'a str, optional: bool },
}

fn parts(variant: &str) -> Vec<Part<'_>> {
    let one = |tok| -> Option<Part<'_>> {
        let (optional, inner) = match str::strip_prefix(tok, '<') {
            Some(x) => (false, x.strip_suffix('>')?),
            None => (true, tok.strip_prefix('[')?.strip_suffix(']')?),
        };
        let (name, kind) = inner.split_once(':').unwrap_or((inner, inner));
        Some(Part::Arg { name, kind, optional })
    };
    variant.split_whitespace().map(|tok| one(tok).unwrap_or(Part::Word(tok))).collect()
}

/// Yazılmış parçalardan sonra sıradaki parça; biçim uymuyorsa yok.
fn position(variant: &[Part], done: &[&str]) -> Option<usize> {
    let (mut i, mut k) = (0, 0);
    while k < done.len() {
        match variant.get(i)? {
            Part::Word(w) if !done[k].eq_ignore_ascii_case(w) => return None,
            Part::Word(_) => k += 1,
            Part::Arg { kind: "text", .. } => return Some(i),
            Part::Arg { kind, .. } => {
                let n = [("pos", 3), ("rot", 2)].iter().find(|(x, _)| x == kind).map_or(1, |x| x.1);
                if done.len() - k < n {
                    return Some(i); // koordinat yarım
                }
                k += n;
            }
        }
        i += 1;
    }
    Some(i)
}

fn label(part: &Part, tr: &Translator) -> String {
    match part {
        Part::Word(w) => (*w).to_owned(),
        Part::Arg { name, kind, optional } => {
            let of = |m: &str, k: &str| DATA[m][k].as_str();
            let shown = of("named", name).or_else(|| of("names", kind)).or_else(|| of("names", name));
            let shown = shown.map_or(*name, |s| tr.t(s));
            if *optional {
                format!("[{shown}]")
            } else {
                format!("<{shown}>")
            }
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Suggestions {
    /// (girdinin yeni hâli, görünen, açıklama)
    pub items: Vec<(String, String, String)>,
    /// Komutun biçimi, parça parça; `true` sıradaki parçadır.
    pub hint: Vec<(String, bool)>,
}

fn strings(v: &Value) -> impl Iterator<Item = &str> {
    v.as_array().into_iter().flatten().filter_map(Value::as_str)
}

pub struct Context<'a> {
    pub bedrock: bool,
    pub players: Vec<String>,
    /// Aranan metne uyan eşya kimlikleri.
    pub items: &'a dyn Fn(&str) -> Vec<String>,
}

impl Context<'_> {
    fn values(&self, part: &Part, typed: &str) -> Vec<String> {
        let Part::Arg { name, kind, .. } = part else { return Vec::new() };
        let own = &DATA[if self.bedrock { "bedrock" } else { "java" }];
        let list = |v: &Value| strings(v).map(str::to_owned).collect::<Vec<_>>();
        match *kind {
            "player" => self.players.iter().cloned().chain(list(&own["selectors"])).collect(),
            "gamerule" => list(&own["gamerule"]),
            "item" => (self.items)(typed),
            "effect" | "enchant" | "entity" => list(&DATA[kind]),
            _ if own[name].is_array() => list(&own[name]),
            _ => list(&own["sets"][kind]),
        }
    }
}

pub fn suggest(text: &str, ctx: &Context, tr: &Translator) -> Suggestions {
    let text = text.trim_start_matches('/');
    let all: &Map<String, Value> =
        DATA[if ctx.bedrock { "bedrock" } else { "java" }]["commands"].as_object().expect("commands.json");
    let cur = text.rsplit(' ').next().unwrap_or("");
    let base = &text[..text.len() - cur.len()];
    let done: Vec<&str> = base.split(' ').filter(|p| !p.is_empty()).collect();
    let mut out = Suggestions::default();
    let q = cur.to_lowercase();
    let whole = |cmd: &str, v: &[Part], at: Option<usize>| -> Vec<(String, bool)> {
        let rest = v.iter().enumerate().map(|(i, p)| (label(p, tr), Some(i) == at));
        std::iter::once((cmd.to_owned(), false)).chain(rest).collect()
    };
    let Some((cmd, rest)) = done.split_first() else {
        let mut names: Vec<&String> = all.keys().filter(|n| n.starts_with(&q)).collect();
        names.sort();
        for n in names.iter().take(MAX) {
            let first = parts(strings(&all[*n][1]).next().unwrap_or(""));
            let shown: Vec<String> = whole(n, &first, None).into_iter().map(|p| p.0).collect();
            out.items.push((format!("{n} "), shown.join(" "), tr.t(all[*n][0].as_str().unwrap_or("")).to_owned()));
        }
        if let Some(n) = names.iter().find(|n| ***n == q).or(names.first().filter(|_| names.len() == 1)) {
            out.hint = whole(n, &parts(strings(&all[*n][1]).next().unwrap_or("")), None);
        }
        return out;
    };
    let cmd = cmd.to_lowercase();
    let Some(spec) = all.get(&cmd) else { return out };
    let (mut open, mut seen) = (false, HashSet::new());
    for v in strings(&spec[1]).map(parts) {
        let Some(i) = position(&v, rest) else { continue };
        let more = i < v.len();
        if out.hint.is_empty() || (!open && more) {
            out.hint = whole(&cmd, &v, more.then_some(i)); // doldurulacak parçası kalan biçim öncelikli
            open = more;
        }
        let Some(part) = v.get(i) else { continue };
        let (values, what) = match part {
            Part::Word(w) => (vec![(*w).to_owned()], tr.t("sabit").to_owned()),
            arg => (ctx.values(arg, &q), label(arg, tr)),
        };
        for val in values {
            let low = val.to_lowercase();
            let fits =
                low.starts_with(&q) || (!q.contains(':') && low.rsplit(':').next().is_some_and(|x| x.starts_with(&q)));
            if out.items.len() < MAX && fits && seen.insert(low) {
                let end = if val.ends_with(['=', '{']) { "" } else { " " };
                out.items.push((format!("{base}{val}{end}"), val, what.clone()));
            }
        }
    }
    out
}

/// Java'nın efekt (`effect`), büyü (`enchant`) ya da varlık (`entity`) adları.
pub fn list(what: &str) -> Vec<&'static str> {
    strings(&DATA[what]).collect()
}

/// Çevirisi olması gereken bütün metinler (testler için).
#[doc(hidden)]
pub fn texts() -> Vec<String> {
    let mut v = vec!["sabit".to_owned()];
    for m in ["names", "named"] {
        v.extend(DATA[m].as_object().into_iter().flatten().filter_map(|(_, x)| x.as_str().map(str::to_owned)));
    }
    for m in ["java", "bedrock"] {
        let all = DATA[m]["commands"].as_object().into_iter().flatten();
        v.extend(all.filter_map(|(_, x)| x[0].as_str().map(str::to_owned)));
    }
    v
}
