"""Bot izleme: çalışan sunucudaki bir botun canlı durumu.

Veriler RCON üzerinden vanilla `data get entity <ad> <yol>` komutlarıyla okunur. RCON yanıtları yalnızca soran
istemciye döner, konsolu ve latest.log'u doldurmaz. Spypaper RCON'u Java sunucularında zaten açar (attach.ensure_rcon).
Hem Spypaper bot motorunda (Paper/Purpur) hem Carpet'te (Fabric) çalışır: ikisi de gerçek ServerPlayer oluşturur.
"""
import re
import threading

from .attach import Rcon, rcon_settings

_conns = {}
_lock = threading.Lock()
NUM = r"(-?\d+(?:\.\d+)?(?:[eE]-?\d+)?)[dfbsL]?"


def _rcon(server_path):
    cfg = rcon_settings(server_path)
    if not cfg:
        return None
    with _lock:
        r = _conns.get(server_path)
        if r is None or (r.port, r.password) != cfg:
            r = Rcon("127.0.0.1", cfg[0], cfg[1], timeout=4)
            _conns[server_path] = r
        return r


def _value(reply):
    """'X has the following entity data: <değer>' -> '<değer>'; bulunamazsa None."""
    m = re.search(r"has the following entity data: (.*)$", reply or "", re.S)
    return m.group(1).strip() if m else None


def _get(r, name, path):
    return _value(r.command(f"data get entity {name} {path}"))


def _nums(s):
    return [float(x) for x in re.findall(NUM, s or "")]


def items(snbt):
    """Envanter SNBT'sinden [(slot, id, adet)]; 26.x (count:) ve eski (Count:) biçimleri."""
    out = []
    for m in re.finditer(r"\{[^{}]*?(?:\{[^{}]*\}[^{}]*?)*\}", snbt or ""):
        part = m.group(0)
        idm = re.search(r'\bid:\s*"([^"]+)"', part)
        if not idm:
            continue
        cm = re.search(r"\b[cC]ount:\s*(\d+)", part)
        sm = re.search(r"\bSlot:\s*(-?\d+)", part)
        out.append((int(sm.group(1)) if sm else None, idm.group(1), int(cm.group(1)) if cm else 1))
    return out


def status(server_path, name):
    """{"online", "pos", "dim", "health", "food", "xp", "hand", "inventory"} ya da {"online": False}.
    RCON yoksa {"error": "rcon"}."""
    r = _rcon(server_path)
    if r is None:
        return {"error": "rcon"}
    try:
        pos = _get(r, name, "Pos")
        if pos is None:
            return {"online": False}
        p = _nums(pos)
        st = {"online": True, "pos": tuple(p[:3]) if len(p) >= 3 else None}
        st["dim"] = (_get(r, name, "Dimension") or "").strip('"')
        st["health"] = (_nums(_get(r, name, "Health")) or [None])[0]
        st["food"] = (_nums(_get(r, name, "foodLevel")) or [None])[0]
        st["xp"] = (_nums(_get(r, name, "XpLevel")) or [None])[0]
        sel = (_nums(_get(r, name, "SelectedItemSlot")) or [0])[0]
        inv = items(_get(r, name, "Inventory") or "")
        st["inventory"] = inv
        st["hand"] = next(((i, c) for s, i, c in inv if s == int(sel)), None)
        if st["hand"] is None:                       # 1.21.5+: el eşyası equipment.mainhand'de olabilir
            hand = items(_get(r, name, "equipment.mainhand") or "")
            st["hand"] = (hand[0][1], hand[0][2]) if hand else None
        return st
    except (OSError, PermissionError, ConnectionError) as e:
        with _lock:
            _conns.pop(server_path, None)
        return {"error": str(e)}


def command(server_path, cmd):
    """RCON ile tek komut (bot kontrolü için); yanıtı döndürür."""
    r = _rcon(server_path)
    if r is None:
        raise ConnectionError("rcon")
    return r.command(cmd)


def map_url(port, dim, pos):
    """BlueMap'te botun konumuna giden adres (harita adı Spypaper'ın varsayılanlarıyla)."""
    world = {"minecraft:the_nether": "world_the_nether", "minecraft:the_end": "world_the_end"}.get(dim, "world")
    x, y, z = (int(round(v)) for v in pos)
    return f"http://localhost:{port}/#{world}:{x}:{y}:{z}:60:0:0.6:0:0:perspective"
