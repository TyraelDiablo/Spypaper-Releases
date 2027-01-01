"""Hazır harita taslakları (Skyblock, PvP arenaları...).

Haritalar Spypaper'ın içinde değil, Spypaper-Releases deposunun "haritalar" dalında durur (exe küçük kalır;
raw.githubusercontent.com üzerinden indirilir):
  maps.json            harita listesi (aşağıdaki biçim)
  <id>.zip             dünya klasörü (içinde level.dat)
  <id>.png / .jpg      kart görseli
Yeni harita eklemek için Spypaper'ı güncellemek gerekmez: zip ve görseli yükleyip maps.json'a bir kayıt eklemek yeter.

maps.json:
{"maps": [{"id": "skyblock", "category": "skyblock", "mc": "26.3",
           "name": {"tr": "...", "en": "..."}, "desc": {"tr": "...", "en": "..."},
           "zip": "skyblock.zip", "sha256": "...", "size": 123, "image": "skyblock.png",
           "properties": {"gamemode": "adventure", ...}}]}
Harita içindeki yazıların çevirileri zip'te, level.dat'ın yanındaki spypaper_texts.json'da durur (bkz. core.maptext).
Dosya adları maps.json'un bulunduğu adrese göre çözülür.
"""
import hashlib
import os
import random
import re
import shutil
import tempfile
import urllib.parse
import urllib.request
import zipfile
from datetime import datetime

from .config import N_, get_base_dir
from . import updater

BASE = "https://raw.githubusercontent.com/TyraelDiablo/Spypaper-Releases/haritalar/"
MANIFEST = BASE + "maps.json"
LEVEL_TYPES = [("minecraft:normal", N_("Normal")), ("minecraft:flat", N_("Düz")),
               ("minecraft:large_biomes", N_("Geniş biyomlar")), ("minecraft:amplified", N_("Büyütülmüş (Amplified)"))]
# taslak haritanın değiştirebileceği server.properties anahtarları (başka hiçbir şeye dokunulmaz)
ALLOWED_PROPS = {"gamemode", "force-gamemode", "difficulty", "pvp", "spawn-protection", "allow-nether", "generate-structures",
                 "spawn-monsters", "allow-flight", "level-type", "max-players"}
MAX_ZIP = 300 * 1024 * 1024          # bayt; açılmış dünya için üst sınır


class MapError(Exception):
    def __init__(self, template, **kw):
        super().__init__(template.format(**kw) if kw else template)
        self.template, self.kw = template, kw


def random_seed():
    return str(random.randint(-(2 ** 63), 2 ** 63 - 1))


def cache_dir():
    d = os.path.join(get_base_dir(), "cache", "maps")
    os.makedirs(d, exist_ok=True)
    return d


def _url(name, base=BASE):
    return name if re.match(r"^https?://", name or "") else urllib.parse.urljoin(base, name or "")


def text(field, lang):
    """{'tr': .., 'en': ..} -> panel dilindeki metin (yoksa İngilizce, o da yoksa Türkçe)."""
    if isinstance(field, str):
        return field
    field = field or {}
    lang = (lang or "").lower()
    return field.get(lang) or field.get(lang.split("_")[0]) or field.get("en") or field.get("tr") or ""


def _valid(m):
    return (isinstance(m, dict) and re.fullmatch(r"[a-z0-9_\-]{1,40}", str(m.get("id", "")))
            and m.get("zip") and re.fullmatch(r"[0-9a-fA-F]{64}", str(m.get("sha256", ""))))


def fetch_manifest(contact="", url=MANIFEST):
    data = updater._get_json(url, contact)
    maps = [m for m in (data.get("maps") or []) if _valid(m)]
    for m in maps:
        m["_base"] = url.rsplit("/", 1)[0] + "/"
    return maps


def image_path(m, contact=""):
    """Kart görselini önbelleğe indirir; yolunu ya da None döndürür."""
    img = m.get("image")
    if not img:
        return None
    ext = os.path.splitext(urllib.parse.urlparse(img).path)[1].lower()
    if ext not in (".png", ".jpg", ".jpeg", ".webp"):
        return None
    p = os.path.join(cache_dir(), f"{m['id']}-{hashlib.sha1(img.encode()).hexdigest()[:8]}{ext}")
    if os.path.exists(p):
        return p
    try:
        req = urllib.request.Request(_url(img, m.get("_base", BASE)),
                                     headers={"User-Agent": updater.user_agent(contact)})
        with urllib.request.urlopen(req, timeout=30) as r:
            data = r.read(8 * 1024 * 1024 + 1)
        if len(data) > 8 * 1024 * 1024:
            return None
        with open(p + ".part", "wb") as f:
            f.write(data)
        os.replace(p + ".part", p)
        return p
    except Exception:
        return None


def _vkey(v):
    return tuple(int(x) for x in re.findall(r"\d+", v or "")[:3]) or (0,)


def compatible(m, server_version):
    """Harita, sunucu sürümünde açılabilir mi? (eski dünya yeni sürümde açılır; tersi olmaz)"""
    return not server_version or not m.get("mc") or _vkey(server_version) >= _vkey(m["mc"])


def download(m, contact="", progress=None):
    """Zip'i indirir ve SHA-256 ile doğrular; geçici dosyanın yolunu döndürür."""
    fd, tmp = tempfile.mkstemp(prefix="spypaper_map_", suffix=".zip")
    os.close(fd)
    h = hashlib.sha256()
    try:
        req = urllib.request.Request(_url(m["zip"], m.get("_base", BASE)),
                                     headers={"User-Agent": updater.user_agent(contact)})
        with urllib.request.urlopen(req, timeout=60) as r, open(tmp, "wb") as f:
            total = int(r.headers.get("Content-Length") or m.get("size") or 0)
            got = 0
            while True:
                chunk = r.read(256 * 1024)
                if not chunk:
                    updater.whole(r, got)
                    break
                got += len(chunk)
                if got > MAX_ZIP:
                    raise MapError(N_("Harita dosyası çok büyük."))
                f.write(chunk)
                h.update(chunk)
                if progress:
                    progress(got, total)
    except MapError:
        os.remove(tmp)
        raise
    except Exception as e:
        os.remove(tmp)
        raise MapError(N_("Harita indirilemedi: {e}"), e=updater.net_reason(e))
    if h.hexdigest().lower() != m["sha256"].lower():
        os.remove(tmp)
        raise MapError(N_("Harita doğrulanamadı (SHA-256 uyuşmuyor)."))
    return tmp


def extract_world(zip_path, dest):
    """Zip içindeki dünyayı (level.dat'ın bulunduğu klasör) dest klasörüne açar. dest var olmamalı."""
    if os.path.exists(dest):
        raise MapError(N_("Hedef klasör zaten var: {path}"), path=dest)
    with zipfile.ZipFile(zip_path) as z:
        names = [n for n in z.namelist() if not n.endswith("/")]
        if sum(i.file_size for i in z.infolist()) > MAX_ZIP:
            raise MapError(N_("Harita dosyası çok büyük."))
        roots = [n[:-len("level.dat")] for n in names if n == "level.dat" or n.endswith("/level.dat")]
        if not roots:
            raise MapError(N_("Zip içinde dünya bulunamadı (level.dat yok)."))
        root = min(roots, key=len)
        tmpdir = dest + ".part"
        if os.path.exists(tmpdir):
            shutil.rmtree(tmpdir)
        os.makedirs(tmpdir)
        base = os.path.realpath(tmpdir)
        for n in names:
            if not n.startswith(root):
                continue
            rel = n[len(root):]
            if not rel or rel.startswith(("players/", "playerdata/")) or rel in ("session.lock",):
                continue
            out = os.path.realpath(os.path.join(tmpdir, *rel.split("/")))
            if not out.startswith(base + os.sep):            # zip-slip koruması
                raise MapError(N_("Zip dosyası geçersiz yol içeriyor."))
            os.makedirs(os.path.dirname(out), exist_ok=True)
            with z.open(n) as src, open(out, "wb") as f:
                shutil.copyfileobj(src, f)
        os.replace(tmpdir, dest)
    mirror_world_settings(dest)
    return dest


WORLD_FILES = ("world_gen_settings.dat", "game_rules.dat")


def mirror_world_settings(world):
    """26.x dünya ayar dosyaları: Vanilla/Fabric/Forge/NeoForge world/data/minecraft'ta, Paper ise
    world/dimensions/minecraft/overworld/data/minecraft'ta arar. Biri eksikse diğerinden kopyalanır; yoksa sunucu
    "Overworld settings missing" der ve rastgele seed'li varsayılan ayarlara geçer (boş haritada normal arazi üretir).
    Var olan dosyanın üzerine yazılmaz."""
    a = os.path.join(world, "data", "minecraft")
    b = os.path.join(world, "dimensions", "minecraft", "overworld", "data", "minecraft")
    if not os.path.isdir(os.path.join(world, "dimensions")):
        return
    for name in WORLD_FILES:
        pa, pb = os.path.join(a, name), os.path.join(b, name)
        for src, dst in ((pa, pb), (pb, pa)):
            if os.path.isfile(src) and not os.path.exists(dst):
                try:
                    os.makedirs(os.path.dirname(dst), exist_ok=True)
                    shutil.copy2(src, dst)
                except OSError:
                    pass


def apply_properties(props_path, overrides):
    """server.properties'te yalnızca izin verilen anahtarları değiştirir/ekler."""
    overrides = {k: str(v) for k, v in (overrides or {}).items() if k in ALLOWED_PROPS}
    if not overrides:
        return {}
    lines = []
    if os.path.exists(props_path):
        with open(props_path, encoding="utf-8") as f:
            lines = f.read().splitlines()
    done = set()
    for i, ln in enumerate(lines):
        k = ln.split("=", 1)[0].strip()
        if k in overrides and not ln.lstrip().startswith("#"):
            lines[i] = f"{k}={overrides[k]}"
            done.add(k)
    lines += [f"{k}={v}" for k, v in overrides.items() if k not in done]
    with open(props_path, "w", encoding="utf-8") as f:
        f.write("\n".join(lines) + "\n")
    return overrides


def install(m, server_path, level="world", contact="", progress=None, replace=False):
    """Haritayı sunucuya kurar. replace=True: mevcut dünya (Bukkit/Paper'daki <level>_nether ve <level>_the_end dahil)
    önce "-yedek-<tarih>" ekiyle yeniden adlandırılır. (yedeklenen_klasörler, uygulanan_ayarlar)"""
    if not level or os.path.isabs(level) or ".." in level.replace("\\", "/").split("/"):
        raise MapError(N_("level-name geçersiz: {name}"), name=level)
    dest = os.path.join(server_path, level)
    if os.path.exists(dest) and not replace:
        raise MapError(N_("Hedef klasör zaten var: {path}"), path=dest)
    src = m.get("_import")                                 # kullanıcının kendi zip'i ya da klasörü
    if src:
        zip_path, is_tmp = (None if os.path.isdir(src) else src), False
    else:
        zip_path, is_tmp = download(m, contact, progress), True
    moved = []
    stamp = f"-yedek-{datetime.now():%Y%m%d-%H%M%S}"
    try:
        if replace:
            for d in (dest, dest + "_nether", dest + "_the_end"):
                if os.path.exists(d):
                    os.replace(d, d + stamp)
                    moved.append(d)
        try:
            if zip_path is None:
                _copy_world(src, dest)
            else:
                extract_world(zip_path, dest)
            if not src:
                from . import maptext
                maptext.apply(dest, m.get("_lang"))       # tabelalar ve mesajlar panel diline
        except Exception:
            if os.path.exists(dest + ".part"):
                shutil.rmtree(dest + ".part", ignore_errors=True)
            for d in moved:                                # açılamadı: eski dünyayı geri koy
                if not os.path.exists(d):
                    os.replace(d + stamp, d)
            moved = []
            raise
    finally:
        if is_tmp:
            os.remove(zip_path)
    applied = apply_properties(os.path.join(server_path, "server.properties"), m.get("properties"))
    return [os.path.basename(d) + stamp for d in moved], applied


# ------------------------------------------------------------------ kendi haritanı içe/dışa aktar
SKIP_EXPORT = {"session.lock", "players", "playerdata", "stats", "advancements", "level.dat_old"}


def level_info(world_dir):
    """level.dat'tan (ad, Minecraft sürümü). Okunamazsa klasör adı ve boş sürüm."""
    name, ver = os.path.basename(os.path.normpath(world_dir)), ""
    try:
        import gzip
        import nbtlib
        with gzip.open(os.path.join(world_dir, "level.dat")) as f:
            d = nbtlib.File.parse(f)
        d = d.get("Data", d.get("", {}).get("Data", {})) if hasattr(d, "get") else {}
        name = str(d.get("LevelName") or name)
        ver = str((d.get("Version") or {}).get("Name") or "")
    except Exception:
        pass
    return name, ver


def _find_world_in_dir(folder):
    if os.path.isfile(os.path.join(folder, "level.dat")):
        return folder
    for root, dirs, files in os.walk(folder):
        if "level.dat" in files:
            return root
        if root.count(os.sep) - folder.count(os.sep) >= 2:
            dirs[:] = []
    return None


def local_map(path):
    """Kullanıcının seçtiği zip ya da dünya klasörünü taslak kaydına çevirir (install ile kurulur)."""
    if os.path.isdir(path):
        world = _find_world_in_dir(path)
        if not world:
            raise MapError(N_("Klasörde dünya bulunamadı (level.dat yok)."))
        name, ver = level_info(world)
        return {"id": "import", "name": name, "desc": "", "mc": ver, "_import": world}
    if not zipfile.is_zipfile(path):
        raise MapError(N_("Zip dosyası ya da dünya klasörü seç."))
    with zipfile.ZipFile(path) as z:
        if not any(n == "level.dat" or n.endswith("/level.dat") for n in z.namelist()):
            raise MapError(N_("Zip içinde dünya bulunamadı (level.dat yok)."))
        ver, name = "", os.path.splitext(os.path.basename(path))[0]
        lvl = min((n for n in z.namelist() if n == "level.dat" or n.endswith("/level.dat")), key=len)
        try:
            tmpd = tempfile.mkdtemp(prefix="spypaper_lvl_")
            with open(os.path.join(tmpd, "level.dat"), "wb") as f:
                f.write(z.read(lvl))
            name, ver = level_info(tmpd)
            shutil.rmtree(tmpd, ignore_errors=True)
        except Exception:
            pass
    return {"id": "import", "name": name, "desc": "", "mc": ver, "_import": path}


def _copy_world(src, dest):
    def ignore(folder, names):
        return [n for n in names if n in SKIP_EXPORT] if os.path.abspath(folder) == os.path.abspath(src) else \
            [n for n in names if n == "session.lock"]
    tmp = dest + ".part"
    if os.path.exists(tmp):
        shutil.rmtree(tmp)
    shutil.copytree(src, tmp, ignore=ignore)
    os.replace(tmp, dest)


def _sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def export_world(server_path, level, out_zip, progress=None):
    """Sunucunun dünyasını paylaşılabilir taslak zip'ine çevirir: oyuncu verisi, istatistik ve ilerlemeler
    çıkarılır; Bukkit/Paper'ın ayrı <level>_nether/_the_end klasörleri tek dünyada DIM-1/DIM1 olarak birleşir.
    {"zip", "sha256", "size", "mc", "name"} döndürür (maps.json kaydı için)."""
    world = os.path.join(server_path, level)
    if not os.path.isfile(os.path.join(world, "level.dat")):
        raise MapError(N_("Dünya bulunamadı: {path}"), path=world)
    parts = [(world, "")]
    for suffix, dim in (("_nether", "DIM-1"), ("_the_end", "DIM1")):
        extra = os.path.join(server_path, level + suffix, dim)
        if os.path.isdir(extra) and not os.path.isdir(os.path.join(world, dim)):
            parts.append((extra, dim + "/"))
    files = []
    for base, prefix in parts:
        for root, dirs, names in os.walk(base):
            if root == base and not prefix:
                dirs[:] = [d for d in dirs if d not in SKIP_EXPORT]
            for n in names:
                if n in SKIP_EXPORT:
                    continue
                p = os.path.join(root, n)
                files.append((p, prefix + os.path.relpath(p, base).replace(os.sep, "/")))
    total = max(1, sum(os.path.getsize(p) for p, _ in files))
    top = re.sub(r"[^A-Za-z0-9 _\-]", "_", level) or "world"
    tmp = out_zip + ".part"
    done = 0
    with zipfile.ZipFile(tmp, "w", zipfile.ZIP_DEFLATED, compresslevel=6) as z:
        for p, arc in files:
            z.write(p, f"{top}/{arc}")
            done += os.path.getsize(p)
            if progress:
                progress(done, total)
    os.replace(tmp, out_zip)
    name, ver = level_info(world)
    return {"zip": os.path.basename(out_zip), "sha256": _sha256(out_zip), "size": os.path.getsize(out_zip),
            "mc": ver, "name": name}
