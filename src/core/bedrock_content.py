"""İçerik Editörü -> Geyser: Bedrock oyuncuları da özel eşyaları (doku) ve müzik disklerini (ses) görsün.

Java kaynak paketi Bedrock istemcisine gitmez. Geyser kurulu sunucularda burada ayrıca üretilir:
  <geyser>/packs/spypaper_content.mcpack     Bedrock kaynak paketi (dokular + sesler); Geyser bağlanan Bedrock
                                             oyuncularına kendisi gönderir.
  <geyser>/custom_mappings/spypaper.json     Geyser özel eşya eşlemesi (format_version 2): Java'daki
                                             minecraft:item_model = spypaper:<id> olan eşya Bedrock'ta kendi eşyası olur.
Tablolar Bedrock'a taşınamaz (Geyser özel tablo desteklemiyor). HUD de Bedrock'ta farklı çalıştığı için atlanır.
Geyser ayarları ancak sunucu yeniden başlayınca okunur.
"""
import io
import json
import os
import time
import uuid
import zipfile

from .geyser import PLATFORMS

PACK = "spypaper_content.mcpack"
MAPPING = "spypaper.json"


def geyser_dirs(server_path):
    """Kurulu Geyser'ların ayar klasörleri (config.yml'si olanlar)."""
    out = []
    for p in PLATFORMS.values():
        d = os.path.join(server_path, p[3])
        if os.path.isfile(os.path.join(d, "config.yml")) and d not in out:
            out.append(d)
    return out


def _uuid(server_path, kind):
    return str(uuid.uuid5(uuid.NAMESPACE_URL, f"spypaper:{os.path.abspath(server_path)}:{kind}"))


def _png_bytes(data):
    if isinstance(data, (bytes, bytearray)):
        return bytes(data)
    with open(data, "rb") as f:
        return f.read()


def bedrock_items(items):
    return [c for c in items if c.get("id") and c.get("type") in ("tool", "food", "disc")]


def mapping(items, base_item, name_of):
    """Geyser custom_mappings (format_version 2). base_item(c) Java taban eşyası, name_of(c) görünen ad."""
    out = {}
    for c in items:
        if not c.get("texture"):   # eşleme Java'daki item_model'e bakar; dokusuz eşyada o yok
            continue
        i = c["id"]
        entry = {"type": "definition", "model": f"spypaper:{i}", "bedrock_identifier": f"spypaper:{i}",
                 "display_name": name_of(c),
                 "bedrock_options": {"icon": f"spypaper_{i}", "allow_offhand": True,
                                     "display_handheld": c["type"] == "tool"}}
        out.setdefault(base_item(c), []).append(entry)
    return {"format_version": 2, "items": out}


def pack(server_path, items, src):
    """Bedrock kaynak paketi (bayt). Dokular textures/spypaper/, sesler sounds/spypaper/."""
    files, textures, sounds = {}, {}, {}
    for c in items:
        i = c["id"]
        if c.get("texture"):
            files[f"textures/spypaper/{i}.png"] = _png_bytes(os.path.join(src, c["texture"]))
            textures[f"spypaper_{i}"] = {"textures": f"textures/spypaper/{i}"}
        if c["type"] == "disc" and c.get("sound"):
            files[f"sounds/spypaper/{i}.ogg"] = _png_bytes(os.path.join(src, c["sound"]))
            d = {"category": "record", "sounds": [{"name": f"sounds/spypaper/{i}", "stream": True, "volume": 1.0}]}
            # Geyser Java ses adını olduğu gibi ya da ad alanı olmadan gönderebilir: ikisi de tanımlanır.
            sounds[f"spypaper:music_disc.{i}"] = d
            sounds[f"music_disc.{i}"] = d
            sounds[f"spypaper.music_disc.{i}"] = d
    if not files:
        return None
    # Her üretimde yeni sürüm: istemci eski önbelleği kullanmasın. Bedrock sürüm parçaları 16 bit (en çok 65535);
    # daha büyük sayı istemcide "Bir hata oluştu" ile bağlantıyı koparır. Dakika sayısı iki parçaya bölünür.
    mins = int(time.time()) // 60
    ver = [1, mins // 10000 % 65536, mins % 10000]
    manifest = {"format_version": 2,
                "header": {"name": "Spypaper", "description": "Spypaper content", "uuid": _uuid(server_path, "header"),
                           "version": ver, "min_engine_version": [1, 21, 0]},
                "modules": [{"type": "resources", "uuid": _uuid(server_path, "module"), "version": ver}]}
    files["manifest.json"] = json.dumps(manifest, indent=2).encode()
    if textures:
        files["textures/item_texture.json"] = json.dumps(
            {"resource_pack_name": "spypaper", "texture_name": "atlas.items", "texture_data": textures}, indent=2).encode()
    if sounds:
        files["sounds/sound_definitions.json"] = json.dumps(
            {"format_version": "1.14.0", "sound_definitions": sounds}, indent=2).encode()
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", zipfile.ZIP_DEFLATED) as z:
        for arc, data in sorted(files.items()):
            z.writestr(arc, data)
    return buf.getvalue()


def build(server_path, items, src, base_item, name_of):
    """Geyser varsa Bedrock paketini ve eşlemeyi yazar, yoksa eskilerini siler. Yazılan klasörlerin listesi."""
    dirs = geyser_dirs(server_path)
    items = bedrock_items(items)
    data = pack(server_path, items, src) if items else None
    m = mapping(items, base_item, name_of) if items else None
    done = []
    for d in dirs:
        pk = os.path.join(d, "packs", PACK)
        mp = os.path.join(d, "custom_mappings", MAPPING)
        if data:
            os.makedirs(os.path.dirname(pk), exist_ok=True)
            with open(pk + ".tmp", "wb") as f:
                f.write(data)
            os.replace(pk + ".tmp", pk)
        elif os.path.exists(pk):
            os.remove(pk)
        if m and m["items"]:
            os.makedirs(os.path.dirname(mp), exist_ok=True)
            with open(mp, "w", encoding="utf-8") as f:
                json.dump(m, f, indent=2, ensure_ascii=False)
        elif os.path.exists(mp):
            os.remove(mp)
        done.append(d)
    return done
