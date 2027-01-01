//! Envanter ikonları (core/iconrender.py): çit, merdiven, duvar gibi eşyaların düz resmi yoktur; oyun onları 3B
//! modelden çizer. Aynısı burada, kullanıcının kendi istemci jar'ından yapılır.
use crate::image::Image;
use serde_json::Value;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::Path;
use std::rc::Rc;
use zip::ZipArchive;

const SIZE: u32 = 64;
/// Çimen, yaprak gibi renklendirilen yüzeyler.
const TINT: [u32; 3] = [0x79, 0xc0, 0x5a];
type V3 = [f64; 3];

struct Jar<'a> {
    zip: &'a mut ZipArchive<fs::File>,
    names: HashSet<String>,
    models: HashMap<String, Rc<Value>>,
    textures: HashMap<String, Option<Rc<Image>>>,
}

fn plain(r: &str) -> &str {
    r.strip_prefix("minecraft:").unwrap_or(r)
}

impl Jar<'_> {
    fn bytes(&mut self, path: &str) -> Option<Vec<u8>> {
        let mut out = Vec::new();
        self.zip.by_name(path).ok()?.take(4 << 20).read_to_end(&mut out).ok()?;
        Some(out)
    }

    fn json(&mut self, path: &str) -> Value {
        self.bytes(path).and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default()
    }

    fn model(&mut self, r: &str) -> Rc<Value> {
        if let Some(m) = self.models.get(r) {
            return m.clone();
        }
        let m = Rc::new(self.json(&format!("assets/minecraft/models/{r}.json")));
        self.models.insert(r.to_owned(), m.clone());
        m
    }

    /// Canlandırmalı dokunun ilk karesi.
    fn texture(&mut self, r: &str) -> Option<Rc<Image>> {
        let r = plain(r);
        if let Some(t) = self.textures.get(r) {
            return t.clone();
        }
        let t = self.bytes(&format!("assets/minecraft/textures/{r}.png")).and_then(|d| Image::read(&d));
        let t = t.map(|i| Rc::new(if i.height > i.width { i.cut(0, 0, i.width, i.width) } else { i }));
        self.textures.insert(r.to_owned(), t.clone());
        t
    }

    /// Eşyanın modeli: items/<id>.json (1.21.4+), yoksa models/item/<id>.json.
    fn item_model(&mut self, id: &str) -> Option<String> {
        if self.names.contains(&format!("assets/minecraft/items/{id}.json")) {
            let d = self.json(&format!("assets/minecraft/items/{id}.json"));
            let mut queue = vec![d["model"].clone()];
            let mut i = 0;
            while let Some(m) = queue.get(i).cloned() {
                i += 1;
                if m["type"].as_str().is_some_and(|t| t.ends_with("model")) {
                    if let Some(r) = m["model"].as_str() {
                        return Some(r.to_owned());
                    }
                }
                let next = ["fallback", "on_false", "on_true", "model"].iter().map(|k| m[*k].clone());
                queue.extend(next.filter(Value::is_object));
                for k in ["cases", "entries"] {
                    queue.extend(m[k].as_array().into_iter().flatten().map(|c| c["model"].clone()));
                }
            }
            return None;
        }
        self.names.contains(&format!("assets/minecraft/models/item/{id}.json")).then(|| format!("item/{id}"))
    }

    fn render(&mut self, model: &str) -> Option<Image> {
        let (mut textures, mut elements, mut gui): (HashMap<String, String>, Option<Value>, Option<V3>) =
            Default::default();
        let (mut next, mut seen, mut flat) = (Some(plain(model).to_owned()), HashSet::new(), false);
        while let Some(r) = next.filter(|r| seen.insert(r.clone())) {
            if matches!(r.as_str(), "item/generated" | "builtin/generated" | "item/handheld") {
                flat = true;
                break;
            }
            let m = self.model(&r);
            for (k, v) in m["textures"].as_object().into_iter().flatten() {
                // 26.x'te doku bir nesne de olabilir: {"sprite": …}
                if let Some(t) = v.as_str().or(v["sprite"].as_str()) {
                    textures.entry(k.clone()).or_insert_with(|| t.to_owned());
                }
            }
            if elements.is_none() && m["elements"].as_array().is_some_and(|e| !e.is_empty()) {
                elements = Some(m["elements"].clone());
            }
            gui = gui.or_else(|| numbers(&m["display"]["gui"]["rotation"]));
            next = m["parent"].as_str().map(|p| plain(p).to_owned());
        }
        let find = |name: &str| {
            let mut v = textures.get(name.trim_start_matches('#'))?;
            for _ in 0..8 {
                match v.strip_prefix('#') {
                    Some(n) => v = textures.get(n)?,
                    None => return Some(v.clone()),
                }
            }
            None
        };
        let mut out = Image::new(SIZE, SIZE);
        let Some(elements) = elements.filter(|_| !flat) else {
            let mut drawn = false;
            for i in 0..5 {
                let Some(img) = find(&format!("layer{i}")).and_then(|t| self.texture(&t)) else { continue };
                for (x, y) in (0..SIZE).flat_map(|y| (0..SIZE).map(move |x| (x, y))) {
                    over(&mut out, x, y, img.get(x * img.width / SIZE, y * img.height / SIZE));
                }
                drawn = true;
            }
            return drawn.then_some(out);
        };
        let turn = turner(gui.unwrap_or([30.0, 225.0, 0.0]));
        let mut all: Vec<(f64, [V3; 3], Image)> = Vec::new();
        for el in elements.as_array()? {
            let (Some(a), Some(b)) = (numbers(&el["from"]), numbers(&el["to"])) else { continue };
            for (name, face) in el["faces"].as_object().into_iter().flatten() {
                let Some((corners, uv, normal, shade)) = face_of(name, a, b) else { continue };
                let n = turn(normal);
                if n[2] <= 1e-6 {
                    continue; // kameraya bakmıyor
                }
                let tex = face["texture"].as_str().and_then(find).and_then(|t| self.texture(&t));
                let Some(img) = tex else { continue };
                let given = face["uv"].as_array().and_then(|u| {
                    let v: Vec<f64> = u.iter().filter_map(Value::as_f64).collect();
                    <[f64; 4]>::try_from(v).ok()
                });
                let mut part = crop(&img, given.unwrap_or(uv));
                for _ in 0..(face["rotation"].as_i64().unwrap_or(0) / 90).rem_euclid(4) {
                    part = quarter(&part);
                }
                let shade = if el["shade"] == false { 1.0 } else { shade };
                let tint = face.get("tintindex").is_some();
                for p in part.rgba.chunks_exact_mut(4) {
                    for (c, t) in p.iter_mut().zip(TINT) {
                        let v = if tint { u32::from(*c) * t / 255 } else { u32::from(*c) };
                        *c = (f64::from(v) * shade).round() as u8;
                    }
                }
                let points = corners.map(|c| turn(c.map(|v| v - 8.0)));
                all.push((points.iter().map(|q| q[2]).sum::<f64>() / 3.0 + n[2] * 0.01, points, part));
            }
        }
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, points, part) in &all {
            paint(&mut out, points, part);
        }
        (!all.is_empty()).then_some(out)
    }
}

fn numbers(v: &Value) -> Option<V3> {
    let v: Vec<f64> = v.as_array()?.iter().filter_map(Value::as_f64).collect();
    v.try_into().ok()
}

/// (sol üst, sağ üst, sol alt köşe), varsayılan uv, yön, ışık
fn face_of(name: &str, [x1, y1, z1]: V3, [x2, y2, z2]: V3) -> Option<([V3; 3], [f64; 4], V3, f64)> {
    let v = |y1: f64, y2: f64| (16.0 - y2, 16.0 - y1);
    let (top, bottom) = v(y1, y2);
    Some(match name {
        "north" => {
            ([[x2, y2, z1], [x1, y2, z1], [x2, y1, z1]], [16.0 - x2, top, 16.0 - x1, bottom], [0.0, 0.0, -1.0], 0.8)
        }
        "south" => ([[x1, y2, z2], [x2, y2, z2], [x1, y1, z2]], [x1, top, x2, bottom], [0.0, 0.0, 1.0], 0.8),
        "west" => ([[x1, y2, z1], [x1, y2, z2], [x1, y1, z1]], [z1, top, z2, bottom], [-1.0, 0.0, 0.0], 0.6),
        "east" => {
            ([[x2, y2, z2], [x2, y2, z1], [x2, y1, z2]], [16.0 - z2, top, 16.0 - z1, bottom], [1.0, 0.0, 0.0], 0.6)
        }
        "up" => ([[x1, y2, z1], [x2, y2, z1], [x1, y2, z2]], [x1, z1, x2, z2], [0.0, 1.0, 0.0], 1.0),
        "down" => ([[x1, y1, z2], [x2, y1, z2], [x1, y1, z1]], [x1, 16.0 - z2, x2, 16.0 - z1], [0.0, -1.0, 0.0], 0.5),
        _ => return None,
    })
}

fn turner(gui: V3) -> impl Fn(V3) -> V3 {
    let (sx, cx) = gui[0].to_radians().sin_cos();
    let (sy, cy) = (-gui[1]).to_radians().sin_cos();
    move |[x, y, z]| {
        let (x, z) = (x * cy + z * sy, -x * sy + z * cy);
        [x, y * cx - z * sx, y * sx + z * cx]
    }
}

/// uv (0-16) bölgesi; ters uv aynalamadır.
fn crop(img: &Image, [u1, v1, u2, v2]: [f64; 4]) -> Image {
    let s = f64::from(img.width) / 16.0;
    let size = |a: f64, b: f64| ((a - b).abs() * s).round_ties_even().clamp(1.0, f64::from(img.width)) as u32;
    let start = |a: f64, b: f64| (a.min(b) * s).round_ties_even().max(0.0) as u32;
    let part = img.cut(start(u1, u2), start(v1, v2), size(u1, u2), size(v1, v2));
    let mut out = Image::new(part.width, part.height);
    for (x, y) in (0..part.width).flat_map(|x| (0..part.height).map(move |y| (x, y))) {
        let from = (if u2 < u1 { part.width - 1 - x } else { x }, if v2 < v1 { part.height - 1 - y } else { y });
        out.set(x, y, part.get(from.0, from.1));
    }
    out
}

/// Saat yönünde çeyrek tur.
fn quarter(i: &Image) -> Image {
    let mut out = Image::new(i.height, i.width);
    for (x, y) in (0..i.width).flat_map(|x| (0..i.height).map(move |y| (x, y))) {
        out.set(i.height - 1 - y, x, i.get(x, y));
    }
    out
}

fn over(out: &mut Image, x: u32, y: u32, c: [u8; 4]) {
    let (a, old) = (f64::from(c[3]) / 255.0, out.get(x, y));
    let b = f64::from(old[3]) / 255.0 * (1.0 - a);
    if a <= 0.0 {
        return;
    }
    let mix = |i: usize| ((f64::from(c[i]) * a + f64::from(old[i]) * b) / (a + b)).round() as u8;
    out.set(x, y, [mix(0), mix(1), mix(2), ((a + b) * 255.0).round() as u8]);
}

fn paint(out: &mut Image, points: &[V3; 3], part: &Image) {
    let scale = f64::from(SIZE) / 26.0; // 16 birimlik küp ~42 piksel; çıkıntılara pay
    let half = f64::from(SIZE) / 2.0;
    let [(x0, y0), (x1, y1), (x2, y2)] = points.map(|p| (half + p[0] * scale, half - p[1] * scale));
    let (ax, ay, bx, by) = (x1 - x0, y1 - y0, x2 - x0, y2 - y0);
    let det = ax * by - ay * bx;
    if det.abs() < 1e-9 {
        return;
    }
    for (x, y) in (0..SIZE).flat_map(|y| (0..SIZE).map(move |x| (x, y))) {
        let (dx, dy) = (f64::from(x) + 0.5 - x0, f64::from(y) + 0.5 - y0);
        let (u, v) = ((dx * by - dy * bx) / det, (ax * dy - ay * dx) / det);
        if (0.0..1.0).contains(&u) && (0.0..1.0).contains(&v) {
            let at = ((u * f64::from(part.width)) as u32, (v * f64::from(part.height)) as u32);
            over(out, x, y, part.get(at.0, at.1));
        }
    }
}

/// Jar'daki bütün eşyaların ikonlarını `<dest>/<id>.png` olarak yazar; yazılan sayı. `step` `false` dönerse durur.
pub fn render_all(jar: &Path, dest: &Path, step: &mut dyn FnMut(u64, u64) -> bool) -> std::io::Result<usize> {
    fs::create_dir_all(dest)?;
    let zip = &mut ZipArchive::new(fs::File::open(jar)?)?;
    let names: HashSet<String> = zip.file_names().map(str::to_owned).collect();
    let ids = |dir: &str| -> BTreeSet<String> {
        let id = |n: &String| n.strip_prefix(dir)?.strip_suffix(".json").map(str::to_owned);
        let ok = |n: &String| n.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
        names.iter().filter_map(id).filter(ok).collect()
    };
    let mut all = ids("assets/minecraft/items/");
    if all.is_empty() {
        all = ids("assets/minecraft/models/item/");
    }
    let mut jar = Jar { zip, names, models: HashMap::new(), textures: HashMap::new() };
    let mut n = 0;
    for (i, id) in all.iter().enumerate() {
        if let Some(img) = jar.item_model(id).and_then(|m| jar.render(&m)) {
            fs::write(dest.join(format!("{id}.png")), img.png())?;
            n += 1;
        }
        if i % 50 == 0 && !step(i as u64, all.len() as u64) {
            break;
        }
    }
    Ok(n)
}
