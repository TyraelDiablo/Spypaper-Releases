"""Port açmadan bağlanma: playit.gg tüneli.

Akış (playit-agent 2.x kaynağına göre):
  1. Bağımsız Windows programı (playit-windows-x86_64.exe; servis kurmaz) GitHub sürümlerinden indirilir.
  2. Hesap bağlama: rastgele claim kodu -> POST /claim/setup -> kullanıcı https://playit.gg/claim/<kod> sayfasında
     playit hesabıyla onaylar (playit'in şartlarını orada kendisi kabul eder) -> POST /claim/exchange -> gizli anahtar.
  3. Anahtar %LOCALAPPDATA%\\playit_gg\\playit.toml dosyasına yazılır (bağımsız programın okuduğu yer).
  4. Program arka planda (-s, pencere yok) başlatılır: playit sürümü ondan öğrenir, yoksa tünel oluşturmaz.
  5. Tüneller API ile oluşturulur: Java (minecraft-java, TCP) ve Geyser varsa Bedrock (minecraft-bedrock, UDP); oyunculara verilecek adres /v1/tunnels/list'ten okunur.
Yanıt zarfı: {"status": "success" | "fail" | "error", "data": ...}.
"""
import json
import os
import re
import secrets
import subprocess
import sys
import threading
import time
import urllib.error
import urllib.request

from . import N_

API = "https://api.playit.gg"
RELEASES = "https://api.github.com/repos/playit-cloud/playit-agent/releases/latest"
EXE_ASSET = "playit-windows-x86_64.exe"
TUNNEL_NAME = {"java": "Spypaper Java", "bedrock": "Spypaper Bedrock"}
TUNNEL_TYPE = {"java": ("minecraft-java", "tcp"), "bedrock": ("minecraft-bedrock", "udp")}


class TunnelError(Exception):
    pass


# ---------- yollar ----------
def tool_dir():
    """Program bilgisayar başına bir kez indirilir (sunucudan bağımsız): Spypaper'ın yanındaki tools/playit."""
    from .config import get_base_dir
    d = os.path.join(get_base_dir(), "tools", "playit")
    os.makedirs(d, exist_ok=True)
    return d


def exe_path():
    return os.path.join(tool_dir(), EXE_ASSET)


def secret_file():
    base = os.environ.get("LOCALAPPDATA") or os.path.join(os.path.expanduser("~"), ".local", "share")
    return os.path.join(base, "playit_gg", "playit.toml")


def service_binary():
    """Bilgisayarda kurulu playit (Windows hizmeti / PATH) varsa yolu. Remote penceresi de bunu kullanır (core.playit)."""
    from . import playit
    b = playit.find_binary()
    if b and os.path.normcase(os.path.abspath(b)) != os.path.normcase(os.path.abspath(exe_path())):
        return b
    return None


def read_secret():
    """Tek anahtar: Remote penceresiyle aynı aramayı kullanır (kurulu hizmetin ProgramData'sı, LOCALAPPDATA, ...)."""
    from . import playit
    key, _err = playit.read_secret(service_binary())
    return key or None


def write_secret(key):
    p = secret_file()
    os.makedirs(os.path.dirname(p), exist_ok=True)
    with open(p, "w", encoding="utf-8") as f:
        f.write(f'secret_key = "{key}"\n')


def forget_secret():
    try:
        os.remove(secret_file())
    except OSError:
        pass


# ---------- HTTP ----------
def _ua():
    try:
        from .updater import user_agent
        return user_agent()
    except Exception:
        return "Spypaper"


def call(path, body=None, key=None, log=None):
    """playit API çağrısı. Başarıda data döner; fail/error'da TunnelError (playit'in kendi mesajıyla)."""
    headers = {"Content-Type": "application/json", "User-Agent": _ua()}
    if key:
        headers["Authorization"] = f"Agent-Key {key.strip()}"
    req = urllib.request.Request(API + path, data=json.dumps(body or {}).encode(), headers=headers, method="POST")
    try:
        with urllib.request.urlopen(req, timeout=20) as r:
            txt = r.read().decode("utf-8", "replace")
    except urllib.error.HTTPError as e:
        txt = e.read().decode("utf-8", "replace")
        if e.code == 429:
            raise TunnelError(N_("playit çok fazla istek aldı, biraz sonra tekrar dene."))
        if not txt:
            raise TunnelError(f"HTTP {e.code}")
    except OSError as e:
        raise TunnelError(str(e))
    if log:
        # /claim/exchange yanıtı hesabın gizli anahtarıdır: kayda yazılmaz
        log(f"playit {path}: {'(gizli)' if path == '/claim/exchange' else txt[:400]}")
    try:
        res = json.loads(txt)
    except ValueError:
        raise TunnelError(txt[:200])
    if res.get("status") == "success":
        return res.get("data")
    raise TunnelError(json.dumps(res.get("data"), ensure_ascii=False)[:300])


# ---------- program ----------
def installed():
    """Bağımsız program indirilmiş ya da bilgisayarda playit zaten kurulu."""
    return os.path.isfile(exe_path()) or bool(service_binary())


def install(progress=None, log=None):
    """Bağımsız playit programını GitHub'daki son sürümden indirir. Sürüm adını döndürür."""
    req = urllib.request.Request(RELEASES, headers={"User-Agent": _ua(), "Accept": "application/vnd.github+json"})
    with urllib.request.urlopen(req, timeout=20) as r:
        rel = json.load(r)
    asset = next((a for a in rel.get("assets", []) if a.get("name") == EXE_ASSET), None)
    if not asset:
        raise TunnelError(N_("playit sürümünde Windows programı bulunamadı."))
    from .updater import whole
    tmp = exe_path() + ".part"
    total = asset.get("size") or 0
    req = urllib.request.Request(asset["browser_download_url"], headers={"User-Agent": _ua()})
    with urllib.request.urlopen(req, timeout=60) as r, open(tmp, "wb") as out:
        done = 0
        while True:
            chunk = r.read(65536)
            if not chunk:
                whole(r, done)
                break
            out.write(chunk)
            done += len(chunk)
            if progress and total:
                progress(done * 100 // total)
    os.replace(tmp, exe_path())
    if log:
        log(f"playit {rel.get('tag_name')} indirildi")
    return rel.get("tag_name", "")


# ---------- hesap bağlama ----------
def new_claim():
    """(kod, url). Kullanıcı url'yi tarayıcıda açıp onaylar."""
    code = secrets.token_hex(5)
    return code, f"https://playit.gg/claim/{code}"


def claim_setup(code, log=None):
    """Kodun durumunu bildirir: WaitingForUserVisit / WaitingForUser / UserAccepted / UserRejected."""
    return call("/claim/setup", {"code": code, "agent_type": "self-managed", "version": "Spypaper"}, log=log)


def claim_wait(code, stop, interval=2.0, log=None):
    """Kullanıcı onaylayana (ya da reddedene / stop olayı gelene) kadar bekler; onayda gizli anahtarı yazar ve döndürür."""
    while not stop.is_set():
        st = claim_setup(code, log=log)
        if st == "UserAccepted":
            key = call("/claim/exchange", {"code": code}, log=log)["secret_key"]
            write_secret(key)
            return key
        if st == "UserRejected":
            raise TunnelError(N_("Bağlantı isteği playit sayfasında reddedildi."))
        stop.wait(interval)
    return None


# ---------- tüneller ----------
def agent_id(key, log=None):
    return call("/v1/agents/rundata", {}, key=key, log=log)["agent_id"]


def list_tunnels(key, log=None):
    return call("/v1/tunnels/list", {}, key=key, log=log).get("tunnels", [])


def _address(t):
    """Oyunculara verilecek adres: önce otomatik ad (xyz.joinmc.link), sonra alan adı, sonra IP:port."""
    order = {"auto": 0, "domain": 1, "addr4": 2, "ip4": 3, "addr6": 4, "ip6": 5}
    best = None
    for a in t.get("connect_addresses") or []:
        kind = a.get("type")
        v = a.get("value") or a.get("details") or {}
        addr = v.get("address") if isinstance(v, dict) else None
        if not addr:
            continue
        if kind in ("ip4", "ip6") and v.get("default_port"):
            addr = f"{addr}:{v['default_port']}"
        rank = order.get(kind, 9)
        if best is None or rank < best[0]:
            best = (rank, addr)
    return best[1] if best else ""


def _origin_agent(t):
    o = t.get("origin") or {}
    d = o.get("details") or o.get("data") or {}
    return d.get("agent_id")


def _create(key, aid, kind, port, log=None):
    """Tünel oluşturur. Önce güncel (v1) gövde; playit "failed to parse body" derse eski /tunnels/create gövdesi."""
    ttype, ptype = TUNNEL_TYPE[kind]
    cfg = {"fields": [{"name": "local_ip", "value": "127.0.0.1"}, {"name": "local_port", "value": str(port)}]}
    bodies = [
        ("/v1/tunnels/create", {"name": TUNNEL_NAME[kind], "ports": {"type": "tunnel-type", "details": ttype},
                                "origin": {"type": "agent", "data": {"agent_id": aid, "config": cfg}},
                                "enabled": True, "alloc": None, "firewall_id": None}),
        ("/tunnels/create", {"name": TUNNEL_NAME[kind], "tunnel_type": ttype, "port_type": ptype, "port_count": 1,
                             "origin": {"type": "agent", "data": {"agent_id": aid, "local_ip": "127.0.0.1",
                                                                  "local_port": int(port)}},
                             "enabled": True, "alloc": None, "firewall_id": None, "proxy_protocol": None}),
    ]
    err = None
    for path, body in bodies:
        try:
            return call(path, body, key=key, log=log)
        except TunnelError as e:
            err = e
            if "parse" not in str(e):           # gövde anlaşıldı ama başka bir hata (ör. tünel sınırı): denemeyi bırak
                break
    raise err


READY_LIMIT = 45         # sn


def _create_ready(key, aid, kind, port, log=None, interval=3.0):
    """playit, sürümünü ancak program ilk kez bağlanınca öğrenir; o zamana kadar tünel isteğini AgentVersionTooOld
    ("sürüm çok eski") ile geri çevirir. Program bağlanana kadar yinelenir."""
    end = time.monotonic() + READY_LIMIT
    while True:
        try:
            return _create(key, aid, kind, port, log)
        except TunnelError as e:
            if "AgentVersionTooOld" not in str(e):
                raise
            if not agent.running() and not service_binary():
                raise TunnelError(N_("playit programı açılmadı ya da hemen kapandı. Nedeni Tünel kaydında yazıyor."))
            if time.monotonic() > end:
                raise TunnelError(N_("playit programı kendi sunucusuna bağlanamadı. Ağın UDP trafiğini engelliyor "
                                     "olabilir; biraz sonra yeniden dene."))
        time.sleep(interval)


def open_tunnels(ports, log=None):
    """Programı başlatır (kurulu hizmet varsa ona dokunmaz), sonra tünelleri bulur ya da oluşturur."""
    agent.start(log)
    return ensure_tunnels(read_secret(), ports, log=log)


def ensure_tunnels(key, ports, log=None):
    """ports: {"java": 25565, "bedrock": 19132 ya da None}. Bu ajanda o türde tünel varsa (adı ne olursa olsun) onu
    kullanır, yoksa oluşturur; yerel portu değişeni günceller. {"java": adres, "bedrock": adres} döndürür."""
    run = call("/v1/agents/rundata", {}, key=key, log=log)
    aid = run["agent_id"]
    shown = {t.get("id"): t.get("display_address") or "" for t in run.get("tunnels") or []}

    def pick(tunnels, kind):
        ttype = TUNNEL_TYPE[kind][0]
        same = [t for t in tunnels if t.get("tunnel_type") == ttype and _origin_agent(t) in (aid, None)
                or t.get("name") == TUNNEL_NAME[kind]]
        same.sort(key=lambda t: (t.get("name") != TUNNEL_NAME[kind], _origin_agent(t) != aid))
        return same[0] if same else None

    tunnels = list_tunnels(key, log)
    for kind, port in ports.items():
        if not port:
            continue
        t = pick(tunnels, kind)
        if t is None:
            _create_ready(key, aid, kind, port, log)
            continue
        if log:
            log(f"using existing playit tunnel '{t.get('name')}' for {kind}")
        o = t.get("origin") or {}
        det = o.get("details") or o.get("data") or {}
        conf = det.get("config_data") or det.get("config") or {}
        cur = {f.get("name"): f.get("value") for f in conf.get("fields", [])}
        if cur.get("local_port") not in (None, str(port)) or _origin_agent(t) != aid:
            cfg = {"fields": [{"name": "local_ip", "value": "127.0.0.1"}, {"name": "local_port", "value": str(port)}]}
            try:
                call("/v1/tunnels/config", {"tunnel_id": t["id"], "new_agent_id": aid, "new_config": cfg},
                     key=key, log=log)
            except TunnelError as e:            # adres yine verilir; yerel port playit sitesinden düzeltilebilir
                if log:
                    log(f"! tunnel config: {e}")
    out = {}
    tunnels = list_tunnels(key, log)
    for kind, port in ports.items():
        t = port and pick(tunnels, kind)
        if t:
            out[kind] = _address(t) or shown.get(t.get("id"), "")
    return out


# ---------- ajan süreci ----------
class Agent:
    """Bağımsız playit programını arka planda (-s) çalıştırır, çıktısını log'a aktarır."""

    def __init__(self):
        self.proc = None
        self.lines = []

    def running(self):
        return self.proc is not None and self.proc.poll() is None

    def start(self, log=None):
        if self.running():
            return
        if service_binary():
            # Kurulu playit hizmeti aynı anahtarla tünelleri zaten taşıyor; ikinci bir ajan çakışır.
            if log:
                log("playit service is installed on this computer; using it instead of the standalone agent")
            return
        if not installed():
            raise TunnelError(N_("playit programı kurulu değil."))
        if not read_secret():
            raise TunnelError(N_("playit hesabı bağlı değil."))
        flags = 0x08000000 if sys.platform == "win32" else 0         # CREATE_NO_WINDOW
        self.proc = subprocess.Popen([exe_path(), "-s"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                     stdin=subprocess.DEVNULL, creationflags=flags, cwd=tool_dir())

        def pump(p):
            for raw in iter(p.stdout.readline, b""):
                line = raw.decode("utf-8", "replace").rstrip()
                self.lines = (self.lines + [line])[-300:]
                if log:
                    log(line)
        threading.Thread(target=pump, args=(self.proc,), daemon=True).start()

    def stop(self):
        if self.running():
            self.proc.terminate()
            try:
                self.proc.wait(8)
            except subprocess.TimeoutExpired:
                self.proc.kill()
        self.proc = None


agent = Agent()


def local_ports(server_path, software_key):
    """Java portu server.properties'ten, Bedrock portu Geyser ayarından (Geyser kuruluysa).
    Bedrock Dedicated Server'da yalnızca Bedrock (server.properties'teki server-port, UDP)."""
    from .bedrock import is_bedrock
    if is_bedrock(server_path):
        port = 19132
        try:
            with open(os.path.join(server_path, "server.properties"), encoding="utf-8") as f:
                m = re.search(r"^server-port\s*=\s*(\d+)", f.read(), re.M)
            port = int(m.group(1)) if m else port
        except OSError:
            pass
        return {"java": None, "bedrock": port}
    java = 25565
    try:
        with open(os.path.join(server_path, "server.properties"), encoding="utf-8") as f:
            m = re.search(r"^server-port\s*=\s*(\d+)", f.read(), re.M)
        if m:
            java = int(m.group(1))
    except OSError:
        pass
    be = None
    try:
        from . import geyser
        st = geyser.status(server_path, software_key)
        if st.get("supported") and st.get("geyser"):
            be = int(st.get("port") or 19132)
    except Exception:
        pass
    return {"java": java, "bedrock": be}
