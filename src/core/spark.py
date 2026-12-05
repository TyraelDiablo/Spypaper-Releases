"""Kasma analizi: spark profilcisi.

Paper/Purpur/Folia 1.21+ spark'ı içinde taşır. Fabric, NeoForge ve Forge'da spark modu Modrinth'ten kurulur.
Akış: `spark health` (TPS, MSPT, CPU, bellek; metin) + `spark profiler start --timeout <sn>` -> spark raporu
spark.lucko.me'ye yükler ve bağlantıyı konsola yazar. Spypaper konsol satırlarından metni ve bağlantıyı toplar;
Esplora'ya metin çıktısı (ve bağlantı) verilir. Rapor herkese açık bir bağlantıdır ama oyuncu verisi içermez.
"""
import glob
import os
import re

from . import N_

MODRINTH = "spark"                          # Modrinth slug (API slug da kabul eder)
LOADERS = {"fabric": "fabric", "quilt": "fabric", "neoforge": "neoforge", "forge": "forge"}
BUNDLED = {"paper", "purpur", "folia", "pufferfish", "leaf"}
URL_RE = re.compile(r"https://spark\.lucko\.me/[A-Za-z0-9]+")
SPARK_LINE = re.compile(r"\[⚡\]|spark", re.I)


class SparkError(Exception):
    def __init__(self, template, **kw):
        super().__init__(template)
        self.template, self.kw = template, kw


def _mc_major(mc):
    try:
        p = [int(x) for x in str(mc).split(".")[:2]]
        return p[0], (p[1] if len(p) > 1 else 0)
    except ValueError:
        return 0, 0


def supported(software_key):
    return software_key in BUNDLED or software_key in LOADERS


def bundled(software_key, mc):
    major, minor = _mc_major(mc)
    return software_key in BUNDLED and (major >= 26 or (major == 1 and minor >= 21))


def jar(server_path, software_key):
    folder = "mods" if software_key in LOADERS else "plugins"
    for f in glob.glob(os.path.join(server_path, folder, "*.jar")):
        if os.path.basename(f).lower().startswith("spark"):
            return f
    return None


def installed(server_path, software_key, mc):
    return bundled(software_key, mc) or bool(jar(server_path, software_key))


def install(server_path, software_key, mc, progress=None):
    from . import modrinth
    loader = LOADERS.get(software_key) or ("paper" if software_key in BUNDLED else None)
    if not loader:
        raise SparkError(N_("Bu sunucu yazılımı için spark yok."))
    vs = modrinth.versions(MODRINTH, [loader], mc) if mc else []
    if not vs:
        raise SparkError(N_("{name} için {mc} sürümüne uygun bir sürüm bulunamadı."), name="spark", mc=mc or "?")
    folder = "mods" if software_key in LOADERS else "plugins"
    path = modrinth.download(vs[0]["file"], os.path.join(server_path, folder),
                             (lambda a, b: progress(a, b)) if progress else None)
    return os.path.basename(path)


def clean(line):
    """Konsol satırından zaman/iş parçacığı önekini ve renk kodlarını atar."""
    line = re.sub(r"\x1b\[[0-9;]*m|§.", "", line)
    return re.sub(r"^(\[[^\]]*\]\s*)+:?\s*", "", line).strip()
