"""Kullanıcının sunucu için yazdığı ek Java parametreleri (profil: java_args)."""
import re

from .config import N_

# değeri ayrı sözcük olarak alan Java seçenekleri (ör. --add-opens java.base/java.lang=ALL-UNNAMED)
_WITH_VALUE = {"--add-opens", "--add-exports", "--add-reads", "--add-modules", "--limit-modules", "--module-path", "-p",
               "--upgrade-module-path", "--patch-module", "--enable-native-access", "--source"}
_PANEL = re.compile(r"^-(Xmx|Xms|XX:(Max|Initial)HeapSize=)", re.I)
_LAUNCH = {"-jar", "-cp", "-classpath", "--class-path", "-m", "--module", "-version", "--version", "-help", "--help", "-?",
           "-h", "--dry-run"}


class JavaArgsError(ValueError):
    def __init__(self, template, **kw):
        self.template, self.kw = template, kw
        super().__init__(template.format(**kw) if kw else template)


def split(text):
    """Boşluktan böler; "tırnak içi" tek parça kalır. Ters bölü Windows yolu olduğundan kaçış sayılmaz."""
    out, cur, quoted, started = [], "", False, False
    for ch in text or "":
        if ch == '"':
            quoted, started = not quoted, True
        elif ch.isspace() and not quoted:
            if started:
                out.append(cur)
            cur, started = "", False
        else:
            cur, started = cur + ch, True
    if quoted:
        raise JavaArgsError(N_("Ek Java parametrelerinde kapanmamış tırnak var."))
    if started:
        out.append(cur)
    return out


def parse(text):
    """Doğrulanmış parametre listesi; sunucunun açılmasını bozacak olanlarda JavaArgsError."""
    args, value = split(text), False
    for a in args:
        if value:
            value = False
            continue
        if _PANEL.match(a):
            raise JavaArgsError(N_("{a}: RAM'i bu kutudan değil, RAM (min / max) alanından ayarla."), a=a)
        if a.lower() in _LAUNCH:
            raise JavaArgsError(N_("{a} burada kullanılamaz; sunucunun jar'ını Spypaper başlatır."), a=a)
        if not a.startswith(("-", "@")):
            raise JavaArgsError(N_("\"{a}\" bir Java parametresi değil. Parametreler - ile başlar; boşluk içeren yolları "
                                   "tırnak içine al."), a=a)
        value = a in _WITH_VALUE
    if value:
        raise JavaArgsError(N_("{a} parametresinin değeri eksik."), a=args[-1])
    return args
