"""parity.json'ın üçüncü bölümü: oyun dili, log çevirisi, panel doğrulaması, TPS, oyuncu verileri, Java, sunucu yazılımı.
parity.py tarafından çağrılır. Dil dosyaları burada uydurulmuştur; Mojang'ın dosyaları repoya girmez."""
import base64
import gzip
import io
import json
import os
import tempfile
from datetime import datetime

import nbtlib
from nbtlib import Byte, Compound, Double, Float, Int, IntArray, List, Long, Short, String

from core import auth, javamgr, logtrans, perf, perfhist, players, software, updater
from ui import i18n

EN = {
    "death.attack.zap": "%1$s was zapped by %2$s", "death.attack.zap.item": "%1$s was zapped by %2$s using %3$s",
    "death.fell": "%s fell badly", "multiplayer.player.joined": "%s joined the game", "multiplayer.player.left": "%s left the game",
    "chat.type.advancement.task": "%s has made the advancement %s", "chat.type.admin": "[%s: %s]", "commands.thing.set": "Set thing of %s to %s",
    "commands.pair": "%s%s", "commands.fixed": "Nothing changed at all", "multiplayer.disconnect.zzz": "You were too sleepy",
    "entity.minecraft.zapper": "Zapper", "item.minecraft.stick_of_zap": "Stick of Zap", "block.minecraft.odd_block": "Odd Block",
    "item.minecraft.stick_of_zap.desc": "x", "advancements.a.b.title": "First Zap", "advancements.a.b.description": "Zap!",
    "enchantment.minecraft.zap": "Zap", "enchantment.minecraft.mending": "Mending", "enchantment.level.2": "II",
    "trim_pattern.minecraft.wavy": "Wavy Trim", "trim_material.minecraft.goo": "Goo Material", "argument.broken": "Broken %s argument here",
}
TR = {
    "death.attack.zap": "%2$s, %1$s adlı oyuncuyu çarptı", "death.attack.zap.item": "%2$s, %3$s ile %1$s adlı oyuncuyu çarptı",
    "death.fell": "%s kötü düştü", "multiplayer.player.joined": "%s oyuna katıldı", "chat.type.advancement.task": "%s, %s gelişimini yaptı",
    "chat.type.admin": "[%s: %s]", "commands.thing.set": "%s eşyasının değeri %s oldu", "commands.fixed": "Hiçbir şey değişmedi",
    "multiplayer.disconnect.zzz": "Çok uykuluydun", "entity.minecraft.zapper": "Çarpıcı", "item.minecraft.stick_of_zap": "Çarpma Çubuğu",
    "advancements.a.b.title": "İlk Çarpma", "enchantment.minecraft.zap": "Çarpma", "trim_pattern.minecraft.wavy": "Dalgalı Süsleme",
}
MSGS = [
    "Ali was zapped by Zapper", "Ali was zapped by Zapper using [Stick of Zap]", "Ali was zapped by Zapper using Zapper using x", "Ali fell badly",
    " fell badly", "Ayşe ğ fell badly", "Ali joined the game", "System chat: Ali joined the game", "Ali left the game",
    "Ali has made the advancement [First Zap]", "Ali has made the advancement [Bilinmez]", "[Ali: Set thing of Odd Block to 3]",
    "[Ali: bir eklenti iletisi]", "[Eklenti] Ali joined the game", "[minecraft] Ali joined the game", "[net.minecraft.x] Saved the game",
    "[Not Secure] <Ali> Ali joined the game", "Nothing changed at all", "You were too sleepy", "Broken x argument here", "Saved the game",
    'Done (4.812s)! For help, type "help"', "Stopping server", "There are 2 of a max of 20 players online: Ali, Can",
    "Can't keep up! Is the server overloaded? Running 5023ms or 100 ticks behind", "Ali issued server command: /tp 0 0", "Initialized 1 plugin",
    "Ali lost connection: You were too sleepy", "Ali lost connection: Disconnected", "Running Java 21 (OpenJDK 64-Bit; x) on Linux 5 (amd64)",
    "Bilinmeyen bir satır", "", "Loaded 7 recipes", "[a] [b] c", "Downloading mojang_1.21.jar", "[]", "%s", "{0}",
]
LINES = ["[12:00:00] [Server thread/INFO]: Ali joined the game", "[12:00:00 INFO]: Saved the game", "[2026-11-26 22:48:52:003 INFO] Server started.",
         "[17Nov2026 00:20:00.123] [Server thread/INFO] [minecraft/DedicatedServer]: Ali left the game", "Applying patches", "[12:00:00 INFO]: <Ali> Saved the game",
         "\x1b[31m[12:00:00 INFO]: Saved the game", "[12:00:00 INFO]:"]


def game_lang(d, code):
    os.makedirs(d + "/Translation")
    for n, t in (("en_us", EN), ("TR_TR", TR)):
        with open(f"{d}/Translation/{n}.json", "w", encoding="utf-8") as f:
            json.dump(t, f, ensure_ascii=False)
    tr = players.Translations()
    tr.load(d, code)
    return tr


def translator(tr, ui):
    i18n.load(ui)
    x = logtrans.LogTranslator(tr, i18n.t)
    x.ui_lang = lambda: ui
    return x


def logs():
    out = {"en": EN, "tr": TR, "cases": []}
    for code, ui in (("tr_tr", "tr"), ("tr_tr", "de"), ("en_us", "en"), ("de_de", "de"), ("en_us", "tr")):
        with tempfile.TemporaryDirectory() as d:
            tr = game_lang(d, code)
            x = translator(tr, ui)
            out["cases"].append({"code": code, "ui": ui, "status": tr.status, "messages": [[m, x.message(m)] for m in MSGS],
                                 "lines": [[m, x.line(m)] for m in LINES], "titles": [[m, x.title(m)] for m in ("First Zap", "[Zapper]", "yok")],
                                 "items": [[i, tr.item_name(i)] for i in ("minecraft:stick_of_zap", "odd_block", "music_disc_11", "tnt", "a_bC_2d")],
                                 "enchants": [[e, n, tr.ench_name(e, n)] for e in ("zap", "mending", "yeni_buyu") for n in (0, 1, 2, 7)],
                                 "trim": tr.trim_text("wavy", "goo") + tr.trim_text("yok", "x"),
                                 "search": [[q, n, tr.search_items(q, n)] for q, n in (("", 9), ("ZAP", 9), ("odd", 9), ("", 1), ("çubuğu", 5))]})
    i18n.load("tr")
    return out


# ------------------------------------------------------------------ panel doğrulaması
class Mem:
    def __init__(self):
        self.d = {}

    def get(self, k):
        return self.d.get(k)

    def set(self, k, v):
        self.d[k] = v


def doors():
    """Python'un yazdığı ayarla Rust aynı cevapları doğru/yanlış bulmalı."""
    secret = "JBSWY3DPEHPK3PXP"
    now = 1_800_000_010
    code = auth.totp(secret, now)
    old, far = auth.totp(secret, now - 30), auth.totp(secret, now - 90)
    codes = ["ABCD-EFGH", "2345-67AB"]
    sets = [((), ("password",), ("question",), ("totp",), ("password", "question"), ("password", "totp"), ("question", "totp"),
             ("password", "question", "totp"))]
    tries = [("", "", ""), ("sifre123", "", ""), ("yanlis", "", ""), ("", "  İSTANBUL  ııı ", ""), ("", "ankara", ""), ("sifre123", "", code),
             ("", "istanbul iii", code[:3] + " " + code[3:]), ("sifre123", "", old), ("sifre123", "", far), ("sifre123", "istanbul iii", "abcd efgh"),
             ("", "", code), ("", "", "ABCDEFGX"), ("sifre123", "", "000000")]
    out = []
    for on in sets[0]:
        m = Mem()
        c = auth.cfg(m)
        if "password" in on:
            c["password"] = auth.hash_pin("sifre123")
        if "question" in on:
            c["question"] = {"q": "x", "a": auth.hash_answer("İstanbul\tIıi")}
        auth.save(m, c)
        if "totp" in on:
            auth.setup_totp(m, secret, codes)
        stored = json.loads(json.dumps(m.get("panel_auth")))
        res = []
        for t in tries:
            auth.save(m, json.loads(json.dumps(stored)))
            real, auth.time = auth.time, type("T", (), {"time": staticmethod(lambda: now), "strftime": auth.time.strftime})
            try:
                ok, err = auth.check(m, *t)
            finally:
                auth.time = real
            res.append([t, ok, err, len((m.get("panel_auth")["totp"] or {}).get("recovery", []))])
        out.append([stored, res])
    words = ["Straße", "ΟΔΟΣ", "ﬁ x", "İIıi", "ÇĞ  Ş", "ẞ", "Ａ１", "Ёлка"]
    return {"now": now, "sets": out, "answers": [[w, auth.hash_answer(w)] for w in words],
            "totp": [[s, t, auth.totp(s, t)] for s in (secret, "gezd gnbv gy3t qojq gezd gnbv gy3t qojq") for t in (59, 1111111109, 20000000000)],
            "uri": [[a, auth.otpauth_uri(secret, a)] for a in ("2027-01-01 10.30", "ğ/ü:~x")]}


# ------------------------------------------------------------------ TPS
REPLIES = [
    ["[12:00:00 INFO]: TPS from last 1m, 5m, 15m: 19.98, 20.0, *20.0", "[12:00:00 INFO]: Server tick times (avg/min/max) from last 5s, 10s, 1m:",
     "[12:00:00 INFO]: ◴ 4.1/2.0/9.9, 4.0/2.0/10.0, 4.2/1.9/20.5"],
    ["[12:00:00 INFO]: §6TPS from last 5s, 1m, 5m, 15m: §a*20.0, §a20.0"], ["[12:00:00 INFO]: TPS from last 1m, 5m, 15m: 20,0, 19,5, 18,1"],
    ["[12:00:00] [Server thread/INFO]: The game is running normally", "[12:00:00] [Server thread/INFO]: Target tick rate: 20.0 per second.",
     "[12:00:00] [Server thread/INFO]: Average time per tick: 62.5ms (Target: 50.0ms)", "[12:00:00] [Server thread/INFO]: Percentiles: P50: 1.0ms P95: 2.0ms P99: 3.0ms. Sample: 100"],
    ["[12:00:00 INFO]: Average time per tick: 0.0ms (Target: 50.0ms)"],
    ["[12:00:00] [Server thread/INFO] [minecraft/DedicatedServer]: Dim minecraft:overworld (minecraft:overworld): Mean tick time: 1.1 ms. Mean TPS: 20.000",
     "[12:00:00] [Server thread/INFO] [minecraft/DedicatedServer]: Overall: Mean tick time: 2.345 ms. Mean TPS: 20.500"],
    ["[12:00:00] [Server thread/INFO]: Overworld: 20.000 TPS (1.5 ms/tick)", "[12:00:00] [Server thread/INFO]: Overall: 18.250 TPS (54.8 ms/tick)"],
    ["[12:00:00 INFO]: Unknown or incomplete command, see below for error", "[12:00:00 INFO]: tick query<--[HERE]"],
    ["[12:00:00 INFO]: <Ali> TPS from last 1m: 5", "[12:00:00 INFO]: Ali joined the game"],
]
SOFT = ["Paper", "Folia", "Spigot", "Forge", "NeoForge", "Bedrock", "Bedrock Preview", "Vanilla", "Fabric", ""]
VERS = ["", "1.16.5", "1.20.2", "1.20.3", "1.21", "26.1", "26.4.1"]


class FakeServer:
    def __init__(self):
        self.line_filters, self.send_hooks, self.run_id = [], [], 0


def tps():
    out = []
    for lines in REPLIES:
        m = perf.PerfMonitor(None, FakeServer())
        m._until = datetime.now().timestamp() + 100
        hidden = [m.filter(x) for x in lines]
        m._finish()
        s = m.samples[-1][1:] if m.samples else None
        out.append([lines, hidden, s])
    return {"replies": out, "probes": [[s, v, perf.probes_for(s, v)] for s in SOFT for v in VERS]}


def perf_csv():
    with tempfile.TemporaryDirectory() as d:
        a = type("A", (), {"config": type("C", (), {"server_path": d})})()
        h = perfhist.PerfHistory(a)
        rows = [("2026-12-31T23:58:30", 19.987, 4.126, 2048.6, 12.34, 3), ("2027-01-01T00:01:00", None, None, None, None, None),
                ("2027-01-01T00:02:00", 12.5, 80.0, 4000.0, 99.9, 0), ("2027-01-01T05:00:00", 20.0, 1.0, 1.0, 1.0, 1)]
        for t, *v in rows:
            h.write(datetime.fromisoformat(t), *v)
        text = {}
        for n in sorted(os.listdir(perfhist.folder(d))):
            with open(os.path.join(perfhist.folder(d), n), encoding="utf-8") as f:
                text[n] = f.read()
        now = datetime(2027, 1, 1, 1, 0)
        got = h.load(24, now)
        return {"rows": rows, "files": text, "load": [[t.isoformat(), [v[k] for k in perfhist.FIELDS]] for t, v in got],
                "summary": perfhist.summary(got, "tps"), "worst": [r[0].isoformat() for r in perfhist.worst_moments(got, 1)]}


# ------------------------------------------------------------------ oyuncular
def nbt_bytes(c, gz=True):
    b = io.BytesIO()
    nbtlib.File(c).write(b)
    return base64.b64encode(gzip.compress(b.getvalue(), mtime=0) if gz else b.getvalue()).decode()


def it(slot, iid, n=1, **kw):
    return Compound({"Slot": Byte(slot), "id": String(iid), "count": Int(n), **kw})


def old(slot, iid, n=1, **kw):
    return Compound({"Slot": Byte(slot), "id": String(iid), "Count": Byte(n), **kw})


NEW = Compound({
    "XpLevel": Int(30), "XpP": Float(0.5), "Health": Float(17.5), "foodLevel": Int(19), "AbsorptionAmount": Float(4), "playerGameType": Int(1),
    "Dimension": String("minecraft:the_nether"), "Pos": List[Double]([Double(10.26), Double(64), Double(-3.14)]), "Rotation": List[Float]([Float(90.04), Float(-10)]),
    "LastDeathLocation": Compound({"dimension": String("minecraft:the_end"), "pos": IntArray([1, -2, 3])}),
    "equipment": Compound({"head": Compound({"id": String("minecraft:turtle_helmet"), "count": Int(1)}),
                           "chest": Compound({"id": String("minecraft:iron_chestplate"), "count": Int(1), "components": Compound({
                               "minecraft:trim": Compound({"pattern": String("minecraft:wavy"), "material": String("minecraft:goo")}), "minecraft:damage": Int(7)})}),
                           "offhand": Compound({"id": String("minecraft:shield"), "count": Int(1)})}),
    "Inventory": List[Compound]([
        it(3, "minecraft:stick_of_zap", 64), it(0, "minecraft:diamond_sword", components=Compound({
            "minecraft:enchantments": Compound({"minecraft:zap": Int(5), "minecraft:mending": Int(1)}), "minecraft:custom_name": String("Kılıç"),
            "minecraft:unbreakable": Compound({}), "minecraft:lore": List[String]([String("x")]), "minecraft:repair_cost": Int(3)})),
        it(35, "minecraft:book", components=Compound({"minecraft:stored_enchantments": Compound({"levels": Compound({"minecraft:zap": Int(2)}), "show_in_tooltip": Byte(0)}),
                                                      "minecraft:custom_name": Compound({"text": String("Nesne ad")}), "minecraft:dyed_color": Int(255)})),
        it(9, "mymod:gear", 2, components=Compound({"minecraft:dyed_color": Compound({"rgb": Int(16711680)}), "minecraft:custom_name": String('{"text":"a","extra":[{"text":"b"}]}')}))]),
    "EnderItems": List[Compound]([it(5, "minecraft:odd_block", 3)]),
})
OLD = Compound({
    "XpLevel": Int(3), "XpP": Float(1.5), "Health": Short(20), "foodLevel": Int(5), "playerGameType": Int(0), "Dimension": Int(-1),
    "Pos": List[Double]([Double(1), Double(2), Double(3)]), "bukkit": Compound({"lastKnownName": String("Eskiçağ"), "lastPlayed": Long(5)}),
    "Inventory": List[Compound]([
        old(103, "minecraft:leather_helmet", tag=Compound({"display": Compound({"Name": String('"Şapka"'), "color": Int(5)}), "Damage": Int(3), "Unbreakable": Byte(1)})),
        old(100, "minecraft:diamond_boots", tag=Compound({"Enchantments": List[Compound]([Compound({"id": String("minecraft:zap"), "lvl": Short(4)}), Compound({"id": String("x")})])})),
        old(-106, "minecraft:torch", 12), old(8, "minecraft:enchanted_book", tag=Compound({"StoredEnchantments": List[Compound]([Compound({"id": String("minecraft:mending"), "lvl": Short(1)})])})),
        old(8, "minecraft:stone", 5)]),
})
MOB = Compound({"ArmorItems": List[Compound]([Compound({"id": String("minecraft:iron_boots"), "Count": Byte(1)}), Compound({}), Compound({}), Compound({"id": String("minecraft:iron_helmet"), "Count": Byte(1)})]),
                "HandItems": List[Compound]([Compound({}), Compound({"id": String("minecraft:bow"), "Count": Byte(1)})])})
P1, P2, P3, P4 = ("069a79f4-44e9-4726-a5be-fca90e38aaf5", "11111111-2222-3333-8444-555555555555", "aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee", "0e0e0e0e-0e0e-4e0e-8e0e-0e0e0e0e0e0e")


def item(r):
    return None if r is None or not r.item_id else {
        "id": r.item_id, "name": r.name, "count": r.count, "enchants": r.enchants, "stored": r.stored, "trim": r.trim, "custom_name": r.custom_name,
        "damage": r.damage, "color": r.color, "unbreakable": r.unbreakable, "extra": r.extra}


def player_data():
    logs_ = f"[10:00:00 INFO]: UUID of player Loglu is {P3}\n[10:00:01 INFO]: Can joined the game\n"
    dats = {P1: nbt_bytes(NEW), P2: nbt_bytes(OLD), P3: nbt_bytes(MOB, False), players.offline_uuid("Can"): nbt_bytes(Compound({}))}
    stats = {"stats": {"minecraft:custom": {"minecraft:play_time": 7201, "minecraft:deaths": 2, "minecraft:jump": 9, "minecraft:mob_kills": 4, "minecraft:walk_one_cm": 1234}}}
    with tempfile.TemporaryDirectory() as d:
        game_lang(d, "tr_tr")
        for s in ("hayat/playerdata", "hayat/stats", "hayat/players/advancements", "logs"):
            os.makedirs(f"{d}/{s}")
        put = {"server.properties": "level-name=hayat\n", "logs/latest.log": logs_, f"hayat/stats/{P1}.json": json.dumps(stats),
               "usercache.json": json.dumps([{"name": "Notch", "uuid": P1.replace("-", "").upper()}, {"name": ""}, {"uuid": P4}])}
        for k, v in put.items():
            with open(f"{d}/{k}", "w", encoding="utf-8") as f:
                f.write(v)
        for u, b in dats.items():
            with open(f"{d}/hayat/playerdata/{u}.dat", "wb") as f:
                f.write(base64.b64decode(b))
        s = players.PlayerService(d)
        s.translations.load(d, "tr_tr")
        lst = s.list_players(["Can"])
        out = []
        for p in lst:
            x = s.details(p)
            out.append({"name": p.name, "uuid": p.uuid, "online": p.online, "xp": [x.xp_level, x.xp_progress], "health": [x.health, x.absorption, x.food],
                        "mode": x.gamemode, "armor_points": x.armor_points, "inventory": [[int(r.slot), item(r)] for r in x.inventory],
                        "armor": [item(r) for r in x.armor], "offhand": item(x.offhand), "ender": [[int(r.slot), item(r)] for r in x.ender],
                        "pos": x.pos, "death": x.last_death, "rot": x.rot})
        st = s.stats(lst[[p.name for p in lst].index("Notch")])
        st.pop("last_seen")
    ids = ["diamond_sword", "netherite_chestplate", "turtle_helmet", "elytra", "stick", "golden_hoe", "leather_boots", "stone_helmet", "x_sword"]
    names = ["Ali", "Ali_1", ".Bedrock Ali", "a b", "*Bot"]
    return {"files": put, "dats": dats, "players": out, "stats": st, "durability": [[i, players.max_durability(i)] for i in ids],
            "armor": [[x, players.armor_points(x)] for x in ([], ["iron_helmet", "minecraft:diamond_boots"], ["netherite_helmet", "netherite_chestplate", "netherite_leggings", "netherite_boots", "turtle_helmet"])
                      if not any(":" in i for i in x)],
            "offline": [[n, players.offline_uuid(n)] for n in ("Notch", "Ayşe", "")], "account": [[u, players.account_type(u)] for u in (P1, P2, players.offline_uuid("x"), "x")],
            "commands": [[n, [players.build_command(players.PLAYER_COMMANDS[k], n) for k in ("heal", "feed", "starve", "kill", "spawn")],
                          players.give_command(n, "stone", 5), players.tp_death_command(n, ("minecraft:overworld", 1, -2, 3)), players.tp_to_player_command(n, "Can")] for n in names],
            "list": [[x, sorted(players.parse_list_output(x) or []) or None] for x in ("There are 2 of a max of 20 players online: Can, Ali", "x")]}


def random_tp():
    pts = [(10, -20), (300, 400), (-5, 0)]
    seq = iter([v for p in pts for v in p])
    real, players.random = players.random, type("R", (), {"randint": staticmethod(lambda a, b: next(seq))})
    try:
        return [pts, players.random_tp_commands("a b", tries=3)]
    finally:
        players.random = real


# ------------------------------------------------------------------ Java ve yazılım
JARS = ["paper-1.21.4-232.jar", "server-1.20.1.jar", "mc.26.1.jar", "fabric-server-mc.1.21.11-loader.0.16.9-launcher.1.0.1.jar", "spigot.jar", "a1.20.jar", "craft_1.8.jar",
        "x-26.4.1-y.jar", "libraries/net/neoforged/neoforge/21.1.77/win_args.txt", "1.16.5.jar", "mod-10.2.jar"]
OWN = JARS + ["purpur-1.21-5.jar", "folia-1.20.6-3.jar", "minecraft_server.1.21.4.jar", "velocity-3.4.0-SNAPSHOT-500.jar", "libraries/net/minecraftforge/forge/1.20.1-47.3.0/unix_args.txt",
              "forge-1.16.5-36.2.34.jar", "forge-1.12.2-14.23.5.2859-universal.jar", "PAPER-1.21.4-9.JAR", "libraries\\net\\neoforged\\neoforge\\26.1.2.3\\win_args.txt", ""]
H64, H40 = "ab" * 32, "cd" * 20
PAGES = {
    "https://fill.papermc.io/v3/projects/paper": {"versions": {"1.21": ["1.21.4", "1.21", "1.21.10", "1.21.11-rc1"], "26.4": ["26.4.1", "26.4"], "1.8": ["1.8.8"]}},
    "https://fill.papermc.io/v3/projects/folia": {"versions": {"1.21": ["1.21.4"]}},
    "https://fill.papermc.io/v3/projects/velocity": {"versions": {"3": ["3.3.0-SNAPSHOT", "3.4.0-SNAPSHOT", "3.1.0"]}},
    "https://fill.papermc.io/v3/projects/paper/versions/1.21.4/builds": [
        {"id": 231, "channel": "STABLE", "downloads": {"server:default": {"url": "https://x/231.jar", "name": "paper-1.21.4-231.jar", "checksums": {"sha256": H64}, "size": 5}}},
        {"id": 232, "channel": "STABLE", "downloads": {"server:default": {"url": "https://x/232.jar", "name": "paper-1.21.4-232.jar", "checksums": {"sha256": H64}, "size": 6}}},
        {"id": 240, "channel": "ALPHA", "downloads": {}}],
    "https://fill.papermc.io/v3/projects/paper/versions/26.4.1/builds": [
        {"id": 3, "channel": "ALPHA", "downloads": {"server:default": {"url": "https://x/3.jar", "checksums": {"sha256": H64}, "size": 7}}}],
    "https://fill.papermc.io/v3/projects/paper/versions/9.9/builds": [], "https://fill.papermc.io/v3/projects/paper/versions/8.8/builds": {"ok": False, "message": "yok"},
    "https://fill.papermc.io/v3/projects/folia/versions/1.21.4/builds": {"builds": [{"id": 9, "channel": "BETA", "downloads": {"server:default": {"url": "https://x/f.jar", "name": "folia.jar"}}}]},
    "https://api.purpurmc.org/v2/purpur": {"versions": ["1.20.6", "1.21", "1.21.1", "x"]},
    "https://api.purpurmc.org/v2/purpur/1.21": {"builds": {"latest": "2300", "all": []}}, "https://api.purpurmc.org/v2/purpur/1.20.6": {"builds": {}},
    "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json": {"versions": [
        {"id": "26w01a", "type": "snapshot", "url": "https://p/s.json"}, {"id": "26.4.1", "type": "release", "url": "https://p/a.json"}, {"id": "1.0", "type": "release", "url": "https://p/b.json"}]},
    "https://p/a.json": {"downloads": {"server": {"url": "https://p/server.jar", "sha1": H40, "size": 9}}}, "https://p/b.json": {"downloads": {"client": {}}},
    "https://meta.fabricmc.net/v2/versions/game": [{"version": "26w01a", "stable": False}, {"version": "26.4.1", "stable": True}, {"version": "1.14", "stable": True}],
    "https://meta.fabricmc.net/v2/versions/loader": [{"version": "0.18.0-beta", "stable": False}, {"version": "0.17.3", "stable": True}],
    "https://meta.fabricmc.net/v2/versions/installer": [{"version": "1.1.0", "stable": False}],
    "https://files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json": {"promos": {
        "1.20.1-latest": "47.4.0", "1.20.1-recommended": "47.3.0", "1.21-latest": "51.0.1", "1.7.10_pre4-latest": "10.12.2.1149"}},
    "https://maven.minecraftforge.net/net/minecraftforge/forge/1.20.1-47.3.0/forge-1.20.1-47.3.0-installer.jar.sha1": H40,
    "https://maven.neoforged.net/releases/net/neoforged/neoforge/maven-metadata.xml":
        "<metadata><versioning><versions>" + "".join(f"<version>{v}</version>" for v in ("21.1.77", "21.1.100", "21.1.101-beta", "21.0.5-beta", "26.1.0.5", "0.25w14craftmine.3-beta", "20.4.80-beta"))
        + "</versions></versioning></metadata>",
    "https://maven.neoforged.net/releases/net/neoforged/neoforge/21.1.100/neoforge-21.1.100-installer.jar.sha1": H40 + "  neoforge.jar",
}
ASK = [("paper", "1.21.4", False), ("paper", "26.4.1", False), ("paper", "26.4.1", True), ("paper", "9.9", True), ("paper", "8.8", False), ("paper", "7.7", False), ("folia", "1.21.4", False),
       ("purpur", "1.21", False), ("purpur", "1.20.6", False), ("vanilla", "26.4.1", False), ("vanilla", "1.0", False), ("vanilla", "5.5", False), ("fabric", "26.4.1", False),
       ("forge", "1.20.1", False), ("forge", "1.21", False), ("forge", "1.5", False), ("neoforge", "1.21.1", False), ("neoforge", "1.21", False), ("neoforge", "1.99", False)]


def soft():
    def page(url, contact, timeout=0):
        if url not in PAGES:
            raise updater.UpdateError("{host} adresine bağlanılamadı: {e}", host=url.split("/")[2], e="HTTP 404 Not Found")
        return PAGES[url]
    paper_err = updater._get_json

    def js(url, contact):
        v = page(url, contact)
        if isinstance(v, dict) and v.get("ok") is False:
            raise updater.UpdateError("PaperMC hatası: {e}", e=v["message"])
        return v
    updater._get_json, real_text = js, software._get_text
    software._get_text = page
    try:
        lists = [[k, software.list_versions(k)] for k in ("paper", "folia", "velocity", "purpur", "vanilla", "fabric", "forge", "neoforge")]
        builds = []
        for k, v, ex in ASK:
            try:
                b = software.latest_build(k, v, experimental=ex)
                got = {x: b.get(x) or "" for x in ("label", "url", "name", "sha256", "sha1")}
                got.update(beta=bool(b.get("beta")), size=b.get("size") or 0)
            except updater.NoStableBuild as e:
                got = {"experimental": str(e)}
            except updater.UpdateError as e:
                got = {"error": str(e)}
            builds.append([k, v, ex, got])
    finally:
        updater._get_json, software._get_text = paper_err, real_text
    with tempfile.TemporaryDirectory() as d:
        return {"pages": PAGES, "versions": lists, "builds": builds, "installed": [[j, software.current(d, j)] for j in OWN if j],
                "jar_versions": [[j, javamgr.mc_version(d, j)] for j in JARS],
                "required": [[v, javamgr.required_java(v), javamgr.recommended(javamgr.required_java(v))] for v in
                             ("1.8.9", "1.16.5", "1.17", "1.17.1", "1.18", "1.20.4", "1.20.5", "1.21", "1.21.11", "26.1", "26.4.1", "27.1", "", "x", "3.4.0-SNAPSHOT")]}


def collect():
    return {"gamelang": logs(), "auth": doors(), "perf": tps(), "perfhist": perf_csv(), "players": player_data(), "random_tp": random_tp(), "software": soft()}
