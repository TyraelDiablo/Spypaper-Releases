"""GeyserMC + Floodgate: Bedrock oyuncularının Java sunucusuna bağlanması.

Kurulum resmi kaynaklardan yapılır: download.geysermc.org (Geyser tüm platformlar, Floodgate Spigot/Velocity)
ve Modrinth (Floodgate'in Fabric/NeoForge sürümü). Dosyalar Spypaper'a gömülmez.
"""
import glob
import json
import os
import re
import shutil
import urllib.request

from . import N_

API = "https://download.geysermc.org/v2/projects/{project}/versions/latest/builds/latest"
DL = API + "/downloads/{platform}"
BEDROCK_PORT = 19132

# yazılım -> (Geyser platformu, Floodgate kaynağı, eklenti/mod klasörü, Geyser ayar klasörü, Floodgate ayar klasörü)
PLATFORMS = {
    "paper":    ("spigot", "spigot", "plugins", "plugins/Geyser-Spigot", "plugins/floodgate"),
    "purpur":   ("spigot", "spigot", "plugins", "plugins/Geyser-Spigot", "plugins/floodgate"),
    "folia":    ("spigot", "spigot", "plugins", "plugins/Geyser-Spigot", "plugins/floodgate"),
    "velocity": ("velocity", "velocity", "plugins", "plugins/geyser", "plugins/floodgate"),
    "fabric":   ("fabric", "modrinth:fabric", "mods", "config/Geyser-Fabric", "config/floodgate"),
    "neoforge": ("neoforge", "modrinth:neoforge", "mods", "config/Geyser-NeoForge", "config/floodgate"),
}


class GeyserError(Exception):
    def __init__(self, msg, **kw):
        super().__init__(msg)
        self.msg, self.kw = msg, kw


def platform(software_key):
    return PLATFORMS.get(software_key)


def _find(folder, prefix):
    files = [f for f in glob.glob(os.path.join(folder, "*.jar")) if os.path.basename(f).lower().startswith(prefix)]
    return sorted(files)[-1] if files else None


def status(server_path, software_key):
    p = platform(software_key)
    if not p:
        return {"supported": False}
    folder = os.path.join(server_path, p[2])
    gconf = os.path.join(server_path, p[3], "config.yml")
    fconf = os.path.join(server_path, p[4], "config.yml")
    st = {"supported": True, "geyser": _find(folder, "geyser"), "floodgate": _find(folder, "floodgate"),
          "geyser_config": gconf if os.path.isfile(gconf) else None,
          "floodgate_config": fconf if os.path.isfile(fconf) else None,
          "key": os.path.join(server_path, p[4], "key.pem")}
    st["key_exists"] = os.path.isfile(st["key"])
    st.update(read_settings(server_path, software_key))
    return st


# ------------------------------------------------------------------ indirme
def _ua(contact):
    from .updater import user_agent
    return user_agent(contact)


def _latest(project, contact):
    req = urllib.request.Request(API.format(project=project), headers={"User-Agent": _ua(contact)})
    with urllib.request.urlopen(req, timeout=20) as r:
        return json.load(r)


def _download(url, dest, contact, progress=None, label=""):
    from .updater import whole
    tmp = dest + ".part"
    req = urllib.request.Request(url, headers={"User-Agent": _ua(contact)})
    with urllib.request.urlopen(req, timeout=60) as r, open(tmp, "wb") as out:
        total, done = int(r.headers.get("Content-Length") or 0), 0
        while True:
            chunk = r.read(65536)
            if not chunk:
                whole(r, done)
                break
            out.write(chunk)
            done += len(chunk)
            if progress:
                progress(label, done, total)
    os.replace(tmp, dest)


def install(server_path, software_key, mc_version="", contact="", progress=None):
    """Geyser ve Floodgate'i kurar ya da en yeni sürüme günceller. Kurulan dosya adlarını döner."""
    from .updater import net_reason
    p = platform(software_key)
    if not p:
        raise GeyserError(N_("Bu sunucu yazılımı Geyser'ı desteklemiyor."))
    folder = os.path.join(server_path, p[2])
    os.makedirs(folder, exist_ok=True)
    done = []
    try:
        for project, plat in (("geyser", p[0]), ("floodgate", p[1])):
            old = _find(folder, project)
            if plat.startswith("modrinth:"):
                from . import modrinth
                loader = plat.split(":", 1)[1]
                vs = modrinth.versions("floodgate", [loader], mc_version) or modrinth.versions("floodgate", [loader])
                if not vs:
                    raise GeyserError(N_("Modrinth'te bu sürüm için Floodgate bulunamadı."))
                f = vs[0]["file"]
                if old and os.path.basename(old) == f["name"]:
                    continue
                path = modrinth.download(f, folder, (lambda a, b: progress("floodgate", a, b)) if progress else None)
            else:
                info = _latest(project, contact)
                d = (info.get("downloads") or {}).get(plat)
                if not d:
                    raise GeyserError(N_("{project} için {platform} sürümü bulunamadı."), project=project, platform=plat)
                name = f"{project.capitalize()}-{plat.capitalize()}-{info.get('version', '')}-b{info.get('build', '')}.jar"
                path = os.path.join(folder, name)
                if old and os.path.basename(old) == name:
                    continue
                _download(DL.format(project=project, platform=plat), path, contact, progress, project)
            if old and os.path.abspath(old) != os.path.abspath(path):
                try:
                    os.remove(old)
                except OSError:
                    pass
            done.append(os.path.basename(path))
    except GeyserError:
        raise
    except Exception as e:
        raise GeyserError(N_("İndirme başarısız: {e}"), e=net_reason(e))
    return done


def uninstall(server_path, software_key):
    p = platform(software_key)
    folder = os.path.join(server_path, p[2])
    for prefix in ("geyser", "floodgate"):
        f = _find(folder, prefix)
        if f:
            os.remove(f)


# ------------------------------------------------------------------ ayarlar (girintiye bakan basit YAML düzenleyici)
# tırnak içindeki "#" yorum değildir
_VALUE = r"""\"(?:[^"\\]|\\.)*\"|'(?:[^']|'')*'|.*?"""


def _unquote(v):
    if len(v) > 1 and v[0] == v[-1] == "'":
        return v[1:-1].replace("''", "'")
    if len(v) > 1 and v[0] == v[-1] == '"':
        try:
            return json.loads(v)
        except ValueError:
            return v[1:-1]
    return v


def _quote(value, old):
    """Değeri dosyadaki tırnak biçimiyle yazar; düz yazılamayan ("a: b", "#", tırnak…) tırnağa alınır."""
    if isinstance(value, bool):
        return "true" if value else "false"
    value = str(value)
    if old[:1] == "'":
        return "'" + value.replace("'", "''") + "'"
    if old[:1] != '"' and re.match(r"^[A-Za-z0-9][A-Za-z0-9_./-]*$", value):
        return value
    return json.dumps(value, ensure_ascii=False)


def _yaml_get(text, path):
    lines = text.splitlines()
    want, depth, indent_stack = path.split("."), 0, [-1]
    for ln in lines:
        m = re.match(r"^(\s*)([A-Za-z0-9_-]+)\s*:\s*(" + _VALUE + r")(\s*#.*)?\s*$", ln)
        if not m or ln.lstrip().startswith("#"):
            continue
        ind = len(m.group(1))
        while depth and ind <= indent_stack[-1]:
            indent_stack.pop()
            depth -= 1
        if m.group(2) == want[depth]:
            if depth == len(want) - 1:
                return _unquote(m.group(3).strip())
            indent_stack.append(ind)
            depth += 1
    return None


def _yaml_set(text, path, value):
    lines = text.splitlines(keepends=True)
    want, depth, indent_stack = path.split("."), 0, [-1]
    for i, ln in enumerate(lines):
        m = re.match(r"^(\s*)([A-Za-z0-9_-]+)\s*:\s*(" + _VALUE + r")(\s*#.*)?(\r?\n)?$", ln)
        if not m or ln.lstrip().startswith("#"):
            continue
        ind = len(m.group(1))
        while depth and ind <= indent_stack[-1]:
            indent_stack.pop()
            depth -= 1
        if m.group(2) == want[depth]:
            if depth == len(want) - 1:
                if _unquote(m.group(3).strip()) == str(value):
                    return text, False
                lines[i] = f"{m.group(1)}{m.group(2)}: {_quote(value, m.group(3))}{m.group(4) or ''}{m.group(5) or ''}"
                return "".join(lines), True
            indent_stack.append(ind)
            depth += 1
    return text, False


def _first(text, paths):
    for p in paths:
        v = _yaml_get(text, p)
        if v is not None:
            return p, v
    return None, None


GEYSER_KEYS = {
    "port": ("bedrock.port",),
    "address": ("bedrock.address",),
    "auth": ("java.auth-type", "remote.auth-type"),
    "motd1": ("bedrock.motd1", "motd.primary-motd"),
    "motd2": ("bedrock.motd2", "motd.secondary-motd"),
    "locale": ("default-locale",),
    "transport": ("bedrock.transport",),          # Geyser 2.12+: raknet / nethernet / both
    "webrtc": ("bedrock.webrtc-port",),
}
# Spypaper dili -> Geyser'ın dil kodu (Geyser kendi konsol iletilerini bu dilde yazar)
LOCALES = {"tr": "tr_tr", "en": "en_us", "de": "de_de", "fr": "fr_fr", "es": "es_es", "pt_BR": "pt_br", "it": "it_it",
           "nl": "nl_nl", "pl": "pl_pl", "ru": "ru_ru", "uk": "uk_ua", "az": "az_az", "ja": "ja_jp", "ko": "ko_kr",
           "zh_CN": "zh_cn", "ar": "ar_sa"}
FLOODGATE_KEYS = {"prefix": ("username-prefix",), "spaces": ("replace-spaces",), "locale": ("default-locale",)}


def _read(path):
    try:
        with open(path, encoding="utf-8") as f:
            return f.read()
    except OSError:
        return ""


def read_settings(server_path, software_key):
    p = platform(software_key)
    out = {}
    g = _read(os.path.join(server_path, p[3], "config.yml"))
    for k, paths in GEYSER_KEYS.items():
        out[k] = _first(g, paths)[1]
    fl = _read(os.path.join(server_path, p[4], "config.yml"))
    for k, paths in FLOODGATE_KEYS.items():
        out[k] = _first(fl, paths)[1]
    return out


def write_settings(server_path, software_key, values):
    """values: {port, auth, motd1, motd2, prefix, spaces}. Dosyalar yoksa (henüz hiç açılmadıysa) False döner."""
    p = platform(software_key)
    changed = False
    for file, keys in ((os.path.join(server_path, p[3], "config.yml"), GEYSER_KEYS),
                       (os.path.join(server_path, p[4], "config.yml"), FLOODGATE_KEYS)):
        txt = _read(file)
        if not txt:
            continue
        new = txt
        for k, v in values.items():
            if k not in keys or v is None:
                continue
            path = _first(new, keys[k])[0]
            if path:
                new, _ = _yaml_set(new, path, v)
        if new != txt:
            with open(file + ".spypaper.tmp", "w", encoding="utf-8") as f:
                f.write(new)
            os.replace(file + ".spypaper.tmp", file)
            changed = True
    return changed


# ------------------------------------------------------------------ Velocity ağı: Floodgate anahtarını arka sunuculara kopyala
def share_key(proxy_path, backend_paths):
    """Velocity'deki Floodgate key.pem'i arka sunuculara kopyalar. Kopyalanan sunucu sayısını döner."""
    key = os.path.join(proxy_path, "plugins", "floodgate", "key.pem")
    if not os.path.isfile(key):
        raise GeyserError(N_("Velocity'de Floodgate anahtarı henüz yok; proxy'yi bir kez başlat."))
    n = 0
    for b in backend_paths:
        dest = os.path.join(b, "plugins", "floodgate")
        os.makedirs(dest, exist_ok=True)
        shutil.copy2(key, os.path.join(dest, "key.pem"))
        n += 1
    return n


def is_bedrock_name(name, prefix):
    return bool(prefix) and str(name).startswith(prefix)
