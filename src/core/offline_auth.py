"""Lisanssız (korsan) oyuncular için giriş sistemi: sunucu online-mode=false çalışırken her oyuncu
/register ve /login ile şifre koyar. Mod/eklenti Modrinth'ten kurulur:
  Fabric / NeoForge: EasyAuth          Paper / Purpur / Folia: AuthMeReloaded
"""
import glob
import os

from . import N_

# yazılım -> (Modrinth proje kimliği, yükleyici, klasör, dosya öneki, ad, şifre sıfırlama komutu)
PROVIDERS = {
    "fabric":   ("aZj58GfX", "fabric", "mods", "easyauth", "EasyAuth", "auth remove {name}"),
    "neoforge": ("aZj58GfX", "neoforge", "mods", "easyauth", "EasyAuth", "auth remove {name}"),
    "paper":    ("9js4IEHC", "paper", "plugins", "authme", "AuthMeReloaded", "authme unregister {name}"),
    "purpur":   ("9js4IEHC", "paper", "plugins", "authme", "AuthMeReloaded", "authme unregister {name}"),
    "folia":    ("9js4IEHC", "folia", "plugins", "authme", "AuthMeReloaded", "authme unregister {name}"),
}


class AuthError(Exception):
    def __init__(self, msg, **kw):
        super().__init__(msg)
        self.msg, self.kw = msg, kw


def provider(software_key):
    return PROVIDERS.get(software_key)


def _jar(server_path, p):
    files = [f for f in glob.glob(os.path.join(server_path, p[2], "*.jar"))
             if os.path.basename(f).lower().startswith(p[3])]
    return sorted(files)[-1] if files else None


def online_mode(server_path):
    try:
        with open(os.path.join(server_path, "server.properties"), encoding="utf-8") as f:
            for ln in f:
                if ln.strip().startswith("online-mode="):
                    return ln.split("=", 1)[1].strip().lower() == "true"
    except OSError:
        pass
    return True


def status(server_path, software_key):
    p = provider(software_key)
    if not p:
        return {"supported": False}
    jar = _jar(server_path, p)
    return {"supported": True, "name": p[4], "jar": jar, "online_mode": online_mode(server_path),
            "enabled": bool(jar) and not online_mode(server_path)}


def enable(server_path, software_key, mc_version="", progress=None):
    """Giriş modunu/eklentisini kurar ve online-mode=false yapar. Kurulan dosya adını döner."""
    from . import modrinth
    from .bedrock import set_properties
    p = provider(software_key)
    if not p:
        raise AuthError(N_("Bu sunucu yazılımı için giriş sistemi yok."))
    jar = _jar(server_path, p)
    if not jar:
        vs = modrinth.versions(p[0], [p[1]], mc_version) if mc_version else []
        if not vs:
            raise AuthError(N_("{name} için {mc} sürümüne uygun bir sürüm bulunamadı."), name=p[4], mc=mc_version or "?")
        jar = modrinth.download(vs[0]["file"], os.path.join(server_path, p[2]),
                                (lambda a, b: progress(a, b)) if progress else None)
    set_properties(server_path, {"online-mode": "false"})
    return os.path.basename(jar)


def disable(server_path, software_key, remove=True):
    """online-mode=true'ya döner; istenirse giriş modunu/eklentisini kaldırır (kayıtlı şifreler klasörde kalır)."""
    from .bedrock import set_properties
    p = provider(software_key)
    set_properties(server_path, {"online-mode": "true"})
    jar = _jar(server_path, p) if p else None
    if remove and jar:
        os.remove(jar)


def reset_command(software_key, name):
    p = provider(software_key)
    return p[5].format(name=name) if p else None


def is_installed(server_path, software_key):
    p = provider(software_key)
    return bool(p and _jar(server_path, p))
