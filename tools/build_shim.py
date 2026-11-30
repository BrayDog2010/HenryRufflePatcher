"""Rebuilds src/shim.abc (the compiled replacement classes) from shim/scripts/**/*.as.

Needs Java and JPEXS FFDec (https://github.com/jindrapetrik/jpexs-decompiler).
Usage:  python tools/build_shim.py path/to/ffdec-cli.jar

How it works: FFDec's command line can only *replace* existing classes, so we first
write a tiny SWF with empty placeholder classes (one per .as file), let FFDec compile
the real sources over them, and then copy the resulting ABC block into src/shim.abc.
"""
import os
import struct
import subprocess
import sys
import tempfile
import zlib

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SCRIPTS = os.path.join(ROOT, "shim", "scripts")
OUT = os.path.join(ROOT, "src", "shim.abc")


# Fixed class order, so rebuilding gives a byte-identical src/shim.abc.
# New .as files are added after these automatically.
ORDER = [
    ("rfix", "Pack"), ("rfix", "Store"), ("rfix", "Base64"),
    ("rfix.filesystem", "File"), ("rfix.filesystem", "FileMode"), ("rfix.filesystem", "FileStream"),
    ("rfix.desktop", "NativeApplication"), ("rfix", "Loader"), ("rfix", "LazyContent"),
    ("rfix", "LoadingOverlay"), ("rfix", "GameFiles"),
    ("rfix", "GameBtB"), ("rfix", "GameEtP"), ("rfix", "GameStD"), ("rfix", "GameItA"),
]


def classes():
    """(package, name) for every .as file under shim/scripts, in ORDER first."""
    found = []
    for d, _, files in os.walk(SCRIPTS):
        for f in files:
            if f.endswith(".as"):
                pkg = os.path.relpath(d, SCRIPTS).replace(os.sep, ".")
                found.append(("" if pkg == "." else pkg, f[:-3]))
    return [c for c in ORDER if c in found] + sorted(c for c in found if c not in ORDER)


def u30(v):
    out = bytearray()
    while True:
        b = v & 0x7F
        v >>= 7
        if v:
            out.append(b | 0x80)
        else:
            out.append(b)
            return bytes(out)


def placeholder_swf(cls):
    """A minimal AS3 SWF with one empty class per entry (one script each)."""
    strings, nss, mns = [], [], []

    def sidx(x):
        if x not in strings:
            strings.append(x)
        return strings.index(x) + 1

    def ns(name):
        key = (0x16, sidx(name))
        if key not in nss:
            nss.append(key)
        return nss.index(key) + 1

    def qn(pkg, name):
        key = (ns(pkg), sidx(name))
        if key not in mns:
            mns.append(key)
        return mns.index(key) + 1

    obj = qn("", "Object")
    methods, bodies, instances, klasses, scripts = [], [], [], [], []

    def body(code, ms, ls, isd, msd):
        methods.append(None)
        bodies.append((len(methods) - 1, ms, ls, isd, msd, bytes(code)))
        return len(methods) - 1

    for i, (pkg, name) in enumerate(cls):
        cname = qn(pkg, name)
        iinit = body([0xD0, 0x30, 0xD0, 0x49, 0x00, 0x47], 1, 1, 0, 1)  # super(); return
        cinit = body([0xD0, 0x30, 0x47], 1, 1, 0, 1)
        instances.append((cname, obj, iinit))
        klasses.append(cinit)
        sinit = body([0xD0, 0x30, 0x65, 0x00, 0x60] + list(u30(obj)) + [0x30, 0x60] + list(u30(obj)) + [0x58] + list(u30(i)) + [0x1D, 0x68] + list(u30(cname)) + [0x47], 2, 1, 0, 3)
        scripts.append((sinit, cname, i))

    a = bytearray([16, 0, 46, 0]) + u30(0) + u30(0) + u30(0)
    a += u30(len(strings) + 1)
    for x in strings:
        b = x.encode()
        a += u30(len(b)) + b
    a += u30(len(nss) + 1)
    for k, n in nss:
        a += bytes([k]) + u30(n)
    a += u30(0)
    a += u30(len(mns) + 1)
    for n, nm in mns:
        a += bytes([0x07]) + u30(n) + u30(nm)
    a += u30(len(methods))
    for _ in methods:
        a += u30(0) + u30(0) + u30(0) + bytes([0])
    a += u30(0)
    a += u30(len(instances))
    for cname, sup, iinit in instances:
        a += u30(cname) + u30(sup) + bytes([0x01]) + u30(0) + u30(iinit) + u30(0)
    for cinit in klasses:
        a += u30(cinit) + u30(0)
    a += u30(len(scripts))
    for sinit, cname, ci in scripts:
        a += u30(sinit) + u30(1) + u30(cname) + bytes([4]) + u30(0) + u30(ci)
    a += u30(len(bodies))
    for mi, ms, ls, isd, msd, code in bodies:
        a += u30(mi) + u30(ms) + u30(ls) + u30(isd) + u30(msd) + u30(len(code)) + code + u30(0) + u30(0)

    def tag(code, data):
        return struct.pack("<HI", (code << 6) | 0x3F, len(data)) + data

    doabc = struct.pack("<I", 1) + b"rfix\0" + bytes(a)
    rect = bytes([0x78, 0x00, 0x05, 0x5F, 0x00, 0x00, 0x0F, 0xA0, 0x00])
    body_ = rect + struct.pack("<HH", 24 << 8, 1) + tag(69, struct.pack("<I", 0x08)) + tag(82, doabc) + tag(1, b"") + tag(0, b"")
    return b"FWS" + bytes([32]) + struct.pack("<I", 8 + len(body_)) + body_


def first_doabc2(swf):
    d = swf[8:] if swf[:3] == b"FWS" else zlib.decompress(swf[8:])
    p = (5 + (d[0] >> 3) * 4 + 7) // 8 + 4
    while p < len(d):
        h = struct.unpack_from("<H", d, p)[0]
        p += 2
        code, ln = h >> 6, h & 0x3F
        if ln == 0x3F:
            ln = struct.unpack_from("<I", d, p)[0]
            p += 4
        if code == 82:
            return d[p:p + ln]
        p += ln
        if code == 0:
            break
    raise SystemExit("no ABC block in FFDec's output")


def main():
    if len(sys.argv) != 2:
        raise SystemExit(__doc__)
    jar = sys.argv[1]
    cls = classes()
    with tempfile.TemporaryDirectory() as tmp:
        carrier = os.path.join(tmp, "carrier.swf")
        built = os.path.join(tmp, "shim.swf")
        with open(carrier, "wb") as f:
            f.write(placeholder_swf(cls))
        subprocess.run(["java", "-jar", jar, "-importScript", carrier, built, SCRIPTS], check=True)
        with open(built, "rb") as f:
            abc = first_doabc2(f.read())
    with open(OUT, "wb") as f:
        f.write(abc)
    print(f"wrote {OUT}: {len(cls)} classes, {len(abc)} bytes")


if __name__ == "__main__":
    main()
