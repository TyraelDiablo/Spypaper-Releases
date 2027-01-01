"""parity.json'ın ikinci bölümü: log olayları, güvenli mod, görevler, bakım, oyuncu iletileri, Tehlikeli Bölge.
parity.py tarafından çağrılır."""
import json
import os
import tempfile
import zipfile
from datetime import date, datetime, timedelta

from core import App, config, danger, files, logwatch, maintenance, playermsg, safemode, scheduler

LOG = """[23:50:00] [Server thread/INFO]: Starting minecraft server version 26.4.1
[23:50:05] [Server thread/INFO]: Done (4.8s)! For help, type "help"
[23:51:00] [Server thread/INFO]: Ali joined the game
[23:51:10 INFO]: <Ali> merhaba ğüşİ
[23:51:12] [Server thread/INFO]: [Not Secure] <Ayşe Nur> selam
[23:52:00] [Server thread/INFO]: System chat: Veli_2 joined the game
[23:52:30] [Server thread/INFO]: Ali was slain by Zombie
[23:52:31] [Server thread/INFO]: Mehmet was slain by Zombie
[23:53:00] [Server thread/INFO]: Ali has made the advancement [Stone Age]
[23:53:01] [Server thread/INFO]: Veli_2 has completed the challenge [Uneasy Alliance]
[23:54:00] [Server thread/INFO]: Ali issued server command: /tp 0 0 0
[23:58:00] [Server thread/WARN]: Can't keep up! Is the server overloaded? Running 5023ms or 100 ticks behind
bu satırın saati yok
\tat java.base/x.y(Z.java:1)
[00:03:00] [Server thread/INFO]: Ali left the game
[00:04:00] [Server thread/ERROR]: Encountered an unexpected exception
[00:04:30] [Worker-Main-1/WARN]: bir uyarı
[00:03:58] [Server thread/INFO]: saat biraz geri
[17Nov2026 00:20:00.123] [Server thread/INFO] [minecraft/DedicatedServer]: Cem joined the game
[2026-11-26 01:00:00:123 INFO] Player connected: Uzun Ad, xuid: 123, pfid: 1
[2026-11-26 01:30:00:123 INFO] Player disconnected: Uzun Ad, xuid: 123, pfid: 1
[02:00:00] [Server thread/INFO]: Stopping the server
[02:00:01] [Server thread/INFO]: Stopping server
[02:10:00 INFO]: Done (1,5s)! For help
[02:11:00 INFO]: Cem joined the game
[25:61:00 INFO]: geçersiz saat değil mi
[2026-11-26 03:00:00 INFO] Server started.
[03:05:00 INFO]: *Steve joined the game
[03:06:00 INFO]: .Bedrock_Ali joined the game
[03:07:00 INFO]: *Steve fell from a high place
[03:08:00 INFO]: Kısa joined the game
""".replace("[25:61:00 INFO]: geçersiz saat değil mi\n", "")       # Python burada hata verir, Rust satırı atlar

CMDS = ["stop", "/stop", "minecraft:stop", "say hi", "tp @a 0 0 0", "tp Ali 0 0 0", "GIVE @e[type=x] a", "ban-ip 1.1.1.1", "",
        "  /op Ali", "effect give @p x", "xp add @a 5", "gamemode creative @allx", "lp user", "list", "execute as @a run x"]

T = lambda s: datetime.fromisoformat(s)                                # noqa: E731
TASKS = [
    {}, {"action": "yok", "mode": "yok", "time": "25:99", "every": 1, "days": [6, 0, 0, 9, "3", -1]},
    {"id": "a1", "enabled": 0, "name": "x" * 80, "action": "backup", "mode": "interval", "every": "90", "ek": [1]},
    {"id": "a2", "time": "7:5", "days": [], "every": 99999}, {"id": "a3", "time": "bozuk", "countdown": 0, "message": "ğ" * 300},
    {"id": "a4", "mode": "interval", "every": 7, "action": "announce", "message": "selam", "enabled": True},
    {"id": "a5", "mode": "weekly", "days": [4], "time": "23:59", "action": "stop"}, {"id": "a6", "every": None, "name": None},
]
SPANS = [("2026-12-31T23:58:30", "2027-01-01T00:10:00"), ("2027-01-01T03:59:59", "2027-01-01T04:00:00"),
         ("2027-01-01T04:00:00", "2027-01-01T04:00:01"), ("2027-01-01T00:00:00", "2027-01-04T05:00:00"),
         ("2027-03-28T02:30:00", "2027-03-28T04:30:00"), ("2027-01-01T10:00:00", "2027-01-01T10:00:00")]
PLANS = [{}, {"enabled": True}, {"enabled": True, "days": [0, 2, 4], "time": "23:50", "duration": 60}, {"enabled": 1, "days": []},
         {"enabled": True, "days": ["5"], "time": "x", "duration": "1", "backup": 0},
         {"enabled": True, "days": [0, 1, 2, 3, 4, 5, 6], "time": "04:00", "duration": 5000}]
NOWS = ["2027-01-01T00:20:00", "2027-01-01T23:49:59", "2027-01-02T04:00:00", "2027-01-04T04:30:00", "2026-12-31T23:59:59"]


def iso(t):
    return t.isoformat(timespec="seconds") if t else None


def ev(e):
    return [iso(e.time), e.kind, e.player, e.text, e.raw]


def logs():
    lines = LOG.splitlines()
    end = date(2027, 1, 2)
    events, _ = logwatch.parse_lines(lines, end)
    now = T("2027-01-02T04:00:00")
    tl, online = logwatch.online_timeline(events)
    return {"lines": lines, "end": str(end), "events": [ev(e) for e in events], "now": iso(now),
            "timeline": [[iso(t), n] for t, n in tl], "online": sorted(online), "sessions": logwatch.sessions(events, now),
            "hourly": logwatch.hourly_counts(events, end)}


def history():
    """Arşivler + latest.log: günlük özet ve oyuncu geçmişi. Günler bugüne göre (Python 'bugün'ü kendisi alır)."""
    today = date.today()
    arch = {3: "[10:00:00 INFO]: Ali joined the game\n[11:30:00 INFO]: Ali left the game\n[12:00:00 INFO]: Can joined the game\n"
               "[12:05:00 INFO]: Can drowned\n",
            2: "[23:30:00 INFO]: ALI joined the game\n[00:15:00 INFO]: ALI left the game\n", 40: "[10:00:00 INFO]: Ali joined the game\n"}
    latest = "[00:30:00 INFO]: Ali joined the game\n[00:45:00 INFO]: Stopping server\n"
    import gzip
    now = datetime.combine(today, datetime.min.time()) + timedelta(hours=1)
    with tempfile.TemporaryDirectory() as d:
        os.makedirs(d + "/logs")
        for ago, text in arch.items():
            with gzip.open(f"{d}/logs/{today - timedelta(days=ago)}-1.log.gz", "wt", encoding="utf-8") as f:
                f.write(text)
        with open(d + "/logs/latest.log", "w", encoding="utf-8") as f:
            f.write(latest)
        w = logwatch.LogWatcher(d)
        w.poll()
        days = [[(today - a).days, p, j, x] for a, p, j, x in w.daily_history(7)]
        h = w.player_history("ali", 30, now)
        rel = lambda t: int((now - t).total_seconds()) if t else None  # noqa: E731
        return {"archives": [[k, v] for k, v in arch.items()], "latest": latest, "days": days,
                "sessions": [[rel(a), rel(b)] for a, b in h["sessions"]], "week": h["week"], "period": h["month"], "hours": h["hours"]}


def occurrences():
    out = []
    for raw in TASKS:
        t = scheduler.normalize(raw)
        spans = [[a, b, [iso(x) for x in scheduler.occurrences(t, T(a), T(b))]] for a, b in SPANS]
        out.append([raw, t if raw.get("id") else {k: v for k, v in t.items() if k != "id"}, spans,
                    [[n, iso(scheduler.next_run(t, T(n)))] for n in NOWS]])
    return out


def windows():
    return [[p, maintenance.normalize_schedule(p),
             [[n, [iso(x) for x in maintenance.next_window(p, T(n)) or []]] for n in NOWS]] for p in PLANS]


# ------------------------------------------------------------------ klasör senaryoları
U1, U2 = "11111111-2222-3333-4444-555555555555", "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee"


def world(lv, tag, nested):
    f = {f"{lv}/level.dat": tag, f"{lv}/region/r.0.0.mca": tag, f"{lv}/region/r.2.-3.mca": tag, f"{lv}/entities/r.0.0.mca": tag,
         f"{lv}/playerdata/{U1}.dat": tag, f"{lv}/playerdata/{U2}.dat": tag, f"{lv}/stats/{U1}.json": tag}
    n, e = (f"{lv}/DIM-1", f"{lv}/DIM1") if nested else (f"{lv}_nether/DIM-1", f"{lv}_the_end/DIM1")
    f[f"{n}/region/r.0.0.mca"] = f[f"{n}/region/r.-1.0.mca"] = f[f"{e}/region/r.0.0.mca"] = tag
    return f


BASE = {"server.properties": "motd=x\nlevel-seed=123\nlevel-name=hayat\n", "server.jar": "", "plugins/a.jar": "p"}
NEW = {"hayat/region/r.9.9.mca": "yeni"}
SCENES = [(f"{'iç içe' if nested else 'ayrı'}: {name}", nested, op, kw) for nested in (False, True) for name, op, kw in (
    ("overworld sıfırla", "reset", {"dims": ["overworld"]}), ("nether sıfırla, seed kalsın", "reset", {"dims": ["nether"], "seed_mode": "keep"}),
    ("hepsi, özel seed", "reset", {"dims": ["end", "nether", "overworld"], "seed_mode": "custom", "seed": " 42 "}),
    ("oyuncular", "players", {}), ("tam geri yükleme", "restore", {}), ("yalnız nether", "partial", {"parts": ["nether"]}),
    ("yalnız overworld", "partial", {"parts": ["overworld"]}), ("bir oyuncu", "partial", {"parts": ["players"], "players": [U1.replace("-", "").upper()]}),
    ("bütün oyuncular", "partial", {"parts": ["players"]}), ("alan", "partial", {"parts": ["area"], "area": ["overworld", 1100, -1500, 20]}),
    ("nether alanı", "partial", {"parts": ["area"], "area": ["nether", -1, 0, 0]}), ("end + oyuncular", "partial", {"parts": ["end", "players"]}))]


def put(root, tree):
    for k, v in tree.items():
        p = os.path.join(root, *k.split("/"))
        os.makedirs(os.path.dirname(p), exist_ok=True)
        with open(p, "w", encoding="utf-8", newline="") as f:
            f.write(v)


def tree_of(root):
    out = {}
    for r, _, fs in os.walk(root):
        for f in fs:
            rel = os.path.relpath(os.path.join(r, f), root).replace(os.sep, "/")
            if not rel.startswith("backups/"):
                with open(os.path.join(r, f), encoding="utf-8") as h:
                    out[rel] = h.read()
    return dict(sorted(out.items()))


def app_in(d):
    return App(config.Settings(os.path.join(d, "config.json")).add_server(os.path.join(d, "s"), "x"))


def scene(nested, op, kw):
    with tempfile.TemporaryDirectory() as d:
        sp = os.path.join(d, "s")
        now = {**BASE, **world("hayat", "simdi", nested), **NEW}
        put(sp, now)
        old = world("hayat", "yedek", nested)
        os.makedirs(sp + "/backups")
        with zipfile.ZipFile(sp + "/backups/y.zip", "w") as z:
            for k, v in old.items():
                z.writestr(k, v)
        a = app_in(d)
        if op == "reset":
            danger.reset_world(a, **kw)
        elif op == "players":
            danger.reset_players(a)
        elif op == "restore":
            danger.restore_backup(a, "y.zip")
        else:
            kw = {**kw, "parts": set(kw["parts"]), "area": tuple(kw["area"]) if "area" in kw else None}
            danger.restore_partial(a, "y.zip", **kw)
        return {"before": now, "backup": old, "after": tree_of(sp)}


WL = '[{"uuid": "%s", "name": "Ali"}]' % U1
MAINT = [("whitelist kapalı", {"server.properties": "motd=Eski MOTD\nwhite-list=false\n", "whitelist.json": WL}, None),
         ("whitelist açık, bakımda ekleme", {"server.properties": "white-list=true\nmotd=\\u00a7aRenkli\n", "whitelist.json": WL},
          '[{"uuid": "%s", "name": "Ali"}, {"uuid": "%s", "name": "Can"}]' % (U1, U2)),
         ("dosyalar yok", {"eula.txt": "x"}, None), ("motd yok", {"server.properties": "a=b\n"}, '[{"name": "Yeni"}]'),
         ("bedrock", {"bedrock_server": "", "bedrock_server.exe": "", "server.properties": "server-name=Adım\nallow-list=false\n",
                      "allowlist.json": '[{"name": "Uzun Ad", "xuid": "12"}]'}, None)]


def maint(tree, added):
    with tempfile.TemporaryDirectory() as d:
        sp = os.path.join(d, "s")
        put(sp, tree)
        a = app_in(d)
        a.maintenance.enable(backup=False)
        during = tree_of(sp)
        if added:
            name = "allowlist.json" if "allowlist.json" in tree else "whitelist.json"
            put(sp, {name: added})
        a.maintenance.disable()
        return {"during": during, "after": tree_of(sp), "state": a.config.get("maintenance_state")}


def collect():
    tr = lambda s: s                                                    # noqa: E731
    texts = list(playermsg.MESSAGES.values()) + ["serbest metin"]
    return {
        "log": logs(), "history": history(),
        "safemode": [[c, safemode.command_root(c), [list(safemode.check(i, c)) for i in range(4)]] for c in CMDS],
        "pin": [["1234", safemode.hash_pin("1234")], ["ğüşİ", safemode.hash_pin("ğüşİ")]],
        "tasks": occurrences(), "plans": windows(),
        "messages": [[k, v] for k, v in playermsg.MESSAGES.items()], "tellraw": [[t, json.loads(playermsg.tellraw(t, tr))] for t in texts],
        "danger": [[n, op, kw, scene(nested, op, kw)] for n, nested, op, kw in SCENES],
        "maintenance": [[n, t, add, maint(t, add)] for n, t, add in MAINT],
    }
