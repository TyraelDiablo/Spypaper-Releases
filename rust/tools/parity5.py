"""parity.json'ın beşinci bölümü: takımlar, yapılandırma dosyaları, Discord. parity.py tarafından çağrılır."""
import os
import sys
import tempfile
import types

from nbtlib import Byte, Compound, List, String

from core import bedrock_props, configedit, discord, teams

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from parity3 import nbt_bytes  # noqa: E402

NEW = Compound({"data": Compound({"teams": List[Compound]([
    Compound({"name": String("red"), "display_name": Compound({"text": String("Kırmızı "), "extra": List[String]([String("Takım")])}), "color": String("red"),
              "member_name_prefix": String("[K] "), "allow_friendly_fire": Byte(0), "name_tag_visibility": String("never"), "players": List[String]([String("Veli"), String("ali")])}),
    Compound({"name": String("Boş")}), Compound({"name": String("")})])})})
OLD = Compound({"data": Compound({"Teams": List[Compound]([
    Compound({"Name": String("b"), "DisplayName": String('{"text":"B","extra":[{"text":"x"},"y"]}'), "TeamColor": String("gold"), "MemberNamePrefix": String('{"text":""}'),
              "MemberNameSuffix": String('"son"'), "AllowFriendlyFire": Byte(1), "SeeFriendlyInvisibles": Byte(0), "NameTagVisibility": String("hideForOwnTeam"),
              "DeathMessageVisibility": String("never"), "CollisionRule": String("pushOwnTeam"), "Players": List[String]([String("Can")])}),
    Compound({"Name": String("a"), "TeamColor": String("")})])})})

YAML = ["a: 1\n\tb: 2\n", "a:\n  b: 1\n c: 2\n", "a: b: c\n", "a: 1\nb\nc: 2\n", "a: 'x\nb: 1\n", "a: \"x\n", "l: [1, 2\nb: 3\n", "m: {a: 1\n", "m: {a: 1 b: 2}\n",
        "a: *x\n", "a:\t1\n", "a: 1\n  b: 2\n", "- a\nb: 1\n", "a: &b 1\nc: *b\n", "? a\n: b\n", "a: |\n  x\n y\nb: 1\n", "", "# c\t\n", "a: 1\n---\nb: 2\n",
        "a: !foo 1\n", "key:value\n", "'a': 1\n'b: 2\n", "a: {b: [1, 2}\n", "a:\n- b\n - c\n", "a: [x]y\n", "a:\n  - b: 1\n   c: 2\n", "a: 1\n\n  \t\nb: 2\n",
        "a: - b\n", "*a: 1\n", "a: 'it's'\n", "\ta: 1\n", "a: b\n c\n  d: e\n", "a: 1\nb: {c: 1, c: 2}\n", "ğ: 1\nb:\n  c: 1\n  d: 1\n  c: 2\n", "1: a\n'1': b\n",
        "true: a\n'true': b\n", "a: 1\na: 2\n", "x: {a: 1}\ny: {a: 1}\n", "l:\n  - a: 1\n  - a: 2\n", "a: \"x\ty\"\nb: 'c\td'\n", "a: |\n  x\ty\n  \tz\nb: 1\n", "a: 1 #\tx\n", "a: 1\t# x\n",
        "a: &x {b: 1}\nc:\n  <<: *x\n  b: 2\n", "a: #x\n  - 1\n", "a: x\n  y z\nb: 1\n", "a: [1,\n  2, {b: c}]\na: 1\n"]
TOML = ["a = 1\n", "a = \n", "a = 1\na = 2\n", "[x]\nb = 'c'\n[x]\n", "a = \"x\nb = 1\n", "a = [1, 2\n", "ş = 1\n", "x\n", "[a.b]\nc = 2024-01-01\n"]
JSON = ["{}", " \n", "{\"a\": 1,}", "{\"a\": 1 \"b\": 2}", "{a: 1}", "[1, 2", "{\"a\": }", "{\n  \"a\": tru\n}", "[1] x", "{\"a\": \"x\ny\"}"]
TREE = ["server.properties", "ops.json", "a.jar", "b.YML", "bukkit.yml", "config/paper-global.yml", "config/mod/x.toml", "plugins/Ess/config.yml", "plugins/a/b/c/d/derin.yml", "plugins/a/b/c/son.yml",
        "mods/m.toml", "logs/x.txt", "world/level.dat", "world/paper-world.yml", "world/x.json", "world/data/y.yml", ".gizli/z.yml", "defaultconfigs/d.toml", "zeta/q.conf", "backups/configs/x.yml",
        "libraries/net/x.txt"]
URLS = ["https://discord.com/api/webhooks/123456789012345678/" + "a" * 60, "https://ptb.discord.com/api/webhooks/12345/" + "A-_9" * 10 + "/", "https://discordapp.com/api/webhooks/12345/" + "a" * 20,
        "http://discord.com/api/webhooks/12345/" + "a" * 20, "https://discord.com.evil.com/api/webhooks/12345/" + "a" * 20, "https://discord.com/api/webhooks/1/" + "a" * 20, "", "https://discord.com/api/webhooks/12345/" + "a" * 20 + "?x=1"]
LINES = ["[10:00:00 INFO]: Done (12,345s)! For help, type \"help\"", "[10:00:00 INFO]: Done (1.0s)! For help", "[10:00:01 INFO]: Ali joined the game", "[10:00:02 INFO]: <Ali> merhaba @everyone",
         "[10:00:03 INFO]: Ali was slain by Zombie", "[10:00:03 INFO]: Veli was slain by Zombie", "[10:00:04 INFO]: Ali has made the advancement [Stone Age]",
         "[10:00:05 INFO]: Ali left the game", "[10:00:06 INFO]: Ali was slain by Zombie", "[10:00:07 INFO]: baska", "x"]


def problem(kind, text):
    p = configedit.validate(kind, text)
    return p and [p["line"], p["col"], configedit.ConfigError(p["hint"], **p.get("hint_kw", {})).args[0] if p.get("hint") else None]


def read(tag):
    with tempfile.TemporaryDirectory() as d:
        import base64
        os.makedirs(f"{d}/world/data")
        with open(f"{d}/world/data/scoreboard.dat", "wb") as f:
            f.write(base64.b64decode(nbt_bytes(tag)))
        return teams.read_teams(d)


def tree():
    with tempfile.TemporaryDirectory() as d:
        for p in TREE:
            os.makedirs(os.path.dirname(f"{d}/{p}"), exist_ok=True)
            open(f"{d}/{p}", "w").close()
        return configedit.list_configs(d)


class Config(dict):
    name = "Sunucum"

    def set(self, k, v):
        self[k] = v


def sent(code):
    """Konsol satırlarından ve kapanıştan doğan mesajlar."""
    srv = types.SimpleNamespace(hooks=[], state_hooks=[], run_id=1, crashed=code is not None, exit_code=code)
    cfg = Config(discord={"enabled": True, "url": "x", "events": {k: True for k in discord.EVENTS}})
    d, out = discord.Discord(cfg, srv), []
    d._enqueue = out.append
    for ln in LINES:
        d.on_line(ln)
    d.event("maintenance", started=True)
    d.event("maintenance", started=False)
    d.event("task", name="Gece", status="Durduruldu.")
    d.on_state("stopped")
    for p in out:
        p["embeds"][0].pop("timestamp")
    return out


BDS = """server-name=A
# Allowed values: Any string without semicolon symbol.
gamemode=survival
# Sets the game mode
# for new players.
# Allowed values: "survival", "creative", or "adventure"
force=false
b=true
# Allowed values: "true" or "false"
max-players=10
# Allowed values: Any positive integer
port=19132
# Allowed values: Integers in the range [1, 65535]
view=32
# Allowed values: Positive integer equal to 5 or greater.
threads=8
# Allowed values: Any non-negative integer, or 0 for unlimited
threshold=1
# Allowed values: 0-65535
tolerance=1.5
# some text
ratio=Disabled
# Allowed values: "Disabled" or any value in range [0.0, 1.0]
idle=30
# Allowed values: Any non-negative integer.
level=
"""


def bds():
    with tempfile.TemporaryDirectory() as d:
        p = os.path.join(d, "server.properties")
        with open(p, "w", encoding="utf-8") as f:
            f.write(BDS)
        return [[e["key"], e["value"], e["comment"], e["allowed"], e["type"], e["choices"], list(e["range"]) if e["range"] else None] for e in bedrock_props.parse(p)]


def collect():
    a, b = read(NEW)[1], read(OLD)[1]
    return {"bds": [BDS, bds()], "teams": {"files": [nbt_bytes(NEW), nbt_bytes(OLD)], "read": [read(NEW), read(OLD)], "modify": [[x["name"], x, y, teams.cmd_modify(x["name"], x, y)] for x, y in ((a, b), (b, a), (a, a))],
                      "colors": [[c, teams.COLOR_NAMES[c], teams.COLOR_HEX[c]] for c in teams.COLORS + ["reset"]],
                      "visibility": [[v, teams.VISIBILITY_NAMES[v]] for v in teams.VISIBILITY], "collision": [[v, teams.COLLISION_NAMES[v]] for v in teams.COLLISION]},
            "configs": {"yaml": [[t, problem("yaml", t)] for t in YAML], "toml": [[t, problem("toml", t)] for t in TOML], "json": [[t, problem("json", t)] for t in JSON], "tree": TREE, "list": tree()},
            "discord": {"events": [[k, n, on, discord.COLORS[k]] for k, (n, on) in discord.EVENTS.items()], "urls": [[u, discord.valid_url(u)] for u in URLS], "lines": LINES,
                        "stopped": sent(None), "crashed": sent(-1)}}
