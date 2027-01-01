"""Yedinci bölüm: mod dil dosyaları ve 3B modelden çizilen ikonlar. Bütün dosyalar burada uydurulur."""
import base64
import json
import os
import tempfile
import zipfile

from core import iconrender, modtrans, spymods_rp

MODERN = json.dumps({"item.x.a": "A %s", "item.x.b": "B", "item.x.c": ""})
JARS = {
    "mods/fabric.jar": {"fabric.mod.json": '{"name": "Güzel Mod"}', "assets/x/lang/en_us.json": MODERN, "assets/x/lang/tr_tr.json": '{"item.x.a": "Ğ %s", "eski": "E"}',
                        "assets/y/lang/en_US.json": '// yorum\n{"a": "1", "b": "2",}', "assets/x/lang/de_de.json": "{}"},
    "mods/forge.jar": {"META-INF/mods.toml": 'displayName = "Forge Modu"', "assets/z/lang/en_us.json": '{"tek": "x"}', "assets/q/lang/en_us.json": '{"k": "v", "k2": "v2"}'},
    "mods/bos.jar": {"a.txt": "x"},
    "plugins/eklenti.jar": {"plugin.yml": "name: Eklenti\nmain: x\n", "lang/en.yml": "a: Hello\nb:\n  c: '&aWorld'\n  n: 5\n  l:\n  - bir\n  - iki\nacik: yes\n", "lang/de.yml": "a: Hallo\nb: {c: Welt}\n"},
    "plugins/ceviri.jar": {"plugin.yml": "name: 'Ceviri'\n", "locales/locale.json": '{"a": {"b": "x"}, "c": "y"}', "locales/locale_de.json": "{}", "locales/locale_pt_BR.json": "{}",
                           "messages_en.yml": "x.y: 1a\nz: 'on'\n", "en_US.json": '{"a": "b", "c": "d"}', "fr_FR.json": "{}", "config.yml": "a: b\nc: d\n", "messages.yml": "a: b\nc: d\n"},
}
COPY = {"plugins/Eklenti/lang/tr.yml": "a: Merhaba\n"}
TOKENS = [["A %s", "B %s"], ["%1$s %d", "%d %1$s"], ["§aX", "X"], ["&cA &AB", "&aA &cB"], ["{0} {player}", "{player} {0}"], ["<red>x</red>", "<red>x"], ["%player% a", "%PLAYER% b"], ["a\nb", "a b"], ["x", ""], ["%", "%%"]]


def lang():
    with tempfile.TemporaryDirectory() as d:
        for p, files in JARS.items():
            os.makedirs(os.path.dirname(os.path.join(d, p)), exist_ok=True)
            with zipfile.ZipFile(os.path.join(d, p), "w") as z:
                for n, t in files.items():
                    z.writestr(n, t)
        for p, t in COPY.items():
            os.makedirs(os.path.dirname(os.path.join(d, p)), exist_ok=True)
            with open(os.path.join(d, p), "w", encoding="utf-8") as f:
                f.write(t)
        out = {}
        for code in ("tr_tr", "pt_br"):
            rows = []
            for m in modtrans.scan([os.path.join(d, "mods"), os.path.join(d, "plugins")], code):
                files = []
                for i, f in enumerate(m.files):
                    en, have = modtrans.load(m, i)
                    first = next(iter(en))
                    data, n = modtrans.build(m, i, {**have, first: "YENİ"})
                    files.append([f.en, f.tgt, f.mc, f.label, en, have, n, modtrans.flatten(modtrans._parse(data, f.fmt))])
                rows.append([m.name, m.jar, m.total, m.missing, files])
            out[code] = rows
    return {"jars": JARS, "copy": COPY, "scan": out, "tokens": [[a, b, modtrans.tokens_ok(a, b)] for a, b in TOKENS]}


def icons():
    face = lambda **k: {"texture": "#all", **k}
    side = {f: face() for f in ("north", "south", "east", "west", "up", "down")}
    tex = spymods_rp.png(16, 16, [[(x * 16, y * 16, 128, 0 if x == y == 3 else 255) for x in range(16)] for y in range(16)])
    models = {
        "cube": {"elements": [{"from": [0, 0, 0], "to": [16, 16, 16], "faces": side}]},
        "slab": {"elements": [{"from": [0, 0, 0], "to": [16, 8, 16], "faces": {**side, "up": face(tintindex=0), "north": face(rotation=90), "east": face(uv=[16, 4, 2, 12])}}]},
        "stairs": {"display": {"gui": {"rotation": [30, 135, 0]}}, "elements": [{"from": [0, 0, 0], "to": [16, 8, 16], "faces": side}, {"from": [8, 8, 0], "to": [16, 16, 16], "faces": side, "shade": False}]},
        "flat": {"parent": "minecraft:item/generated", "textures": {"layer0": "#all"}},
    }
    files = {"assets/minecraft/textures/block/t.png": tex}
    for k, m in models.items():
        m.setdefault("textures", {}).setdefault("all", "minecraft:block/t")
        files[f"assets/minecraft/models/item/{k}.json"] = json.dumps(m).encode()
        files[f"assets/minecraft/items/{k}.json"] = json.dumps({"model": {"type": "minecraft:condition", "on_false": {"type": "minecraft:model", "model": f"item/{k}"}}}).encode()
    with tempfile.TemporaryDirectory() as d:
        jar = os.path.join(d, "c.jar")
        with zipfile.ZipFile(jar, "w") as z:
            for n, b in files.items():
                z.writestr(n, b)
        iconrender.render_all(jar, os.path.join(d, "o"))
        made = {}
        for k in models:
            with open(os.path.join(d, "o", k + ".png"), "rb") as f:
                made[k] = base64.b64encode(f.read()).decode()
    return {"files": {k: base64.b64encode(v).decode() for k, v in files.items()}, "icons": made}


def collect():
    return {"modlang": lang(), "icons": icons()}
