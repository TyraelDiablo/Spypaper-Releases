"""Altıncı bölüm: konsol önerileri."""
from core import commands

INPUTS = ["", "g", "gam", "gamemode", "/give", "give ", "give A", "give Ali ", "give Ali dia", "give Ali minecraft:dia", "give Ali x ",
          "tp ", "tp Ali ~ ~", "tp Ali ~ ~ ~", "tp Ali ~ ~ ~ ", "tp Ali ", "title Ali ", "title Ali times 1 ", "effect give Ali s", "effect ", "gamerule do", "gamerule keep",
          "time set ", "time ", "say merhaba d", "execute in ", "execute in the_n", "yok ", "whitelist add ", "weather rain ", "worldborder set 10 ", "fill 1 2 3 4 5 ",
          "xp add Ali 5 ", "setblock ~ ~ ~ st", "locate ", "allow", "ability Ali ", "mobevent ", "structure save a ", "@", "GIVE ", "summon w", "enchant Ali pr", "  ", "tell  Ali "]


def one(text, edition):
    r = commands.suggest(text, {"players": ["Ali", "Veli"], "items": ["minecraft:diamond", "minecraft:stone", "minecraft:diorite"], "edition": edition})
    h = r["hint"]
    return [r["items"], h and [h[0], [h[0][a:b] for a, b in h[1]]]]


def collect():
    return {"suggest": [[e, t, one(t, e)] for e in ("java", "bedrock") for t in INPUTS]}


# ------------------------------------------------------------------ içerik editörü
import base64, io, json, os, shutil, tempfile, zipfile  # noqa: E402
from core import bedrock_addon, content as C, spymods, spymods_rp, voxel  # noqa: E402

PX = spymods_rp.png(16, 16, [[(x * 15, y * 15, 90, 255) for x in range(16)] for y in range(16)])
STRIP = spymods_rp.png(96, 16, [[(x, y * 9, x // 16 * 40, 0 if x // 16 == 2 or (x // 16 == 3 and y > 7) else 255) for x in range(96)] for y in range(16)])
VOX = {"size": 16, "voxels": {**{f"{x},0,{z}": "#102030" for x in range(4) for z in range(3)}, "0,1,0": "#102030", "5,5,5": "#ff0000", "6,5,5": "#ff0000", "40,1,1": "#ffffff"}}
FILES = {"a.png": PX, "f.png": STRIP, "v.json": json.dumps(VOX).encode(), "s.ogg": b"OggS-ses"}
REC = {"enabled": True, "grid": ["", "stick", "", "", "minecraft:diamond", "", "", "", ""], "count": 3}
ITEMS = [
    {"type": "tool", "id": "kilic", "name": "Ateş \"Kılıcı\"", "color": "red", "lore": "Bir\n\nİki", "base": "diamond_sword", "damage": 9.5, "speed": 1.2, "durability": 500,
     "mining": 3, "unbreakable": False, "glint": True, "enchants": [["fire_aspect", 2], ["sharpness", 300], ["", 1]], "texture": "a.png", "recipe": REC},
    {"type": "tool", "id": "kazma", "name": "Kazma", "base": "iron_pickaxe", "damage": 4, "speed": 1, "unbreakable": True, "texture": "a.png", "model": "voxel", "voxels": "v.json",
     "recipe": {"enabled": True, "grid": ["stone", "stone", "", "stone", "", "", "", "", ""], "count": 1}},
    {"type": "food", "id": "elma", "name": "Elma", "base": "apple", "nutrition": 6, "saturation": 3.5, "seconds": 0.8, "always_eat": True, "effects": [["speed", 10, 1], ["", 5, 0]],
     "texture": "a.png", "model": "cube", "faces": "f.png"},
    {"type": "food", "id": "ekmek", "name": "Ekmek", "base": "bread", "nutrition": 5, "saturation": 6, "seconds": 1.6, "always_eat": False, "effects": [], "texture": "a.png", "model": "cube"},
    {"type": "painting", "id": "tablo", "name": "Tablo", "width": 2, "height": 1, "author": "", "image": "a.png"},
    {"type": "disc", "id": "sarki", "name": "Şarkı", "artist": "Ayşe", "sound": "s.ogg", "length": 61.5, "comparator": 7, "base": "music_disc_cat", "rights_ok": True, "texture": "a.png"},
    {"type": "hud", "id": "kalp", "name": "Kalp", "sprite": "heart/full", "image": "a.png"},
    {"type": "block", "id": "lamba", "name": "Lamba", "hardness": 2.5, "light": 14, "texture": "a.png", "model": "cube", "faces": "f.png", "recipe": REC},
    {"type": "block", "id": "tas", "name": "Taş", "hardness": 1.5, "light": 0, "texture": "a.png", "model": "cube"},
]


def tree(root):
    out = {}
    for d, _, fs in os.walk(root):
        for f in fs:
            p = os.path.join(d, f)
            with open(p, "rb") as fh:
                out[os.path.relpath(p, root).replace(os.sep, "/")] = show(f, fh.read())
    return out


def show(name, data):
    if name.endswith((".json", ".mcmeta")):
        return json.loads(data)
    if name.endswith((".zip", ".mcpack")):
        with zipfile.ZipFile(io.BytesIO(data)) as z:
            return {n: show(n, z.read(n)) for n in z.namelist()}
    if name.endswith(".png"):
        w, h, rows = C._png_rgba(data)
        return [w, h, base64.b64encode(b"".join(rows)).decode()]
    return data.decode("utf-8", "replace")


def content():
    out = []
    for v in ("1.21", "1.21.3", "1.21.4", "26.4.1"):
        with tempfile.TemporaryDirectory() as d:
            os.makedirs(os.path.join(d, "world"))
            os.makedirs(os.path.join(d, "plugins", "Geyser-Spigot"))
            open(os.path.join(d, "plugins", "Geyser-Spigot", "config.yml"), "w").close()
            os.makedirs(C.content_dir(d))
            for n, b in FILES.items():
                with open(os.path.join(C.content_dir(d), n), "wb") as f:
                    f.write(b)
            items = [i for i in ITEMS if v != "1.21" or i["type"] != "food"]
            C.build(d, "world", v, items)
            shutil.rmtree(C.content_dir(d))
            out.append([v, items, tree(d), [C.give_command("Ali", i, v) for i in items if i["type"] not in ("hud", "block")]])
    return out


def addon():
    with tempfile.TemporaryDirectory() as d:
        with open(os.path.join(d, "server.properties"), "w") as f:
            f.write("level-name=Dunya\n")
        os.makedirs(os.path.join(d, "worlds", "Dunya"))
        os.makedirs(C.content_dir(d))
        for n, b in FILES.items():
            with open(os.path.join(C.content_dir(d), n), "wb") as f:
                f.write(b)
        bedrock_addon._uuid = lambda _s, k: "uuid-" + k
        n, skipped = bedrock_addon.build(d, ITEMS, C.content_dir(d))
        notes = bedrock_addon.face_notes(ITEMS, C.content_dir(d))
        shutil.rmtree(C.content_dir(d))
        return [n, skipped, notes, tree(d)]


def mods():
    out = {}
    for m in spymods.MODS:
        if m["kind"] == "resource":
            out[m["id"]] = {k: show(k, v) for k, v in m["rp"]().items()}
            continue
        with tempfile.TemporaryDirectory() as d:
            os.makedirs(os.path.join(d, "w"))
            spymods.install(d, "w", "26.4", m["id"])
            out[m["id"]] = tree(os.path.join(d, "w", "datapacks", "spypaper_mod_" + m["id"]))
    return {"files": out, "list": [[m["id"], m["name"], m["desc"], m.get("warn", ""), m["kind"] == "resource", list(m.get("on_remove") or [])] for m in spymods.MODS]}


_suggest = collect


def collect():
    return {**_suggest(), "content": {"files": {k: base64.b64encode(v).decode() for k, v in FILES.items()}, "build": content(), "addon": addon(), "all": ITEMS}, "spymods": mods()}
