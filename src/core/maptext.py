"""Hazır haritaların içindeki yazıları (tabelalar, veri paketi mesajları) kurulum sırasında panel diline çevirir.

Çeviriler haritanın zip'inde, level.dat'ın yanındaki spypaper_texts.json'da durur; yeni harita eklemek için Spypaper'ı
güncellemek gerekmez:
  {"source": "tr", "texts": {"Kontrol noktası": {"en": "Checkpoint", "de": "...", ...}, "Bölüm #/#": {...}}}
Anahtardaki # sayı yerine geçer; $(ad) gibi komut değişkenleri çeviride de aynen bulunmalıdır, yoksa o çeviri atlanır."""
import json
import os
import re
import struct
import zlib

FILE = "spypaper_texts.json"
_STR = r'"((?:[^"\\]|\\.)*)"'
_CMD = re.compile(r'("?\btext"?\s*:\s*|\bset value )' + _STR)
_VAR = re.compile(r"\$\([A-Za-z0-9_]+\)")


class Table:
    def __init__(self, data, lang):
        self.map = {}
        lang = (lang or "").lower().replace("-", "_")
        texts = data.get("texts") if isinstance(data, dict) else None
        if not isinstance(texts, dict) or lang == str(data.get("source") or "").lower():
            return
        for src, tr in texts.items():
            if not isinstance(tr, dict):
                continue
            low = {str(k).lower(): v for k, v in tr.items()}
            v = low.get(lang) or low.get(lang.split("_")[0]) or low.get("en")
            if isinstance(v, str) and v and sorted(_VAR.findall(v)) == sorted(_VAR.findall(src)) \
                    and v.count("#") == src.count("#"):
                self.map[src] = v

    def get(self, s):
        """Çeviri ya da None. Önce aynen, sonra sayılar # sayılarak, sonra baştaki/sondaki boşluklar korunarak aranır."""
        if s in self.map:
            return self.map[s]
        nums = re.findall(r"\d+", s)
        if nums and "#" not in s:
            v = self.map.get(re.sub(r"\d+", "#", s))
            if v:
                it = iter(nums)
                return re.sub("#", lambda _m: next(it), v)
        core = s.strip()
        if core and core != s:
            v = self.get(core)
            if v:
                i = s.index(core)
                return s[:i] + v + s[i + len(core):]
        return None


def translate_function(text, tab):
    """.mcfunction içindeki "text":"..." ve 'set value "..."' metinleri."""
    def sub(m):
        try:
            v = tab.get(json.loads('"' + m.group(2) + '"'))
        except ValueError:
            return m.group(0)
        return m.group(1) + json.dumps(v, ensure_ascii=False) if v else m.group(0)
    return _CMD.sub(sub, text)


# ------------------------------------------------------------------ NBT: yalnızca metinler değişir, gerisi bayt bayt aynı
_FIX = {1: 1, 2: 2, 3: 4, 4: 8, 5: 4, 6: 8}


def _walk(b, o, tag, name, edits, tab):
    if tag in _FIX:
        return o + _FIX[tag]
    if tag == 8:
        n = struct.unpack_from(">H", b, o)[0]
        if name in ("text", "messages"):
            try:
                v = tab.get(b[o + 2:o + 2 + n].decode("utf-8"))
            except UnicodeDecodeError:
                v = None
            if v:
                edits.append((o, o + 2 + n, v.encode("utf-8")))
        return o + 2 + n
    if tag in (7, 11, 12):
        return o + 4 + struct.unpack_from(">i", b, o)[0] * {7: 1, 11: 4, 12: 8}[tag]
    if tag == 9:
        et, n = b[o], struct.unpack_from(">i", b, o + 1)[0]
        o += 5
        if et in _FIX:
            return o + _FIX[et] * max(0, n)
        for _ in range(n):
            o = _walk(b, o, et, name, edits, tab)
        return o
    if tag == 10:
        while True:
            t = b[o]
            o += 1
            if t == 0:
                return o
            n = struct.unpack_from(">H", b, o)[0]
            nm = b[o + 2:o + 2 + n].decode("utf-8", "replace")
            o = _walk(b, o + 2 + n, t, nm, edits, tab)
    raise ValueError(f"NBT {tag}")


def translate_nbt(b, tab):
    """Adsız/adlı kök bileşik; değişiklik yoksa None."""
    edits = []
    _walk(b, 3 + struct.unpack_from(">H", b, 1)[0], b[0], "", edits, tab)
    if not edits:
        return None
    out, last = [], 0
    for s, e, v in edits:
        out += [b[last:s], struct.pack(">H", len(v)), v]
        last = e
    return b"".join(out + [b[last:]])


def translate_region(data, tab):
    """Bölge dosyası (.mca); değişen parça yoksa None."""
    if len(data) < 8192:
        return None
    chunks, changed = {}, False
    for i in range(1024):
        o = int.from_bytes(data[i * 4:i * 4 + 3], "big") * 4096
        if not o:
            continue
        n = struct.unpack_from(">I", data, o)[0]
        raw = data[o:o + 4 + n]
        if raw[4] == 2:
            new = translate_nbt(zlib.decompress(raw[5:]), tab)
            if new is not None:
                body = zlib.compress(new)
                raw = struct.pack(">IB", len(body) + 1, 2) + body
                changed = True
        chunks[i] = raw
    if not changed:
        return None
    head, body, sector = bytearray(4096), [], 2
    for i, raw in chunks.items():
        n = -(-len(raw) // 4096)
        if n > 255:
            raise ValueError("chunk too large")
        head[i * 4:i * 4 + 4] = sector.to_bytes(3, "big") + bytes([n])
        body.append(raw.ljust(n * 4096, b"\0"))
        sector += n
    return bytes(head) + data[4096:8192] + b"".join(body)


def _write(path, data):
    with open(path + ".tmp", "wb") as f:
        f.write(data)
    os.replace(path + ".tmp", path)


def apply(world, lang):
    """Dünya klasörünü çevirir; değişen dosya sayısını döner. Bir dosya okunamazsa o dosya aynen kalır."""
    p = os.path.join(world, FILE)
    if not os.path.isfile(p):
        return 0
    try:
        with open(p, encoding="utf-8") as f:
            tab = Table(json.load(f), lang)
    except (OSError, ValueError):
        return 0
    finally:
        try:
            os.remove(p)
        except OSError:
            pass
    if not tab.map:
        return 0
    count = 0
    for root, _dirs, files in os.walk(world):
        for n in files:
            q = os.path.join(root, n)
            try:
                if n.endswith(".mcfunction"):
                    with open(q, encoding="utf-8", newline="") as f:
                        old = f.read()
                    new = translate_function(old, tab)
                    if new == old:
                        continue
                    new = new.encode("utf-8")
                elif n.endswith(".mca") and os.path.basename(root) in ("region", "entities"):
                    with open(q, "rb") as f:
                        new = translate_region(f.read(), tab)
                    if new is None:
                        continue
                else:
                    continue
                _write(q, new)
                count += 1
            except Exception as e:
                print(f"[maptext] {n}: {e}")
    return count
