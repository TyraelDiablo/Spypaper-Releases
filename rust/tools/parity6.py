"""Altıncı bölüm: konsol önerileri."""
from core import commands

INPUTS = ["", "g", "gam", "gamemode", "/give", "give ", "give A", "give Ali ", "give Ali dia", "give Ali minecraft:dia", "give Ali x ",
          "tp ", "tp Ali ~ ~", "tp Ali ~ ~ ~", "tp Ali ~ ~ ~ ", "tp Ali ", "title Ali ", "title Ali times 1 ", "effect give Ali s", "effect ", "gamerule do", "gamerule keep",
          "time set ", "time ", "say merhaba d", "execute in ", "execute in the_n", "yok ", "whitelist add ", "weather rain ", "worldborder set 10 ", "fill 1 2 3 4 5 ",
          "xp add Ali 5 ", "setblock ~ ~ ~ st", "locate ", "allow", "ability Ali ", "mobevent ", "structure save a ", "@", "GIVE ", "summon w", "enchant Ali pr", "  ", "tell  Ali "]


def one(text, edition):
    r = commands.suggest(text, {"players": ["Ali", "Veli"], "items": ["minecraft:diamond", "minecraft:stone", "minecraft:diorite"], "edition": edition})
    h = r["hint"]
    return [r["items"], h and [h[0], [h[0][a:b] for a, b in h[1]]]]


def collect():
    return {"suggest": [[e, t, one(t, e)] for e in ("java", "bedrock") for t in INPUTS]}
