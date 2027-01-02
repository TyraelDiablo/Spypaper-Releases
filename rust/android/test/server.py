"""Panelden sahte sunucuyu açıp kapatır; Dashboard'daki süreyi denetler. Kullanım: server.py ADRES KOD KLASÖR ADIM

Adımlar: ilk (aç, kapat, yeniden aç), olduruldu (süreç öldürüldükten sonra), bagli (Spypaper yeniden açıldıktan sonra)."""
import json
import sys
import time
import urllib.request

base, code, folder, step = sys.argv[1:]
cookie = ""


def post(path, body):
    global cookie
    head = {"Content-Type": "application/json", "X-Spypaper": "1", "Cookie": cookie}
    with urllib.request.urlopen(urllib.request.Request(base + path, json.dumps(body).encode(), head), timeout=30) as r:
        cookie = (r.headers.get("Set-Cookie") or cookie).split(";")[0]
        return json.load(r)


def call(method, **args):
    r = post("/api/" + method, args)
    assert "ok" in r, (method, r)
    return r["ok"]


def server():
    return next((s for s in call("servers") if s["path"] == folder), None)


def wait(state):
    for _ in range(60):
        if server()["state"] == state:
            return
        time.sleep(0.5)
    raise SystemExit(f"HATA: sunucu {state} olmadı: {server()['state']}")


def dashboard():
    d = call("server.dashboard", server=server()["id"])
    print(step, {k: d[k] for k in ("up_since", "up_seconds", "online")})
    return d


def closed():
    d = dashboard()
    assert d["up_since"] is None and d["up_seconds"] is None and d["online"] == 0, "kapalı sunucunun süresi sayıyor"


def opened(limit):
    d = dashboard()
    assert d["up_since"] and 0 <= d["up_seconds"] < limit and d["online"] == 1, "çalışma süresi yanlış"
    assert d["feed"][0][0] >= d["up_since"], ("sunucunun saati panelinkinden farklı", d["feed"][0], d["up_since"])


post("/login", {"code": code})
if step == "ilk":
    call("add", path=folder, name="Deneme")
    id_ = server()["id"]
    call("server.start", server=id_, any_java=True)
    wait("running")
    time.sleep(3)
    opened(60)
    call("server.stop", server=id_)
    wait("stopped")
    closed()
    call("server.start", server=id_, any_java=True)
    wait("running")
elif step == "olduruldu":
    wait("stopped")
    closed()
    call("server.start", server=server()["id"], any_java=True)
    wait("running")
else:
    call("server.open", server=server()["id"])
    wait("running")
    opened(600)
