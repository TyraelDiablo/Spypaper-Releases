"""Bir jar'daki ya da klasördeki libdatachannel-java'nın yerel yöntemleri: "Sınıf.ad(tür)dönüş", sıralı.

Android'e derlenen dosya yalnızca bu liste birebir aynıysa kullanılabilir (Rust'taki karşılığı: core/src/webrtc.rs).
Kullanım: surface.py JAR|KLASÖR"""
import struct
import sys
import zipfile
from pathlib import Path

PACKAGE = "tel/schich/libdatachannel/"
SIZE = {3: 4, 4: 4, 5: 8, 6: 8, 7: 2, 8: 2, 9: 4, 10: 4, 11: 4, 12: 4, 15: 3, 16: 2, 17: 4, 18: 4, 19: 2, 20: 2}


def natives(data):
    u2 = lambda at: struct.unpack_from(">H", data, at)[0]  # noqa: E731
    text, at, i, count = {}, 10, 1, u2(8)
    while i < count:
        tag = data[at]
        if tag == 1:
            size = u2(at + 1)
            text[i] = data[at + 3:at + 3 + size].decode("utf-8", "replace")
            at += 3 + size
        else:
            at += 1 + SIZE[tag]
        i += 2 if tag in (5, 6) else 1  # long ve double iki yer kaplar
    at += 6
    at += 2 + 2 * u2(at)
    for part in range(2):  # alanlar, yöntemler
        total, at = u2(at), at + 2
        for _ in range(total):
            flags, name, kind, attributes = struct.unpack_from(">HHHH", data, at)
            at += 8
            for _ in range(attributes):
                at += 6 + struct.unpack_from(">I", data, at + 2)[0]
            if part and flags & 0x0100:
                yield text[name] + text[kind]


def classes(path):
    if path.is_dir():
        for f in path.rglob("*.class"):
            yield f.relative_to(path).as_posix(), f.read_bytes()
    else:
        with zipfile.ZipFile(path) as z:
            for n in z.namelist():
                if n.startswith(PACKAGE) and n.endswith(".class"):
                    yield n, z.read(n)


def surface(path):
    out = [f"{n[len(PACKAGE):-6]}.{m}" for n, data in classes(path) if n.startswith(PACKAGE) for m in natives(data)]
    return "".join(f"{x}\n" for x in sorted(out))


if __name__ == "__main__":
    sys.stdout.write(surface(Path(sys.argv[1])))
