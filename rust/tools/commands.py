"""src/core/commands.py -> crates/core/src/commands.json (konsol komutlarının sözdizimi)."""
import json, os, sys
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "..", "src"))
from core import commands as C  # noqa: E402

out = {"names": C.ARG_NAMES, "named": C.NAMED}
for key, cmds, more in (("java", C.COMMANDS, (C.GAMERULES, C.LITERAL_SETS, ["@a", "@p", "@r", "@s"])),
                        ("bedrock", C.COMMANDS_BEDROCK,
                         (C.GAMERULES_BEDROCK, {**C.LITERAL_SETS, **C.LITERAL_SETS_BEDROCK}, C.SELECTORS_BEDROCK))):
    out[key] = {"commands": {n: [d, v] for n, (d, v) in cmds.items()}, "gamerule": more[0], "sets": more[1],
                "selectors": more[2]}
out["bedrock"]["event"], out["bedrock"]["ability"] = C.MOB_EVENTS, C.ABILITIES
out.update(effect=C.EFFECTS, enchant=C.ENCHANTS, entity=C.ENTITIES)
p = os.path.join(HERE, "..", "crates", "core", "src", "commands.json")
with open(p, "w", encoding="utf-8", newline="\n") as f:
    json.dump(out, f, ensure_ascii=False, separators=(",", ":"))
    f.write("\n")
