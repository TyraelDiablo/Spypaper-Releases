"""Bedrock: yapı yerleri dünya dosyasına yazılmaz. Sunucu açıkken her oyuncu için
`execute as <oyuncu> at @s run locate structure <tür>` sorulur; yalnızca oyuncunun yakınındaki
(yani büyük olasılıkla oluşmuş/keşfedilmiş) sonuçlar saklanır ve Bedrock haritasına işaret olarak yazılır."""
import json
import os
import re
import threading
import time

from . import structures

# grup -> Bedrock 'locate structure' adları (yalnızca Overworld; harita Overworld'ü çizer)
BE_IDS = {
    "village": ["village"], "outpost": ["pillager_outpost"], "mansion": ["mansion"], "stronghold": ["stronghold"],
    "ancient_city": ["ancient_city"], "trial": ["trial_chambers"], "monument": ["monument"], "temple": ["temple"],
    "ruins": ["ruins", "shipwreck", "buried_treasure", "trail_ruins"], "mineshaft": ["mineshaft"],
    "portal": ["ruined_portal"], "camp": ["abandoned_camp"],
}
NEAR = 192                      # bu kadar bloktan uzak sonuçlar alınmaz: keşfedilmemiş yerler ele verilmesin
RE_POS = re.compile(r"(-?\d+)\s*,\s*([^,]{1,8}?)\s*,\s*(-?\d+)")     # y: sayı, ~ ya da (y?)
RE_DIST = re.compile(r"\((\d+)\s*blocks?\s*away\)", re.I)
RE_FAIL = re.compile(r"(could not|unable to|no .*found|invalid|unknown|syntax error|not found)", re.I)


def _store(server_path):
    return os.path.join(server_path, ".spypaper", "bedrock_structures.json")


def load(server_path):
    try:
        d = json.load(open(_store(server_path), encoding="utf-8"))
        return d if isinstance(d, dict) else {}
    except Exception:
        return {}


def save(server_path, d):
    os.makedirs(os.path.dirname(_store(server_path)), exist_ok=True)
    json.dump(d, open(_store(server_path), "w", encoding="utf-8"), ensure_ascii=False)


class _Catcher:
    """Konsoldaki locate yanıtını yakalar ve gizler."""

    def __init__(self):
        self.ev = threading.Event()
        self.line = None
        self.active = False

    def __call__(self, line):
        if not self.active:
            return False
        msg = line.split("]", 1)[-1] if line.startswith("[") else line
        if (RE_POS.search(msg) and ("nearest" in msg.lower() or "block" in msg.lower())) or RE_FAIL.search(msg):
            self.line = msg
            self.ev.set()
            return True
        return False


def scan(server, server_path, players, groups, timeout=2.5):
    """Çevrimiçi oyuncuların çevresindeki yapıları sorar; kayıtlı listeye ekler. Bulunan yeni yapı sayısını döner."""
    found = load(server_path)
    before = len(found)
    cat = _Catcher()
    server.line_filters.append(cat)
    try:
        for p in players:
            who = f'"{p}"' if " " in p else p
            for g in groups:
                for sid in BE_IDS.get(g, []):
                    cat.ev.clear()
                    cat.line = None
                    cat.active = True
                    if not server.try_send(f"execute as {who} at @s run locate structure {sid}"):
                        return len(found) - before
                    cat.ev.wait(timeout)
                    cat.active = False
                    m = RE_POS.search(cat.line or "")
                    if not m or RE_FAIL.search(cat.line or ""):
                        continue
                    d = RE_DIST.search(cat.line)
                    if d and int(d.group(1)) > NEAR:
                        continue
                    x, y, z = int(m.group(1)), m.group(2), int(m.group(3))
                    y = int(y) if re.fullmatch(r"-?\d+", y.strip()) else 64
                    found[f"{sid}@{x},{z}"] = {"id": sid, "x": x, "y": y, "z": z, "t": int(time.time())}
                    time.sleep(0.1)
    finally:
        cat.active = False
        if cat in server.line_filters:
            server.line_filters.remove(cat)
    save(server_path, found)
    return len(found) - before


def group_of(sid):
    for g, ids in BE_IDS.items():
        if sid in ids:
            return g
    return "other"


def write(server_path, groups, tr=lambda s: s, set_label="Yapılar", enabled=True):
    """Bedrock haritasının (BlueMap CLI) Overworld ayarına işaretleri ve simgeleri yazar."""
    from .bedrock_map import base
    from .structure_icons import write_all
    cfg = os.path.join(base(server_path), "bluemap", "config")
    conf = os.path.join(cfg, "maps", "overworld.conf")
    if not os.path.isfile(conf):
        return 0
    if not enabled:
        structures.write_markers(conf, None)
        return 0
    web = structures._conf(os.path.join(cfg, "webapp.conf"), "webroot") or "web"
    web = web if os.path.isabs(web) else os.path.join(base(server_path), "bluemap", web)
    write_all(os.path.join(web, "assets", "spypaper"))
    items = [(v["id"], v["x"], v["y"], v["z"]) for v in load(server_path).values() if group_of(v["id"]) in groups]
    structures.write_markers(conf, items, tr, set_label, group=group_of)
    return len(items)
