"""Üçüncü taraf bildirimleri: programa giren bütün Rust paketleri, arayüzdeki kitaplıklar ve lisans metinleri
-> rust/legal/UCUNCU_TARAF.md. Paketler değişince yeniden çalıştırılır: python3 tools/notices.py"""
import collections
import json
import os
import re
import subprocess

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
UI = [("Preact", "MIT", "https://github.com/preactjs/preact"), ("htm", "Apache-2.0", "https://github.com/developit/htm"), ("CodeMirror 6", "MIT", "https://codemirror.net/"), ("Lucide", "ISC", "https://github.com/lucide-icons/lucide")]
NAMES = ("LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE", "COPYRIGHT")

meta = json.loads(subprocess.check_output(["cargo", "metadata", "--format-version", "1", "--locked"], cwd=HERE))
packages = {p["id"]: p for p in meta["packages"]}
nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
todo = [p["id"] for p in meta["packages"] if p["name"] in ("spypaper-headless", "spypaper-desktop")]
seen = set()
while todo:
    i = todo.pop()
    if i not in seen:
        seen.add(i)
        todo += [d["pkg"] for d in nodes[i]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
for p in meta["packages"]:
    p["license"] = p["license"] or f"bkz. {p['license_file']}"
crates = sorted((packages[i] for i in seen if packages[i]["source"]), key=lambda p: (p["name"], p["version"]))

texts = collections.OrderedDict()          # metin -> paketler
apache = None
for p in crates:
    folder = os.path.dirname(p["manifest_path"])
    places = [""] + sorted(d for d in os.listdir(folder) if "vendor" in d and os.path.isdir(os.path.join(folder, d)))  # içine alınmış C kodu
    files = sorted(os.path.join(d, f) for d in places for f in os.listdir(os.path.join(folder, d))
                   if f.upper().startswith(NAMES) and os.path.isfile(os.path.join(folder, d, f)))
    read = {f: open(os.path.join(folder, f), encoding="utf-8", errors="replace").read().replace("\r\n", "\n").strip() for f in files}
    full = [t for t in read.values() if "Apache License" in t and "Version 2.0, January 2004" in t and len(t) > 9000]
    apache = apache or next(iter(full), None)
    # iki lisanslı pakette Apache-2.0 seçilir: metni bir kez verilir, yalnızca NOTICE dosyaları eklenir
    chosen = "Apache-2.0" in p["license"] and " AND " not in p["license"]
    for f, t in read.items():
        if t in full or (chosen and not f.upper().startswith("NOTICE")) or len(t) < 40:
            continue
        texts.setdefault(re.sub(r"[ \t]+\n", "\n", t), []).append(p["name"])

out = ["# Üçüncü Taraf Bildirimleri / Third-Party Notices", "",
       "Spypaper, GNU GPL v3 ile lisanslanmış açık kaynak bir yazılımdır ve aşağıdaki açık kaynak bileşenleri kullanır. Her bileşen kendi lisansına tabidir. MPL-2.0 lisanslı paketler değiştirilmeden kullanılır; kaynak kodları tablodaki adreslerdedir.", "",
       "Spypaper is open-source software licensed under the GNU GPL v3 and uses the following open-source components. Each is subject to its own license. Packages under MPL-2.0 are used unmodified; their source code is available at the addresses below. Where a package offers a choice that includes Apache-2.0, Spypaper uses it under Apache-2.0.", "",
       "## Arayüz / User interface", "", "| Bileşen / Component | Lisans / License | Kaynak / Source |", "|---|---|---|"]
out += [f"| {n} | {lic} | {url} |" for n, lic, url in UI]
ANDROID = [("libdatachannel-java", "MPL-2.0", "https://github.com/opencollab-incubator/libdatachannel-java"), ("libdatachannel", "MPL-2.0", "https://github.com/opencollab-incubator/libdatachannel"),
           ("libjuice", "MPL-2.0", "https://github.com/paullouisageneau/libjuice"), ("usrsctp", "BSD-3-Clause", "https://github.com/sctplab/usrsctp"), ("libsrtp", "BSD-3-Clause", "https://github.com/cisco/libsrtp"),
           ("plog", "MIT", "https://github.com/SergiusTheBest/plog"), ("OpenSSL", "Apache-2.0", "https://github.com/openssl/openssl"), ("LLVM libc++", "Apache-2.0 WITH LLVM-exception", "https://github.com/llvm/llvm-project")]
commit = re.search(r"^COMMIT=(\w+)", open(os.path.join(HERE, "android", "webrtc", "build.sh"), encoding="utf-8").read(), re.M)[1]
out += ["", "## Yalnızca Android / Android only", "",
        f"Geyser'ın NetherNet kitaplığı. Değiştirilmeden derlenir / built unmodified from commit `{commit}` (`rust/android/webrtc/build.sh`).", "",
        "| Bileşen / Component | Lisans / License | Kaynak / Source |", "|---|---|---|"]
out += [f"| {n} | {lic} | {url} |" for n, lic, url in ANDROID]
with open(os.path.join(HERE, "legal", "android.txt"), encoding="utf-8") as f:
    out += ["", "```", f.read().replace("```", "'''").strip(), "```"]
out += ["", "## Rust", "", "| Paket / Package | Lisans / License | Kaynak / Source |", "|---|---|---|"]
out += [f"| {p['name']} {p['version']} | {p['license']} | {p['repository'] or 'https://crates.io/crates/' + p['name']} |" for p in crates]
with open(os.path.join(HERE, "ui", "vendor", "LICENSE.txt"), encoding="utf-8") as f:
    ui = f.read().strip()
with open(os.path.join(HERE, "..", "src", "legal", "UCUNCU_TARAF.md"), encoding="utf-8") as f:
    lucide = re.search(r"## [^\n]*Lucide[^\n]*\n(.*?)(?=\n## |\Z)", f.read(), re.S).group(1).strip()
out += ["", "## Preact, htm, CodeMirror", "", "```", ui, "```", "", "## Lucide", "", lucide, "", "## Apache License 2.0", "", "```", apache, "```"]
for t, names in sorted(texts.items(), key=lambda x: x[1][0]):
    out += ["", "## " + ", ".join(dict.fromkeys(names)), "", "```", t.replace("```", "'''"), "```"]
path = os.path.join(HERE, "legal", "UCUNCU_TARAF.md")
with open(path, "w", encoding="utf-8") as f:
    f.write("\n".join(out) + "\n")
print(path, len(crates), "paket", len(texts), "metin", os.path.getsize(path) // 1024, "KB")
