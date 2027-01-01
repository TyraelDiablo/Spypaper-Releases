"""src/ui/icons/*.svg (Lucide, ISC) -> ui/icons.js. İkon eklenince: python3 rust/tools/gen_icons.py"""
import glob
import json
import os
import re

HERE = os.path.dirname(os.path.abspath(__file__))
out = {}
for p in sorted(glob.glob(os.path.join(HERE, "..", "..", "src", "ui", "icons", "*.svg"))):
    with open(p, encoding="utf-8") as f:
        body = re.search(r"<svg[^>]*>(.*)</svg>", f.read(), re.S).group(1)
    out[os.path.basename(p)[:-4]] = re.sub(r"\s+", " ", re.sub(r"<!--.*?-->", "", body, flags=re.S)).strip()
with open(os.path.join(HERE, "..", "ui", "icons.js"), "w", encoding="utf-8", newline="\n") as f:
    f.write("// tools/gen_icons.py üretir. Lucide ikonları (ISC lisansı, src/ui/icons/LICENSE.txt).\nexport default ")
    f.write(json.dumps(out, indent=0, ensure_ascii=False) + ";\n")
print(len(out))
