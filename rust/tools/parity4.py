"""parity.json'ın dördüncü bölümü: mod uyumluluğu. parity.py tarafından çağrılır."""
from core import modcompat

MC = ["1.20", "1.20.1", "1.21", "1.21.4", "1.21.11", "26.1", "26.4", "26.4.1", "26.4-rc.2", "26.5-beta.1"]
FABRIC = ["", "*", "1.21", "=1.21.4", ">=1.21", "<=1.21.4", ">26.1", "<26.4", ">=1.21 <1.22", ">=26.4-", ">=26.4-rc.1", "<26.4-rc.3",
          "~1.21", "~1.21.4", "^1.20", "^26.1", "1.21.x", "26.x", "1.X", "1.21.*", "${mc}", "latest", ">=x", ["1.20", "1.21.4"], ["~1.20", "${v}"],
          ["<1", ">99"], ">= 1.21", ">=1.20.2 <=26.4", "v1.21"]
MAVEN = ["[1.21,1.22)", "[1.21.4]", "[26.1,)", "(,1.21]", "(1.21,26.4]", "[1.20,1.21),[26.1,)", "1.21", "", "${r}", "[]", "[1.21,", "[26.4-rc.1,)"]


def collect():
    def safe(f, *a):
        try:
            return f(*a)
        except Exception:
            return None
    return {"modcompat": {"mc": MC,
                          "fabric": [[s, [safe(modcompat.fabric_supports, s, m) for m in MC]] for s in FABRIC],
                          "maven": [[s, [safe(modcompat.maven_supports, s, m) for m in MC]] for s in MAVEN]}}
