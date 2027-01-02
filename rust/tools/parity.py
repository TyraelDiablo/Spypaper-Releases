"""Python sürümünün davranışını crates/core/tests/parity.json'a döker; Rust testleri aynı girdilerle aynı sonucu arar.

Kullanım (depo kökünden):  python3 rust/tools/parity.py
Python tarafında davranış değişince yeniden çalıştırılır.
"""
import json
import os
import sys
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(ROOT, "src"))

from core import attach, config, javaargs, server, software          # noqa: E402
from ui import i18n                                                   # noqa: E402

OUT = os.path.join(ROOT, "rust", "crates", "core", "tests", "parity.json")
DIRS = json.load(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "parity_dirs.json"), encoding="utf-8"))

JAVA = ["", "  ", "-Da=b -XX:+UseG1GC", '-Dx="a b" "-Dy=c d"', '--add-opens java.base/java.lang=ALL-UNNAMED -Dz=1',
        "--add-opens", "-Xmx4G", "-xms1g", "-XX:MaxHeapSize=1g", "-jar", "-JAR x", "foo", '"açık', "@args.txt", '""',
        r'-Dp=C:\a\b -Dq="C:\Program Files\x"', "-p -jar", "-Dş=ğ\t-Dn=1\n-Dm=2", "-Xmn512M", "-XX:InitialHeapSize=1"]
LINES = ['[12:00:00 INFO]: Done (1.0s)! For help, type "help"', '[12:00:00] [Server thread/INFO]: Done (5.1s)! For help',
         "[12:00:00] [Server thread/INFO] [minecraft/DedicatedServer]: Done (5.1s)! For help",
         "[2026-12-04 14:00:00:123 INFO] Server started.", "NO LOG FILE! - [2026-12-04 14:00:00 INFO] Server started.",
         '2013-07-01 12:00:00 [INFO] Done (3.1s)! For help, type "help"', "[12:00:00 INFO]: Stopping the server",
         "[2026-12-04 14:00:00:123 INFO] Server stop requested.", "[12:00:00] [Server thread/INFO]: Stopping server",
         "[12:00:00 INFO]: <Ali> Stopping server", "[12:00:00 INFO]: [Not Secure] <Ali> Done (1s)!",
         "[12:00:00 INFO]: [Server] Stopping server", "[12:00:00 INFO]: [Not Secure] [Server] Stopping server",
         "\x1b[32m[12:00:00 INFO]: Done (1s)!\x1b[0m", "[12:00:00 INFO]: Ali issued server command: /say Stopping server",
         "[12:00:00 WARN]: x", "[12:00:00] [Server thread/WARN]: Can't keep up!", "[12:00:00] [Worker/ERROR]: boom",
         "java.lang.NullPointerException: x", "\tat a.b.C(D.java:1)", "", "   ", "[", "[12:00:00 INFO]:",
         "[12:00:00] [RCON Listener #1/INFO]: Thread RCON Client /127.0.0.1 started",
         "[12:00:00] [Server thread/INFO]: ğüşiöçİ 日本", "ş" * 70 + " ERROR]", "[12:00:00] [main/FATAL]: x",
         "[2026-12-04 14:00:00:123 ERROR] Failed to open port", "For help, type \"help\" or \"?\""]
SECRETS = {"ai": {"api_key": "x", "model": "m", "key": 1}, "servers": [{"pin_hash": "a", "name": "n", "pin": 2,
           "discord": {"webhook": "w", "on": True}, "spinner": 1, "hash": "h", "hashes": 1, "My_Key": 3}],
           "PASSWORD": 1, "tokens": 1, "panel_auth": {}, "opinion": 1, "playit_key": "z", "keys": [1]}
CONFIGS = [
    {},
    {"theme": "okyanus", "font_scale": 1.25, "gelecek_alan": {"a": [1, 2.5, None, "ş\u2028"]}, "servers": []},
    {"servers": [{"id": "abc", "server_path": "/yok", "name": "A", "ram_max": "6G", "bilinmeyen": 1}], "last_server": "abc"},
    {"server_path": "/yok/Eski Sunucu", "jar_name": "paper.jar", "ram_max": "3G", "language": "en"},
    {"server_path": "", "language": "de"},
]
FORMAT = [("{n} oyuncu", {"n": "3"}), ("{x:.0f} {z:.1f}", {"x": 12.6, "z": 0.25}), ("{{a}} {b}", {"b": "{a}"}), ("düz", {})]


def build(root, spec):
    now = 1_700_000_000
    for name, body in spec.items():
        p = os.path.join(root, *name.split("/"))
        if name.endswith("/"):
            os.makedirs(p, exist_ok=True)
            continue
        os.makedirs(os.path.dirname(p), exist_ok=True)
        text, age = body if isinstance(body, list) else (body, 0)
        with open(p, "w", encoding="utf-8") as f:
            f.write(text)
        os.utime(p, (now - age, now - age))


def java(text):
    try:
        return {"ok": javaargs.parse(text)}
    except javaargs.JavaArgsError as e:
        return {"err": str(e)}


def detect(spec):
    with tempfile.TemporaryDirectory() as d:
        build(d, spec["files"])
        ver, soft = config.detect_version(d)
        return {"version": ver, "name": soft, "jars": config.detect_jars(d), "proxy": config.is_proxy(d),
                "modded": config.is_modded(d)}


def settings(raw):
    with tempfile.TemporaryDirectory() as d:
        p = os.path.join(d, "config.json")
        with open(p, "w", encoding="utf-8") as f:
            json.dump(raw, f, ensure_ascii=False)
        config.Settings(p)
        with open(p, encoding="utf-8") as f:
            text = f.read()
    return text


def main():
    out = {
        "defaults": {"app": config.APP_DEFAULTS, "server": config.SERVER_DEFAULTS},
        "java": [[t, java(t)] for t in JAVA],
        "lines": [[ln, server.classify_log_line(ln), server.line_phase(ln), attach.normalize(ln)] for ln in LINES],
        "secrets": [SECRETS, config.strip_secrets(SECRETS)],
        "settings": [[json.dumps(c, ensure_ascii=False), settings(c)] for c in CONFIGS],
        "detect": [[s, detect(s)] for s in DIRS],
        "neoforge": [[v, software.neoforge_mc(v)] for v in
                     ("21.1.77", "21.0.5", "20.4.80-beta", "26.1.0.5", "26.1.2.3", "26.1", "x", "21", "26.2.0.1-beta")],
        "format": [[t, {k: str(v) for k, v in kw.items()}, t.format(**kw)] for t, kw in FORMAT],
        "i18n": {c: [len(i18n.table_for(c)), i18n.table_for(c).get("Sunucu zaten çalışıyor!", "")]
                 for c, _ in i18n.LANGUAGES},
    }
    import parity2
    import parity3
    import parity4
    import parity5
    import parity6
    import parity7
    import parity8
    out.update(parity2.collect())
    out.update(parity3.collect())
    out.update(parity4.collect())
    out.update(parity5.collect())
    out.update(parity6.collect())
    out.update(parity7.collect())
    out.update(parity8.collect())
    with open(OUT, "w", encoding="utf-8") as f:
        json.dump(out, f, ensure_ascii=False, indent=1)
        f.write("\n")
    print(OUT, {k: len(v) for k, v in out.items()})


if __name__ == "__main__":
    main()
