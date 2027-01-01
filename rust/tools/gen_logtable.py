"""src/core/logtrans_table.py ve logtrans.SERVER_MSGS -> crates/core/src/logtable.json (Rust'a gömülür).
Python tablosu değişince: python3 rust/tools/gen_logtable.py"""
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "..", "src"))
from core import logtrans, logtrans_table as T  # noqa: E402

OUT = os.path.join(HERE, "..", "crates", "core", "src", "logtable.json")
rows = [[rx.pattern, tpl, []] for rx, tpl in logtrans.SERVER_MSGS] + [[rx, tpl, list(again)] for rx, tpl, again in T._RAW]
with open(OUT, "w", encoding="utf-8", newline="\n") as f:
    f.write('{"loggers": %s,\n"logger_prefixes": %s,\n"rows": [\n' % (json.dumps(sorted(T.CORE_LOGGERS)),
                                                                     json.dumps(list(T.CORE_LOGGER_PREFIXES))))
    f.write(",\n".join(json.dumps(r, ensure_ascii=False) for r in rows) + "\n]}\n")
print(len(rows))
