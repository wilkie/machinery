#!/usr/bin/env python3
"""Fetch krom's (Peter Lemon's) N64 CPU tests for `targets/n64/n64_test.rs` into media/cache/krom-n64.

The tests are public domain (the Unlicense), but each built cartridge holds, in its first 4 KB, the
console's boot code, which is Nintendo's. That part is not fetched: only the bytes from 1000h on (the
test's own program, which the boot code would copy to memory), and the picture each test is to show,
which is turned into plain red, green and blue bytes (NAME.rgb, 640 by 480) for the harness to compare
with. Run with -I; it reads what it fetched as data only.

    python3 -I research/n64/krom.py [DIRECTORY [PART...]]

PART: a directory of the collection's CPUTest (CPU by default; CP0, CP1, Exceptions), taken with
all beneath it.
"""
import json, os, struct, sys, urllib.request, zlib

TREE = "https://api.github.com/repos/PeterLemon/N64/git/trees/master?recursive=1"
RAW = "https://raw.githubusercontent.com/PeterLemon/N64/master"

def get(url, first=None):
    r = urllib.request.Request(url, headers={"User-Agent": "curl"})
    if first is not None:
        r.add_header("Range", f"bytes={first}-")
    with urllib.request.urlopen(r, timeout=60) as f:
        if first is not None and f.status != 206:
            raise SystemExit(f"{url}: the server sent the whole file, which is not wanted")
        return f.read()

def rgb(png):
    """A PNG (8 bits a channel, RGB or RGBA or a palette, not interlaced) as RGB bytes, with its size."""
    assert png[:8] == b"\x89PNG\r\n\x1a\n"
    at, data, pal = 8, b"", None
    while at < len(png):
        n, kind = struct.unpack(">I4s", png[at:at + 8])
        body = png[at + 8:at + 8 + n]
        if kind == b"IHDR":
            w, h, depth, colour, _, _, lace = struct.unpack(">IIBBBBB", body)
            assert depth == 8 and lace == 0 and colour in (2, 3, 6), (depth, colour, lace)
        elif kind == b"PLTE":
            pal = body
        elif kind == b"IDAT":
            data += body
        at += 12 + n
    bpp = {2: 3, 3: 1, 6: 4}[colour]
    raw, stride, out, prev = zlib.decompress(data), w * bpp, bytearray(), bytearray(w * bpp)
    for y in range(h):
        f, line = raw[y * (stride + 1)], bytearray(raw[y * (stride + 1) + 1:(y + 1) * (stride + 1)])
        for i in range(stride):
            a = line[i - bpp] if i >= bpp else 0
            b, c = prev[i], (prev[i - bpp] if i >= bpp else 0)
            if f == 1: line[i] = (line[i] + a) & 255
            elif f == 2: line[i] = (line[i] + b) & 255
            elif f == 3: line[i] = (line[i] + (a + b) // 2) & 255
            elif f == 4:
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                line[i] = (line[i] + (a if pa <= pb and pa <= pc else b if pb <= pc else c)) & 255
        prev = line
        for x in range(w):
            px = line[x * bpp:(x + 1) * bpp]
            out += pal[px[0] * 3:px[0] * 3 + 3] if colour == 3 else px[:3]
    return w, h, bytes(out)

def tests(parts, kept):
    """Every test under the parts named: a cartridge with a picture of its name beside it. (One
    request for the whole collection's list of files, and that kept in `kept`: the service
    allows few an hour.)"""
    if not os.path.exists(kept):
        os.makedirs(os.path.dirname(kept), exist_ok=True)
        open(kept, "wb").write(get(TREE))
    tree = json.loads(open(kept, "rb").read())["tree"]
    paths = {t["path"] for t in tree if t["type"] == "blob"}
    for path in sorted(paths):
        # (A part is a directory of the processor's tests, or with a slash before it one of the collection's.)
        if not path.endswith(".N64") or not any(path.startswith(p[1:] + "/" if p[0] == "/" else f"CPUTest/{p}/") for p in parts):
            continue
        if path[:-4] + ".png" in paths:
            yield path[:-4]
        else:
            print(f"{path}: no picture beside it; left")

def main():
    here = os.path.dirname(os.path.abspath(__file__))
    out = sys.argv[1] if len(sys.argv) > 1 else os.path.join(here, "..", "..", "..", "media", "cache", "krom-n64")
    os.makedirs(out, exist_ok=True)
    # (The tests' two fonts, by which the harness finds PASS and FAIL on a screen.)
    for font in ["FontGreen8x8.bin", "FontRed8x8.bin"]:
        open(os.path.join(out, font), "wb").write(get(f"{RAW}/CPUTest/CPU/ADD/{font}"))
    for test in tests(sys.argv[2:] or ["CPU"], os.path.join(os.path.abspath(out), "..", "krom-tree", "tree.json")):
        name = os.path.basename(test)
        if os.path.exists(os.path.join(out, name + ".body")):
            continue
        body = get(f"{RAW}/{test}.N64", first=0x1000)
        w, h, dots = rgb(get(f"{RAW}/{test}.png"))
        open(os.path.join(out, name + ".body"), "wb").write(body)
        open(os.path.join(out, name + ".rgb"), "wb").write(struct.pack("<II", w, h) + dots)
        print(f"{name}: {len(body)} bytes of program, a picture of {w} by {h}")

main()
