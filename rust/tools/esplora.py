"""Esplora'nın metinleri (kurallar, bilgi bankası, kılavuz, yetenekler, hazır sorular, izinler) -> crates/core/src/esplora/data.json"""
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "..", "src"))
from core import esplora as E, esplora_access as A, esplora_guide as G, esplora_kb as K, esplora_skills as S  # noqa: E402

out = {
    "rules": E.RULES,
    "safe_rules": E.SAFE_RULES,
    "no_commands": E.NO_COMMANDS,
    "knowledge": [[title, keys, text] for title, keys, text in K.KB],
    "guide": G.GUIDE,
    "skills": S.BUILTIN_MD,
    "tones": [[k, n, S._TONE_TXT[k]] for k, n in S.TONES],
    "lengths": [[k, n, S._LEN_TXT[k]] for k, n in S.LENGTHS],
    "presets": [[icon, cat, [[a, b, c] for a, b, c in items]] for icon, cat, items in E.PRESETS],
    "quick": E.QUICK,
    "access": [[k, n, [[key, name, kind, default, bool(arg), A.DESCRIBE.get(key, "")] for key, name, kind, default, arg in items]] for k, n, items in A.TREE],
}
with open(os.path.join(HERE, "..", "crates", "core", "src", "esplora", "data.json"), "w", encoding="utf-8", newline="\n") as f:
    json.dump(out, f, ensure_ascii=False, indent=1)
    f.write("\n")
print({k: len(v) for k, v in out.items()})
