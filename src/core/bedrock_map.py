"""Bedrock için harita: dünyanın kopyası Chunker (The Hive, MIT) ile Java biçimine çevrilir,
çevrilen dünyayı BlueMap CLI (MIT) çizer ve kendi web sunucusuyla gösterir.

Araçlar Spypaper'a gömülmez; ilk kullanımda GitHub'daki resmi sürümlerden indirilir.
Klasör düzeni (<sunucu>/.spypaper/bedrock_map/):
  tools/chunker-cli*.jar, tools/bluemap-*-cli.jar
  java_world/   Chunker çıktısı (her güncellemede yeniden üretilir)
  bluemap/      BlueMap CLI ayarları ve çizilmiş harita (web/)
"""
import glob
import json
import os
import re
import shutil
import subprocess
import tempfile
import threading
import time
import urllib.request

from . import N_

REPOS = {"chunker": ("HiveGamesOSS/Chunker", re.compile(r"^chunker-cli.*\.jar$", re.I)),
         "bluemap": ("BlueMap-Minecraft/BlueMap", re.compile(r"^bluemap-.*-cli\.jar$", re.I))}
JAVA_FORMAT = "JAVA_1_21"         # Chunker: en yeni 1.21.x Java biçimi
PORT = 8100
NO_WINDOW = 0x08000000 if os.name == "nt" else 0


class MapError(Exception):
    def __init__(self, msg, **kw):
        super().__init__(msg)
        self.msg, self.kw = msg, kw


def base(server_path):
    return os.path.join(server_path, ".spypaper", "bedrock_map")


def _tool(server_path, key):
    files = sorted(f for f in glob.glob(os.path.join(base(server_path), "tools", "*.jar"))
                   if REPOS[key][1].match(os.path.basename(f)))
    return files[-1] if files else None


def status(server_path):
    b = base(server_path)
    cfg = os.path.join(b, "bluemap", "config")
    st = {"chunker": _tool(server_path, "chunker"), "bluemap": _tool(server_path, "bluemap"),
          "accepted": None, "converted": None, "port": PORT}
    core = os.path.join(cfg, "core.conf")
    if os.path.isfile(core):
        m = re.search(r"^\s*accept-download\s*:\s*(true|false)", open(core, encoding="utf-8").read(), re.M)
        st["accepted"] = bool(m) and m.group(1) == "true"
    stamp = os.path.join(b, "last.json")
    if os.path.isfile(stamp):
        try:
            st["converted"] = json.load(open(stamp, encoding="utf-8")).get("time")
        except Exception:
            pass
    return st


# ------------------------------------------------------------------ araçlar
def _latest(key, contact=""):
    from .updater import user_agent
    repo, rx = REPOS[key]
    req = urllib.request.Request(f"https://api.github.com/repos/{repo}/releases/latest",
                                 headers={"User-Agent": user_agent(contact), "Accept": "application/vnd.github+json"})
    with urllib.request.urlopen(req, timeout=20) as r:
        rel = json.load(r)
    for a in rel.get("assets", []):
        if rx.match(a.get("name", "")):
            return {"name": a["name"], "url": a["browser_download_url"], "size": a.get("size", 0),
                    "tag": rel.get("tag_name", "")}
    raise MapError(N_("{repo} sürümünde uygun dosya bulunamadı."), repo=repo)


def install_tools(server_path, contact="", progress=None):
    """Eksik araçları indirir. progress(adım adı, alınan, toplam)."""
    from .updater import net_reason, user_agent, whole
    tdir = os.path.join(base(server_path), "tools")
    os.makedirs(tdir, exist_ok=True)
    for key in ("chunker", "bluemap"):
        if _tool(server_path, key):
            continue
        try:
            info = _latest(key, contact)
            tmp = os.path.join(tdir, info["name"] + ".part")
            req = urllib.request.Request(info["url"], headers={"User-Agent": user_agent(contact)})
            with urllib.request.urlopen(req, timeout=60) as r, open(tmp, "wb") as out:
                total, done = int(r.headers.get("Content-Length") or info["size"] or 0), 0
                while True:
                    chunk = r.read(65536)
                    if not chunk:
                        whole(r, done)
                        break
                    out.write(chunk)
                    done += len(chunk)
                    if progress:
                        progress(key, done, total)
            os.replace(tmp, os.path.join(tdir, info["name"]))
        except MapError:
            raise
        except Exception as e:
            raise MapError(N_("İndirme başarısız: {e}"), e=net_reason(e))


def java_path(min_major=21):
    from . import javamgr
    j = javamgr.best_for(min_major)
    return j["path"] if j else None


def _run(args, cwd, log=None, timeout=None):
    p = subprocess.Popen(args, cwd=cwd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
                         encoding="utf-8", errors="replace", creationflags=NO_WINDOW)
    lines = []
    for line in p.stdout:
        line = line.rstrip()
        lines.append(line)
        if log:
            log(line)
    p.wait(timeout=timeout)
    if p.returncode != 0:
        raise MapError(N_("{tool} hata verdi:\n{tail}"), tool=os.path.basename(args[2] if len(args) > 2 else args[0]),
                       tail="\n".join(lines[-8:]))
    return lines


# ------------------------------------------------------------------ BlueMap CLI ayarları
def _set(path, key, value):
    txt = open(path, encoding="utf-8").read() if os.path.isfile(path) else ""
    line = f"{key}: {value}"
    if re.search(rf"^\s*#?\s*{re.escape(key)}\s*:", txt, re.M):
        txt = re.sub(rf"^\s*#?\s*{re.escape(key)}\s*:.*$", lambda _m: line, txt, count=1, flags=re.M)
    else:
        txt = txt.rstrip("\n") + "\n" + line + "\n"
    open(path, "w", encoding="utf-8").write(txt)


def prepare_bluemap(server_path, java, accept=None, log=None):
    """Ayarlar yoksa BlueMap CLI'a ürettirir; harita dosyalarını çevrilmiş dünyaya yönlendirir."""
    b = os.path.join(base(server_path), "bluemap")
    cfg = os.path.join(b, "config")
    os.makedirs(b, exist_ok=True)
    if not os.path.isfile(os.path.join(cfg, "core.conf")):
        try:
            _run([java, "-jar", _tool(server_path, "bluemap"), "-c", cfg], b, log, timeout=300)
        except MapError:
            pass                   # ilk çalıştırma ayarları üretip "accept-download" uyarısıyla çıkar
    if not os.path.isfile(os.path.join(cfg, "core.conf")):
        raise MapError(N_("BlueMap ayarları oluşturulamadı."))
    if accept is not None:
        _set(os.path.join(cfg, "core.conf"), "accept-download", "true" if accept else "false")
    _set(os.path.join(cfg, "webserver.conf"), "port", str(PORT))
    world = os.path.join(base(server_path), "java_world").replace("\\", "/")
    for conf in glob.glob(os.path.join(cfg, "maps", "*.conf")):
        _set(conf, "world", json.dumps(world, ensure_ascii=False))
    return cfg


# ------------------------------------------------------------------ dönüştürme + çizim
_lock = threading.Lock()


def snapshot(server_path, server=None):
    """Dünyanın tutarlı kopyası (db + level.dat). Sunucu açıksa save hold / save resume."""
    from .bedrock import level_name
    from .bedrock_players import _db_copy
    src = os.path.join(server_path, "worlds", level_name(server_path))
    db = _db_copy(server_path, server)
    if not db:
        raise MapError(N_("Dünya bulunamadı."))
    snap = tempfile.mkdtemp(prefix="spypaper-bemap-")
    shutil.move(db, os.path.join(snap, "db"))
    for n in ("level.dat", "levelname.txt"):
        if os.path.isfile(os.path.join(src, n)):
            shutil.copy2(os.path.join(src, n), os.path.join(snap, n))
    return snap


def update(server_path, server=None, log=None, before_render=None):
    """Kopya al → Java'ya çevir → BlueMap ile çiz. Uzun sürebilir; iş parçacığında çağrılır."""
    if not _lock.acquire(blocking=False):
        return False
    try:
        java = java_path()
        if not java:
            raise MapError(N_("Harita için Java 21 veya üstü gerekiyor."))
        if not (_tool(server_path, "chunker") and _tool(server_path, "bluemap")):
            raise MapError(N_("Harita araçları kurulu değil."))
        b = base(server_path)
        snap = snapshot(server_path, server)
        out_new = os.path.join(b, "java_world.new")
        shutil.rmtree(out_new, ignore_errors=True)
        try:
            _run([java, "-Xmx2G", "-jar", _tool(server_path, "chunker"), "-i", snap, "-f", JAVA_FORMAT,
                  "-o", out_new], b, log)
        finally:
            shutil.rmtree(snap, ignore_errors=True)
        out = os.path.join(b, "java_world")
        shutil.rmtree(out, ignore_errors=True)
        os.replace(out_new, out)
        cfg = prepare_bluemap(server_path, java)
        if before_render:
            before_render()
        _run([java, "-jar", _tool(server_path, "bluemap"), "-c", cfg, "-r"], os.path.join(b, "bluemap"), log)
        json.dump({"time": time.time()}, open(os.path.join(b, "last.json"), "w", encoding="utf-8"))
        return True
    finally:
        _lock.release()


# ------------------------------------------------------------------ web sunucusu
class WebServer:
    """BlueMap CLI'ın web sunucusu: çizilmiş haritayı http://localhost:8100'de yayınlar."""

    def __init__(self):
        self.proc = None
        self.path = None

    def running(self):
        return self.proc is not None and self.proc.poll() is None

    def start(self, server_path):
        if self.running() and self.path == server_path:
            return
        self.stop()
        java = java_path()
        jar = _tool(server_path, "bluemap")
        cfg = os.path.join(base(server_path), "bluemap", "config")
        if not (java and jar and os.path.isfile(os.path.join(cfg, "core.conf"))):
            return
        self.proc = subprocess.Popen([java, "-jar", jar, "-c", cfg, "-w"], cwd=os.path.join(base(server_path), "bluemap"),
                                     stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, creationflags=NO_WINDOW)
        self.path = server_path

    def release_for(self, server_path):
        """Başka bir sunucu başlarken portu bırakır."""
        if self.running() and os.path.abspath(self.path or "") != os.path.abspath(server_path or ""):
            self.stop()

    def stop(self):
        if self.running():
            self.proc.terminate()
            try:
                self.proc.wait(5)
            except Exception:
                self.proc.kill()
        self.proc = None


web = WebServer()
import atexit                                       # noqa: E402
atexit.register(web.stop)
