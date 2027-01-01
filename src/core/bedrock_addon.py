"""İçerik Editörü -> Bedrock Dedicated Server: kendi eşyaların ve bloklarınla bir add-on.

Sunucu klasörüne iki paket yazılır ve dünyada açılır (worlds/<dünya>/world_*_packs.json):
  behavior_packs/spypaper_content   eşyalar (items/), bloklar (blocks/), tarifler (recipes/)
  resource_packs/spypaper_content   dokular (textures/spypaper/), item_texture.json, terrain_texture.json
Bedrock oyuncular sunucuya girerken kaynak paketini kendileri indirir. Paketler her üretimde yeni sürüm numarası
alır; istemci eski önbelleği kullanmaz. Değişiklik sunucu yeniden başlayınca gelir.

Desteklenenler: alet/silah (hasar, dayanıklılık, kazma hızı, parıltı), yiyecek (besin, doygunluk, yeme süresi),
blok (sertlik, ışık, altı yüz ya da tek doku), 3×3 tarif. Bedrock'un veri sürümünde özel sesli müzik diski,
özel tablo ve eşyaya hazır büyü/yiyince efekt yok; bunlar Java'ya özgü kalır.
"""
import json
import os
import shutil
import time
import uuid

from .config import N_

NAME = "spypaper_content"
BEDROCK_TYPES = ("tool", "food", "block")
FMT = "1.21.60"
FACES = ("up", "down", "north", "south", "east", "west")      # 3B düzenleyicideki yan yana yüz sırası


class AddonError(Exception):
    def __init__(self, template, **kw):
        self.template, self.kw = template, kw
        super().__init__(template.format(**kw) if kw else template)


def _uuid(server_path, kind):
    return str(uuid.uuid5(uuid.NAMESPACE_URL, f"spypaper-bedrock:{os.path.abspath(server_path)}:{kind}"))


def _version():
    mins = int(time.time()) // 60          # Bedrock sürüm parçaları 16 bit: dakika sayısı ikiye bölünür
    return [1, mins // 10000 % 65536, mins % 10000]


def _write(path, data):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    if isinstance(data, (dict, list)):
        data = json.dumps(data, indent=2, ensure_ascii=False)
    mode = "wb" if isinstance(data, bytes) else "w"
    with open(path, mode, **({} if mode == "wb" else {"encoding": "utf-8"})) as f:
        f.write(data)


def _mc(i):
    i = (i or "").strip()
    return i if ":" in i else f"minecraft:{i}"


def validate(c):
    if c.get("type") not in BEDROCK_TYPES:
        raise AddonError(N_("Bu içerik türü Bedrock'ta yok."))
    if not c.get("texture"):
        raise AddonError(N_("Bedrock'ta her eşya ve bloğun bir dokusu olmalı (Tasarla… ya da Doku Seç)."))


def item_json(c):
    i, t = c["id"], c["type"]
    comps = {"minecraft:icon": {"textures": {"default": f"spypaper_{i}"}},
             "minecraft:display_name": {"value": c["name"]}}
    if t == "tool":
        comps["minecraft:max_stack_size"] = 1
        comps["minecraft:hand_equipped"] = True
        comps["minecraft:damage"] = max(0, int(round(float(c.get("damage", 7)))))
        if not c.get("unbreakable") and int(c.get("durability", 0) or 0) > 0:
            comps["minecraft:durability"] = {"max_durability": int(c["durability"])}
        if c.get("glint"):
            comps["minecraft:glint"] = True
        comps["minecraft:enchantable"] = {"slot": "sword", "value": 10}
        if float(c.get("mining", 0) or 0) > 0:
            comps["minecraft:digger"] = {"use_efficiency": True, "destroy_speeds": [{
                "block": {"tags": "query.any_tag('stone', 'metal', 'wood', 'dirt', 'sand', 'gravel', 'plant', 'grass')"},
                "speed": max(1, int(round(float(c["mining"]) + 1)))}]}
        cat = "equipment"
    else:
        nut = int(c.get("nutrition", 4))
        sat = float(c.get("saturation", 2.4))
        comps["minecraft:food"] = {"nutrition": nut, "saturation_modifier": round(sat / (2 * nut), 3) if nut else 0,
                                   "can_always_eat": bool(c.get("always_eat"))}
        comps["minecraft:use_animation"] = "eat"
        comps["minecraft:use_modifiers"] = {"use_duration": float(c.get("seconds", 1.6)), "movement_modifier": 0.35}
        cat = "nature"
    return {"format_version": FMT, "minecraft:item": {
        "description": {"identifier": f"spypaper:{i}", "menu_category": {"category": cat}}, "components": comps}}


def block_json(c, per_face):
    i = c["id"]
    if per_face:
        mats = {"*": {"texture": f"spypaper_{i}_north", "render_method": "alpha_test"}}
        for f in FACES:
            mats[f] = {"texture": f"spypaper_{i}_{f}", "render_method": "alpha_test"}
    else:
        mats = {"*": {"texture": f"spypaper_{i}", "render_method": "alpha_test"}}
    comps = {"minecraft:display_name": c["name"],
             "minecraft:destructible_by_mining": {"seconds_to_destroy": max(0.0, float(c.get("hardness", 1.5)))},
             "minecraft:destructible_by_explosion": {"explosion_resistance": max(0.0, float(c.get("hardness", 1.5)) * 3)},
             "minecraft:geometry": "minecraft:geometry.full_block",      # 1.21.80+: material_instances ile birlikte şart
             "minecraft:material_instances": mats}
    light = int(c.get("light", 0) or 0)
    if light > 0:
        comps["minecraft:light_emission"] = min(15, light)
    return {"format_version": FMT, "minecraft:block": {
        "description": {"identifier": f"spypaper:{i}", "menu_category": {"category": "construction"}},
        "components": comps}}


def recipe_json(c):
    rec = c.get("recipe") or {}
    grid = (rec.get("grid") or [""] * 9)[:9]
    letters, key, rows = {}, {}, []
    for r in range(3):
        line = ""
        for col in range(3):
            g = grid[r * 3 + col]
            if not g:
                line += " "
                continue
            ch = letters.setdefault(g, "ABCDEFGHI"[len(letters)])
            key[ch] = {"item": _mc(g)}
            line += ch
        rows.append(line)
    while rows and not rows[-1].strip():          # boş satır/sütunları kırp (şekilli tarif her yerde çalışsın)
        rows.pop()
    while rows and not rows[0].strip():
        rows.pop(0)
    if rows:
        left = min(len(r) - len(r.lstrip()) for r in rows if r.strip())
        width = max(len(r.rstrip()) for r in rows)
        rows = [r[left:width].ljust(width - left) for r in rows]
    return {"format_version": "1.20.10", "minecraft:recipe_shaped": {
        "description": {"identifier": f"spypaper:{c['id']}_recipe"}, "tags": ["crafting_table"],
        "pattern": rows, "key": key, "result": {"item": f"spypaper:{c['id']}", "count": max(1, int(rec.get("count", 1)))}}}


def _face_fill(path):
    """Yüz şeridindeki her yüzün boyalı piksel sayısı: {yüz: 0..256}."""
    from .content import _png_rgba
    with open(path, "rb") as f:
        _w, _h, rows = _png_rgba(f.read())
    return {f: sum(1 for r in rows[:16] for x in range(n * 16, n * 16 + 16) if r[x * 4 + 3] > 0)
            for n, f in enumerate(FACES)}


def _faces(path, main):
    """Altı yüzlük yan yana PNG -> {yüz: png baytı}. Hiç boyanmamış yüz oyunda görünmez olurdu; ana doku konur."""
    from .content import _face_png
    fill = _face_fill(path)
    with open(main, "rb") as f:
        whole = f.read()
    return {f: (_face_png(path, n) if fill[f] else whole) for n, f in enumerate(FACES)}


def face_notes(items, src):
    """Bilgi: [(ad, hiç boyanmamış yüz sayısı, yarım boyalı yüz sayısı)] (yalnızca eksiği olan bloklar)."""
    out = []
    for c in items:
        p = os.path.join(src, c.get("faces") or "")
        if c.get("type") != "block" or not c.get("faces") or not os.path.isfile(p):
            continue
        fill = _face_fill(p).values()
        empty, part = sum(1 for x in fill if x == 0), sum(1 for x in fill if 0 < x < 256)
        if empty or part:
            out.append((c.get("name") or c["id"], empty, part))
    return out


def build(server_path, items, src):
    """Paketleri yazar ve dünyada açar. (eklenen içerik sayısı, atlananlar[ad])."""
    from . import bedrock_packs as BP
    items = [c for c in items if c.get("id")]
    ok, skipped = [], []
    for c in items:
        try:
            validate(c)
            ok.append(c)
        except AddonError:
            skipped.append(c.get("name") or c["id"])
    bp = os.path.join(server_path, "behavior_packs", NAME)
    rp = os.path.join(server_path, "resource_packs", NAME)
    for d in (bp, rp):
        if os.path.isdir(d):
            shutil.rmtree(d)
    packs = {"behavior": {"kind": "behavior", "uuid": _uuid(server_path, "bp")},
             "resource": {"kind": "resource", "uuid": _uuid(server_path, "rp")}}
    if not ok:                                         # içerik kalmadı: paketleri dünyadan da kaldır
        for p in packs.values():
            BP.set_enabled(server_path, p, False)
        return 0, skipped
    ver = _version()
    item_tex, terrain_tex = {}, {}
    for c in ok:
        i = c["id"]
        tex = os.path.join(src, c["texture"])
        if not os.path.isfile(tex):
            raise AddonError(N_("Dosya bulunamadı: {path}"), path=c["texture"])
        if c["type"] == "block":
            faces = c.get("faces") and os.path.isfile(os.path.join(src, c["faces"]))
            if faces:
                for f, data in _faces(os.path.join(src, c["faces"]), tex).items():
                    _write(os.path.join(rp, "textures", "spypaper", "blocks", f"{i}_{f}.png"), data)
                    terrain_tex[f"spypaper_{i}_{f}"] = {"textures": f"textures/spypaper/blocks/{i}_{f}"}
            else:
                shutil.copyfile(tex, _mk(os.path.join(rp, "textures", "spypaper", "blocks", f"{i}.png")))
                terrain_tex[f"spypaper_{i}"] = {"textures": f"textures/spypaper/blocks/{i}"}
            _write(os.path.join(bp, "blocks", f"{i}.json"), block_json(c, bool(faces)))
        else:
            shutil.copyfile(tex, _mk(os.path.join(rp, "textures", "spypaper", "items", f"{i}.png")))
            item_tex[f"spypaper_{i}"] = {"textures": f"textures/spypaper/items/{i}"}
            _write(os.path.join(bp, "items", f"{i}.json"), item_json(c))
        if (c.get("recipe") or {}).get("enabled") and any((c["recipe"].get("grid") or [])):
            _write(os.path.join(bp, "recipes", f"{i}.json"), recipe_json(c))
    if item_tex:
        _write(os.path.join(rp, "textures", "item_texture.json"),
               {"resource_pack_name": "spypaper", "texture_name": "atlas.items", "texture_data": item_tex})
    if terrain_tex:
        _write(os.path.join(rp, "textures", "terrain_texture.json"),
               {"resource_pack_name": "spypaper", "texture_name": "atlas.terrain", "padding": 8, "num_mip_levels": 4,
                "texture_data": terrain_tex})
    _write(os.path.join(rp, "manifest.json"), {"format_version": 2, "header": {
        "name": "Spypaper", "description": "Spypaper content (resources)", "uuid": packs["resource"]["uuid"],
        "version": ver, "min_engine_version": [1, 21, 60]},
        "modules": [{"type": "resources", "uuid": _uuid(server_path, "rp-mod"), "version": ver}]})
    _write(os.path.join(bp, "manifest.json"), {"format_version": 2, "header": {
        "name": "Spypaper", "description": "Spypaper content", "uuid": packs["behavior"]["uuid"],
        "version": ver, "min_engine_version": [1, 21, 60]},
        "modules": [{"type": "data", "uuid": _uuid(server_path, "bp-mod"), "version": ver}],
        "dependencies": [{"uuid": packs["resource"]["uuid"], "version": ver}]})
    for p in packs.values():
        p["version"] = ver
        BP.set_enabled(server_path, p, True)
    return len(ok), skipped


def _mk(path):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    return path


def give_command(player, c):
    return f"give {player} spypaper:{c['id']} 1"
