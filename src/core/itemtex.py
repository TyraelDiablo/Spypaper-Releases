"""Oyundan Al: kullanıcının kendi Minecraft Java kurulumundan eşya dokusu okuma.

Spypaper oyunun dosyalarını içermez ve dağıtmaz; dokular yalnızca kullanıcının bilgisayarındaki istemci jar'ından,
o anda okunur. Minecraft Java kurulu olmayan biri orijinal dokuları kullanamaz.
"""
import glob
import os
import re
import zipfile

ITEM_DIR = "assets/minecraft/textures/item/"
KIND_PATTERNS = {
    "disc": r"^music_disc_",
    "tool": r"(_sword|_pickaxe|_axe|_shovel|_hoe|^bow|^crossbow|^trident|^mace|^stick|^blaze_rod|^shears|^fishing_rod)",
    "food": r"(apple|bread|beef|porkchop|chicken|mutton|rabbit|cod|salmon|cookie|melon_slice|carrot|potato|beetroot|"
            r"pie|stew|soup|berries|honey_bottle|cake|kelp|chorus_fruit)",
}


def _vkey(path):
    v = os.path.basename(os.path.dirname(path))
    nums = [int(x) for x in re.findall(r"\d+", v)[:4]]
    pre = bool(re.search(r"[a-z]", v.split(".")[-1])) or "-" in v
    return (nums, not pre)


def client_jars(env=None):
    """Bulunan istemci jar'ları, en yeni sürüm önce. Resmî başlatıcı ve Prism/MultiMC kökleri aranır."""
    env = env or os.environ
    appdata = env.get("APPDATA", "") or os.path.expanduser("~/.config")
    out = []
    for root in (os.path.join(appdata, ".minecraft"), os.path.expanduser("~/.minecraft"),
                 os.path.expanduser("~/Library/Application Support/minecraft")):
        for p in glob.glob(os.path.join(root, "versions", "*", "*.jar")):
            if os.path.splitext(os.path.basename(p))[0] == os.path.basename(os.path.dirname(p)):
                out.append(p)
    for root in (os.path.join(appdata, "PrismLauncher"), os.path.join(appdata, "MultiMC")):
        out += glob.glob(os.path.join(root, "libraries", "com", "mojang", "minecraft", "*", "minecraft-*-client.jar"))
    seen, res = set(), []
    for p in sorted(out, key=_vkey, reverse=True):
        if p not in seen and has_textures(p):
            seen.add(p)
            res.append(p)
    return res


def has_textures(jar):
    try:
        with zipfile.ZipFile(jar) as z:
            return any(n.startswith(ITEM_DIR) for n in z.namelist())
    except (OSError, zipfile.BadZipFile):
        return False


def label(jar):
    return os.path.basename(os.path.dirname(jar)) if "versions" in jar else os.path.basename(jar)


def item_textures(jar, kind=None):
    """[(ad, png_bytes)] — kind verilirse önce o türe uyanlar (disc: plaklar), sonra kalanlar."""
    with zipfile.ZipFile(jar) as z:
        names = sorted(n for n in z.namelist() if n.startswith(ITEM_DIR) and n.endswith(".png") and "/" not in n[len(ITEM_DIR):])
        pat = re.compile(KIND_PATTERNS[kind]) if kind in KIND_PATTERNS else None
        first = [n for n in names if pat and pat.search(n[len(ITEM_DIR):-4])]
        rest = [n for n in names if n not in first]
        return [(n[len(ITEM_DIR):-4], z.read(n)) for n in first + rest]
