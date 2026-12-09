"""Mod uyumluluğu: sunucu yeni Minecraft sürümüne geçince, desteklemediğini açıkça bildiren modları devre dışı bırakır.

Fabric/Quilt (fabric.mod.json, quilt.mod.json) ve Forge/NeoForge (META-INF/mods.toml, neoforge.mods.toml) jar'larının
kendi bildirdiği "minecraft" bağımlılığı okunur. Fabric yükleyicisi uyumsuz bir mod görünce sunucuyu hiç açmaz;
bu yüzden sunucu başlamadan önce böyle modlar .jar.disabled yapılır. Panelin kapattığı modlar mods/ klasöründeki
.spypaper_autodisabled.json'a yazılır; sürüm yeniden uyumlu olunca (ör. mod güncellenince ya da sunucu eski sürüme
dönünce) yalnızca onlar kendiliğinden geri açılır. Kullanıcının elle kapattığı modlara dokunulmaz.
Sürüm aralığı okunamayan ya da belirtilmemiş modlar olduğu gibi bırakılır (emin olmadan kapatmaz).
"""
import json
import os
import re
import zipfile

RECORD = ".spypaper_autodisabled.json"


# ---------------------------------------------------------------- sürüm karşılaştırma
def _parse(v):
    """'26.4' / '1.21.11' / '26.4-rc.2' → ((26, 4, 0), ('rc', 2)) ; ön sürüm yoksa ()"""
    v = (v or "").strip().lstrip("v")
    core, _, pre = v.partition("-")
    nums = [int(x) for x in re.findall(r"\d+", core)[:3]]
    nums += [0] * (3 - len(nums))
    pre_parts = tuple(int(p) if p.isdigit() else p for p in re.split(r"[.\-]", pre) if p) if pre else ()
    return tuple(nums), pre_parts


def _cmp(a, b):
    (ca, pa), (cb, pb) = _parse(a), _parse(b)
    if ca != cb:
        return -1 if ca < cb else 1
    if pa == pb:
        return 0
    if not pa:          # kararlı sürüm, aynı numaralı ön sürümden büyüktür
        return 1
    if not pb:
        return -1
    for x, y in zip(pa, pb):
        if x == y:
            continue
        if isinstance(x, int) and isinstance(y, int):
            return -1 if x < y else 1
        return -1 if str(x) < str(y) else 1
    return -1 if len(pa) < len(pb) else (1 if len(pa) > len(pb) else 0)


def _bump(v, idx):
    nums = list(_parse(v)[0])
    nums[idx] += 1
    for i in range(idx + 1, 3):
        nums[i] = 0
    return ".".join(map(str, nums)) + "-"       # "-": bu sürümün en erken ön sürümünden de küçük olsun


# ---------------------------------------------------------------- Fabric / Quilt
def _fabric_pred(pred, mc):
    """Tek koşul (ör. '>=26.1', '~26.3', '1.21.x', '*'). True/False; anlaşılamazsa None."""
    pred = pred.strip()
    if pred in ("", "*"):
        return True
    m = re.match(r"^(>=|<=|>|<|=|~|\^)?\s*(.+)$", pred)
    op, ver = m.group(1) or "", m.group(2).strip()
    if "$" in ver or "{" in ver:
        return None
    if re.search(r"(^|\.)[xX*]($|\.)", ver):    # 1.21.x gibi joker
        fixed = [p for p in ver.split("-")[0].split(".") if p not in ("x", "X", "*")]
        if not all(p.isdigit() for p in fixed):
            return None
        return list(_parse(mc)[0][:len(fixed)]) == [int(p) for p in fixed]
    if not re.match(r"^\d", ver):
        return None
    c = _cmp(mc, ver)
    if op in ("", "="):
        return c == 0
    if op == ">=":
        return c >= 0
    if op == "<=":
        return c <= 0
    if op == ">":
        return c > 0
    if op == "<":
        return c < 0
    if op == "~":       # aynı ana.alt sürüm
        return c >= 0 and _cmp(mc, _bump(ver, 1)) < 0
    if op == "^":       # aynı ana sürüm
        return c >= 0 and _cmp(mc, _bump(ver, 0)) < 0
    return None


def fabric_supports(spec, mc):
    """spec: metin ya da metin listesi (liste = 'ya da'; metin içindeki boşlukla ayrılmış koşullar = 've')."""
    alts = spec if isinstance(spec, list) else [spec]
    unknown = False
    for alt in alts:
        if not isinstance(alt, str):
            return None
        results = [_fabric_pred(p, mc) for p in alt.split()] or [True]
        if all(r is True for r in results):
            return True
        if any(r is None for r in results) and not any(r is False for r in results):
            unknown = True
    return None if unknown else False


# ---------------------------------------------------------------- Forge / NeoForge (Maven aralığı)
def maven_supports(rng, mc):
    """'[26.3,26.4)', '[26.3,)', '[26.3]', '[1.20,1.21),[26.1,)'. Köşeli parantezsiz tek sürüm Maven'da yalnızca
    öneridir (her sürüme uyar); belirsiz sayılır."""
    rng = (rng or "").strip()
    if not rng or "$" in rng or "{" in rng:
        return None
    if rng[0] not in "[(":
        return None
    segs = re.findall(r"([\[(])([^\])]*)([\])])", rng)
    if not segs:
        return None
    for lo_b, inside, hi_b in segs:
        if "," not in inside:                   # [26.3] = tam olarak bu sürüm
            if inside.strip() and _cmp(mc, inside.strip()) == 0:
                return True
            continue
        lo, hi = (x.strip() for x in inside.split(",", 1))
        ok = True
        if lo:
            c = _cmp(mc, lo)
            ok = c > 0 or (c == 0 and lo_b == "[")
        if ok and hi:
            c = _cmp(mc, hi)
            ok = c < 0 or (c == 0 and hi_b == "]")
        if ok:
            return True
    return False


def _toml_minecraft_ranges(text):
    """mods.toml içindeki modId="minecraft" bağımlılıklarının zorunlu olanlarının versionRange'leri."""
    deps = []
    try:
        import tomllib
        data = tomllib.loads(text)
        for _mod, lst in (data.get("dependencies") or {}).items():
            for d in lst if isinstance(lst, list) else []:
                if str(d.get("modId", "")).lower() != "minecraft":
                    continue
                if d.get("mandatory") is False or str(d.get("type", "required")).lower() not in ("required", ""):
                    continue
                deps.append(str(d.get("versionRange", "")))
        return deps
    except Exception:
        pass
    # bozuk TOML: blok blok kaba okuma
    for block in re.split(r"\[\[\s*dependencies\.", text)[1:]:
        if not re.search(r'modId\s*=\s*"minecraft"', block):
            continue
        if re.search(r"mandatory\s*=\s*false", block) or re.search(r'type\s*=\s*"(optional|incompatible|discouraged)"', block):
            continue
        m = re.search(r'versionRange\s*=\s*"([^"]*)"', block)
        if m:
            deps.append(m.group(1))
    return deps


# ---------------------------------------------------------------- jar okuma
def requirement(jar_path):
    """(tür, aralık) ya da None. tür: 'fabric' | 'maven'."""
    try:
        with zipfile.ZipFile(jar_path) as z:
            names = set(z.namelist())
            for meta in ("fabric.mod.json", "quilt.mod.json"):
                if meta in names:
                    data = json.loads(z.read(meta).decode("utf-8", "replace"), strict=False)
                    if meta == "quilt.mod.json":
                        ql = data.get("quilt_loader") or {}
                        for d in ql.get("depends") or []:
                            if isinstance(d, dict) and d.get("id") == "minecraft":
                                v = d.get("versions")
                                return ("fabric", v) if v else None
                        continue
                    dep = (data.get("depends") or {}).get("minecraft")
                    return ("fabric", dep) if dep else None
            for meta in ("META-INF/neoforge.mods.toml", "META-INF/mods.toml"):
                if meta in names:
                    ranges = _toml_minecraft_ranges(z.read(meta).decode("utf-8", "replace"))
                    return ("maven", ranges[0]) if ranges else None
    except (OSError, zipfile.BadZipFile, ValueError, KeyError):
        return None
    return None


def supports(jar_path, mc):
    """True / False / None (bilinmiyor)."""
    req = requirement(jar_path)
    if not req or not mc:
        return None
    kind, spec = req
    try:
        return fabric_supports(spec, mc) if kind == "fabric" else maven_supports(spec, mc)
    except Exception:
        return None


def describe(jar_path):
    req = requirement(jar_path)
    if not req:
        return ""
    spec = req[1]
    return " || ".join(spec) if isinstance(spec, list) else str(spec)


# ---------------------------------------------------------------- klasör işlemi
def _load(folder):
    try:
        with open(os.path.join(folder, RECORD), encoding="utf-8") as f:
            d = json.load(f)
            return d if isinstance(d, dict) else {}
    except (OSError, ValueError):
        return {}


def _save(folder, d):
    p = os.path.join(folder, RECORD)
    if not d:
        try:
            os.remove(p)
        except OSError:
            pass
        return
    with open(p, "w", encoding="utf-8") as f:
        json.dump(d, f, ensure_ascii=False, indent=1)


def auto_disabled(folder):
    """Panelin otomatik kapattığı modlar: {dosya_adı(.jar): {'mc', 'range'}}."""
    return _load(folder)


def check(folder, mc):
    """Uyumsuzları kapatır, panelin kapatıp yeniden uyumlu olanları açar. (kapatılanlar, açılanlar) döner;
    her öğe (jar_adı, bildirdiği_aralık)."""
    if not mc or not os.path.isdir(folder):
        return [], []
    rec = _load(folder)
    off, on = [], []
    for f in sorted(os.listdir(folder), key=str.lower):
        p = os.path.join(folder, f)
        low = f.lower()
        if low.endswith(".jar"):
            if f in rec:                              # panel kapatmıştı, kullanıcı elle geri açtı: bu sürümde dokunma
                rec[f]["kept"] = mc
                continue
            if supports(p, mc) is False:
                try:
                    os.replace(p, p + ".disabled")
                except OSError:
                    continue
                rng = describe(p + ".disabled")
                rec[f] = {"mc": mc, "range": rng}
                off.append((f, rng))
        elif low.endswith(".jar.disabled"):
            name = f[:-len(".disabled")]
            if name not in rec:
                continue                               # kullanıcı elle kapatmış: dokunma
            if supports(p, mc) is True and not os.path.exists(os.path.join(folder, name)):
                try:
                    os.replace(p, os.path.join(folder, name))
                except OSError:
                    continue
                rec.pop(name, None)
                on.append((name, describe(os.path.join(folder, name))))
    # silinen modların ve sürüm değişince artık geçersiz "elle açıldı" kayıtlarının temizliği
    for name in list(rec):
        jar, dis = os.path.join(folder, name), os.path.join(folder, name + ".disabled")
        if not os.path.exists(jar) and not os.path.exists(dis):
            rec.pop(name, None)
        elif os.path.exists(jar) and rec[name].get("kept") != mc:
            rec.pop(name, None)
    _save(folder, rec)
    return off, on
