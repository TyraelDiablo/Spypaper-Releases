"""Uygulama ayarları ve kayıtlı sunucu profilleri (config.json).

config.json yapısı:
{
  "language": "tr", "theme": "gece", "font_scale": 1.0, ...   # genel ayarlar
  "servers": [ {"id": "...", "name": "GKMY", "server_path": "...", "jar_name": ...}, ... ],
  "last_server": "<id>"
}
Eski tek sunuculu config.json ({"server_path": ...}) otomatik taşınır.
"""
import json
import os
import re
import sys
import uuid
from datetime import datetime

CONFIG_FILE = "config.json"


def N_(text):
    """Çeviri işareti: metni olduğu gibi döndürür, tools/extract_strings.py toplar.
    Gösterilirken arayüz t(...) uygular."""
    return text

SERVER_DEFAULTS = {
    "name": "",
    "server_path": "",
    "jar_name": "server.jar",
    "java_path": "java",
    "ram_min": "2G",
    "ram_max": "4G",
    "java_args": "",           # ek Java parametreleri (core.javaargs)
    "bluemap_url": "http://localhost:8100",
    "map_structures": False,        # core.structures: oluşmuş yapıları BlueMap'te işaretle
    "tunnel_auto": False,           # core.tunnel: sunucu başlarken playit tünelini de başlat
    "cloud_backup": False,          # core.gdrive: yedekler Google Drive.a da yüklensin
    "map_structure_groups": ["village", "outpost", "mansion", "stronghold", "ancient_city", "trial", "monument",
                             "temple", "nether", "end_city", "camp"],
    "maintenance_schedule": {},   # core.maintenance.SCHEDULE_DEFAULTS
    "maintenance_state": {},
    "scheduled_tasks": [],     # core.scheduler: zamanlanmış görevler
    "discord": {},             # core.discord: webhook bildirimleri (adres şifreli)
    "perf_monitor": True,      # core.perf: TPS/MSPT ölçümü (sunucuya 15 sn'de bir tps/mspt sorar)
    "notes": "",               # kullanıcının bu sunucu için notları
    "homes": {},               # core.homes: oyuncu başına en fazla 10 ev
    "esplora_knowledge": "",   # sunucu sahibinin Esplora için yazdığı bilgiler
    "content": [],             # core.content: içerik editörünün içerikleri
    "content_share": {},       # kaynak paketini Spypaper paylaşsın mı (core.packhost)
    "guard": {},               # Hile Koruması (core.guard.DEFAULTS)
    "world_border": {},        # Dünya Sınırı kartının son değerleri (core.worldborder)
    "esplora_access": {},      # Esplora veri izinleri (core.esplora_access)
    "auto_restart": False,     # çökünce otomatik yeniden başlat
    "backup_keep": 0,          # saklanacak yedek sayısı (0 = sınırsız)
    "danger_pin_hash": "",     # sunucuda PIN yoksa yalnızca Tehlikeli Bölge için PIN
    "last_opened": "",
    "safe_mode": 0,            # 0 kapalı, 1 düşük, 2 orta, 3 yüksek (core.safemode)
    "pin_hash": "",            # boşsa PIN yok
    "mods_folder": "",         # boşsa <sunucu>/mods
    "created": "",
}

APP_DEFAULTS = {
    "language": "tr",
    "theme": "gece",
    "font_scale": 1.0,
    "ui_scale": 0,              # arayüz ölçeği (QT_SCALE_FACTOR); 0 = Windows ayarı
    "high_contrast": False,
    "reduce_motion": False,
    "show_intro": True,
    "confirm_on_close": True,
    "open_last_on_start": False,
    "console_max_lines": 5000,
    "log_poll_seconds": 1,
    "update_contact": "",
    "translate_logs": True,
    "check_updates": True,
    "player_heads": True,      # oyuncu kafalarını Mojang'dan indir (core.skins)     # açılışta Spypaper güncellemesi denetlensin (core.appupdate)
    "skip_version": "",
    "news_seen": "",           # yenilikler penceresi en son hangi sürümde gösterildi (ui.news)
    "page_order": [],          # sunucu panelindeki sekmelerin sırası (sayfa sınıf adları)
    "hidden_pages": [],
    "page_names": {},          # Panel Düzeni'nde kullanıcının verdiği sekme adları (sınıf adı -> ad)
    "page_descs": {},          # ...ve üzerine gelince görünen açıklamalar
    "nav_width": 215,          # kenar çubuğu genişliği (fareyle sürüklenir)
    "dashboard_hidden": [],    # gösterge panelinde gizlenen kartlar
    "ai": {},                  # yapay zeka ayarları (core.ai)
    "esplora_save_chats": True,  # Esplora sohbetleri bu bilgisayarda saklansın (core.esplora_chats)
    "file_editor": "auto",     # Dosyalar sekmesinde dosyaların açılacağı düzenleyici (core.explorer.EDITORS)
    "servers": [],
    "last_server": "",
}


def get_base_dir():
    """exe ya da main.py'nin bulunduğu dizin."""
    if getattr(sys, "frozen", False):
        return os.path.dirname(sys.executable)
    return os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def resource_dir():
    """Exe içine gömülü dosyalar (PyInstaller --add-data) için kök."""
    return getattr(sys, "_MEIPASS", get_base_dir())


MODDED = {"Fabric", "Quilt", "Forge", "NeoForge"}     # eklenti yerine mod kullanan yazılımlar
ARGS_FILE = "win_args.txt" if os.name == "nt" else "unix_args.txt"


def detect_args_files(path):
    """Forge (1.17+) / NeoForge kurulumlarının başlatma argüman dosyaları (göreli yol, / ile).
    Bunlar jar yerine 'java @user_jvm_args.txt @libraries/.../win_args.txt' biçiminde çalıştırılır."""
    out = []
    for sub in (("net", "neoforged", "neoforge"), ("net", "minecraftforge", "forge")):
        base = os.path.join(path, "libraries", *sub)
        if not os.path.isdir(base):
            continue
        for ver in os.listdir(base):
            if os.path.isfile(os.path.join(base, ver, ARGS_FILE)):
                out.append("/".join(("libraries",) + sub + (ver, ARGS_FILE)))
    # sayı ve metin parçaları ayrı tutulur ki "21.1.77" ile "21.1.77.1" karşılaştırılırken hata olmasın
    def key(p):
        ver = p.split("/")[-2]          # libraries/.../<sürüm>/win_args.txt
        return [(0, int(x), "") if x.isdigit() else (1, 0, x) for x in re.split(r"[.\-]", ver)]
    return sorted(out, key=key, reverse=True)


def detect_jars(path):
    """Klasördeki çalıştırılabilir sunucu jar'ları (ve Forge/NeoForge argüman dosyaları), en olası önce."""
    if not os.path.isdir(path):
        return []
    jars = [f for f in os.listdir(path) if f.lower().endswith(".jar") and "installer" not in f.lower()]

    def score(f):
        low = f.lower()
        return (0 if low == "server.jar" else
                1 if re.match(r"(paper|purpur|spigot|folia|pufferfish|fabric-server|minecraft_server|forge-)", low)
                else 2 if "server" in low else 3, low)
    return detect_args_files(path) + sorted(jars, key=score)


_SOFT_JARS = (
    ("Paper", r"^paper-(MC)-\d+\.jar$"), ("Purpur", r"^purpur-(MC)-\d+\.jar$"), ("Folia", r"^folia-(MC)-\d+\.jar$"),
    ("Spigot", r"^spigot-(MC)\.jar$"), ("Vanilla", r"^minecraft_server\.(MC)\.jar$"),
    ("Fabric", r"^fabric-server-mc\.(MC)-loader\."), ("Forge", r"^forge-(MC)-"),
    ("Forge", r"^libraries/net/minecraftforge/forge/(MC)-"), ("NeoForge", r"^libraries/net/neoforged/neoforge/([^/]+)/"),
    ("Velocity", r"^velocity-([\w.\-]+?)-\d+\.jar$"),
)


def _jar_software(path, log):
    """Kurulu jar'ın adından (sürüm, yazılım); belirsizse None.
    Yazılım değiştirildikten sonra sunucu ilk kez başlayana dek latest.log eski yazılımı gösterir, o yüzden
    logdan yeni olan (ya da klasördeki tek) sunucu jar'ı logdan önce gelir."""
    known, unknown = [], False
    for f in detect_jars(path):
        for soft, pat in _SOFT_JARS:
            m = re.match(pat.replace("MC", r"\d+\.\d+(?:\.\d+)?(?:-(?:pre|rc|snapshot)-?\d+)?"), f, re.I)
            if m:
                ver = m.group(1)
                if soft == "NeoForge":
                    from .software import neoforge_mc
                    ver = neoforge_mc(ver)
                try:
                    known.append((os.path.getmtime(os.path.join(path, f)), ver, soft))
                except OSError:
                    pass
                break
        else:
            unknown = True
    if not known:
        return None
    newest = max(known)
    if not unknown and len({k[1:] for k in known}) == 1:
        return newest[1:]
    try:
        return newest[1:] if newest[0] > os.path.getmtime(log) else None
    except OSError:
        return newest[1:]


def detect_version(path):
    """latest.log'dan Minecraft sürümü ve yazılım (Paper/Purpur/Fabric/Forge/NeoForge/Vanilla...)."""
    from . import bedrock
    if bedrock.is_bedrock(path):
        return bedrock.installed_version(path), ("Bedrock Preview" if bedrock.is_preview(path) else "Bedrock")
    log = os.path.join(path, "logs", "latest.log")
    found = _jar_software(path, log)
    if found:
        return found
    ver, soft = "", ""
    if os.path.exists(log):
        try:
            with open(log, "r", encoding="utf-8", errors="ignore") as f:
                for i, line in enumerate(f):
                    if i > 600:
                        break
                    m = re.search(r"Starting minecraft server version ([\w.\-]+)", line)
                    if m:
                        ver = m.group(1)
                    if not soft:
                        m = re.search(r"This server is running (\w+) version", line)
                        if m:
                            soft = m.group(1)
                        elif re.search(r"Booting up Velocity", line):
                            soft = "Velocity"
                        elif re.search(r"launchTarget, neoforgeserver|NeoForge mod loading|neoforge-\d", line, re.I):
                            soft = "NeoForge"
                        elif re.search(r"launchTarget, forgeserver|MinecraftForge v\d|Forge mod loading", line):
                            soft = "Forge"
                        elif "with Quilt Loader" in line:
                            soft = "Quilt"
                        elif "with Fabric Loader" in line:
                            soft = "Fabric"
                    if ver and soft:
                        break
        except Exception:
            pass
    if not soft:
        if os.path.isdir(os.path.join(path, "libraries", "net", "neoforged")):
            soft = "NeoForge"
        elif os.path.isdir(os.path.join(path, "libraries", "net", "minecraftforge", "forge")):
            soft = "Forge"
    if not soft:
        for j in detect_jars(path):
            low = j.lower()
            for name, label in (("velocity", "Velocity"), ("paper", "Paper"), ("purpur", "Purpur"), ("spigot", "Spigot"), ("folia", "Folia"),
                                ("fabric", "Fabric"), ("quilt", "Quilt"), ("neoforge", "NeoForge"), ("forge", "Forge")):
                if name in low:
                    soft = label
                    break
            if soft:
                break
    return ver, soft or ("Vanilla" if ver else "")


def is_proxy(path):
    """Velocity proxy klasörü mü? (dünya, server.properties, oyuncu verisi yok)"""
    if os.path.exists(os.path.join(path, "velocity.toml")) or os.path.exists(os.path.join(path, ".spypaper-velocity.json")):
        return True
    if any(j.lower().startswith("velocity") for j in detect_jars(path)):
        return True
    return detect_version(path)[1] == "Velocity"


def is_modded(path):
    return detect_version(path)[1] in MODDED


class ServerProfile:
    """Tek bir kayıtlı sunucu. ServerProcess vb. bunu 'config' olarak kullanır."""

    def __init__(self, settings, data):
        self.settings = settings
        self.data = data

    @property
    def id(self):
        return self.data["id"]

    @property
    def name(self):
        return self.data.get("name") or os.path.basename(self.server_path.rstrip("/\\")) or "Sunucu"

    @property
    def server_path(self):
        return self.data.get("server_path", "")

    def get(self, key):
        return self.data.get(key, SERVER_DEFAULTS.get(key))

    def set(self, key, value):
        self.data[key] = value
        self.save()

    def save(self):
        self.settings.save()

    @property
    def exists(self):
        return os.path.isdir(self.server_path)


SECRET_RE = re.compile(r"(password|passwd|pin_hash|_pin$|^pin$|secret|totp|recovery|panel_auth|^hash$|token|"
                       r"api_key|^key$|_key$|webhook|cookie)", re.I)


def strip_secrets(o):
    if isinstance(o, dict):
        return {k: strip_secrets(v) for k, v in o.items() if not SECRET_RE.search(str(k))}
    if isinstance(o, list):
        return [strip_secrets(v) for v in o]
    return o


def hide_file(path, on=True, system=False):
    """Windows'ta dosyaya gizli özniteliği verir/kaldırır (diğer sistemlerde bir şey yapmaz).
    system=True: sistem özniteliği de eklenir; Gezgin'de "Gizli öğeler" açıkken bile görünmez."""
    if os.name != "nt" or not os.path.exists(path):
        return
    try:
        import ctypes
        k = ctypes.windll.kernel32
        a = k.GetFileAttributesW(str(path))
        if a == 0xFFFFFFFF:
            return
        a = (a | (0x6 if system else 0x2)) if on else (a & ~0x6)
        k.SetFileAttributesW(str(path), a)
    except Exception:
        pass


class Settings:
    def __init__(self, path=None):
        self.path = path or os.path.join(get_base_dir(), CONFIG_FILE)
        self.data = json.loads(json.dumps(APP_DEFAULTS))
        self.broken_copy = ""          # config.json okunamadıysa kenara konan kopyası
        self.load()

    def load(self):
        raw = {}
        if os.path.exists(self.path):
            try:
                with open(self.path, "r", encoding="utf-8-sig") as f:      # -sig: Not Defteri'nin eklediği BOM
                    raw = json.load(f)
                if not isinstance(raw, dict) or not isinstance(raw.get("servers", []), list):
                    raise ValueError("config.json")
            except ValueError as e:                   # bozuk / elle hatalı düzenlenmiş: üzerine yazma, kenara koy
                self._keep_broken(e)
                raw = {}
        # eski tek sunuculu format -> profil
        if "server_path" in raw and not raw.get("servers"):
            legacy = {k: raw.pop(k) for k in list(raw) if k in SERVER_DEFAULTS}
            if legacy.get("server_path"):
                raw["servers"] = [self._new_server_dict(**legacy)]
                raw["last_server"] = raw["servers"][0]["id"]
        self.data.update(raw)
        for s in self.data["servers"]:
            for k, v in SERVER_DEFAULTS.items():
                s.setdefault(k, v)
            s.setdefault("id", uuid.uuid4().hex[:10])
        self.save()

    def _keep_broken(self, err):
        """Okunamayan config.json'ı config.json.bozuk-<tarih> olarak saklar: sunucu listesi kaybolmasın."""
        self.broken_copy = f"{self.path}.bozuk-{datetime.now():%Y%m%d-%H%M%S}"
        print(f"[config] okunamadı ({err}); kopyası: {self.broken_copy}")
        with open(self.path, "rb") as src, open(self.broken_copy, "wb") as dst:
            dst.write(src.read())

    def save(self):
        try:
            tmp = self.path + ".tmp"
            with open(tmp, "w", encoding="utf-8") as f:
                json.dump(self.data, f, ensure_ascii=False, indent=4)
            hide_file(self.path, False)            # gizli dosyanın üzerine yazılamaz (Windows): önce aç, sonra gizle
            os.replace(tmp, self.path)
            hide_file(self.path, system=True)
        except Exception as e:
            print(f"[config] kaydedilemedi: {e}")

    # --- dışa / içe aktarma ---
    def export(self, path, keep_secrets=False):
        """Ayarları bir dosyaya yazar. keep_secrets=False: şifre, PIN, doğrulama, API anahtarı, tünel anahtarı ve
        webhook gibi gizli alanlar çıkarılır."""
        data = json.loads(json.dumps(self.data))
        if not keep_secrets:
            data = strip_secrets(data)
        data["_spypaper_export"] = {"secrets": bool(keep_secrets)}
        with open(path, "w", encoding="utf-8") as f:
            json.dump(data, f, ensure_ascii=False, indent=4)

    def import_from(self, path):
        """Dışa aktarılmış ayarları yükler. Geçerli ayarlar önce config.json.bak'a yedeklenir. Sunucu sayısı döner."""
        with open(path, encoding="utf-8") as f:
            data = json.load(f)
        if not isinstance(data, dict) or not isinstance(data.get("servers", []), list):
            raise ValueError(N_("Bu bir Spypaper ayar dosyası değil."))
        data.pop("_spypaper_export", None)
        bak = self.path + ".bak"
        try:
            hide_file(bak, False)
            with open(bak, "w", encoding="utf-8") as f:
                json.dump(self.data, f, ensure_ascii=False, indent=4)
            hide_file(bak, system=True)
        except OSError:
            pass
        merged = {**APP_DEFAULTS, **data}
        merged.setdefault("servers", [])
        for srv in merged["servers"]:
            for k, v in SERVER_DEFAULTS.items():
                srv.setdefault(k, v)
            srv.setdefault("id", uuid.uuid4().hex[:10])
        self.data = merged
        self.save()
        return len(merged["servers"])

    def get(self, key):
        return self.data.get(key, APP_DEFAULTS.get(key))

    def set(self, key, value):
        self.data[key] = value
        self.save()

    # --- sunucular ---
    @staticmethod
    def _new_server_dict(**kw):
        d = dict(SERVER_DEFAULTS)
        d.update(kw)
        d["id"] = uuid.uuid4().hex[:10]
        d["created"] = d.get("created") or datetime.now().isoformat(timespec="seconds")
        if not d.get("name"):
            d["name"] = os.path.basename(d["server_path"].rstrip("/\\")) or "Sunucu"
        jars = detect_jars(d["server_path"])
        if jars and d.get("jar_name") not in jars:
            d["jar_name"] = jars[0]
        return d

    def servers(self):
        return [ServerProfile(self, d) for d in self.data["servers"]]

    def server(self, sid):
        for d in self.data["servers"]:
            if d["id"] == sid:
                return ServerProfile(self, d)
        return None

    def add_server(self, path, name="", **kw):
        d = self._new_server_dict(server_path=path, name=name, **kw)
        self.data["servers"].append(d)
        self.save()
        return ServerProfile(self, d)

    def remove_server(self, sid):
        self.data["servers"] = [d for d in self.data["servers"] if d["id"] != sid]
        if self.data.get("last_server") == sid:
            self.data["last_server"] = ""
        self.save()

    def touch(self, sid):
        p = self.server(sid)
        if p:
            p.data["last_opened"] = datetime.now().isoformat(timespec="seconds")
            self.data["last_server"] = sid
            self.save()
