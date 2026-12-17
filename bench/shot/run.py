"""Benchmark `sculta shot`: time each stage and compare the frames with saved references.

    python bench/shot/run.py [--sculta PATH] [--threads N] [--reference]

Builds the models (models.sculta) and their textures into target/bench-shot, renders
shot.json there with --timings, then compares every frame with bench/shot/ref. With
--reference it writes the references instead, shading every sub-frame in full
("shading": "full"), the slow and exact path that faster code is measured against.
Only the Python standard library is used.
"""
import argparse
import json
import os
import struct
import subprocess
import sys
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(os.path.dirname(HERE))
EXE = ".exe" if os.name == "nt" else ""


def png(path, w, h, pixel):
    """Write an 8-bit RGB PNG; pixel(x, y) returns three ints in 0..255."""
    rows = b"".join(b"\0" + bytes(c for x in range(w) for c in pixel(x, y)) for y in range(h))
    chunk = lambda kind, data: struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)
    with open(path, "wb") as f:
        f.write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
                + chunk(b"IDAT", zlib.compress(rows, 6)) + chunk(b"IEND", b""))


def noise(x, y, s):
    """Cheap repeatable value noise in 0..1 on a 256-texel tile."""
    def h(i, j):
        v = (i * 374761393 + j * 668265263 + s * 2246822519) & 0xFFFFFFFF
        v = ((v ^ (v >> 13)) * 1274126177) & 0xFFFFFFFF
        return (v & 0xFFFF) / 65535.0
    x0, y0 = int(x) % 256, int(y) % 256
    fx, fy = x - int(x), y - int(y)
    a, b = h(x0, y0) + (h(x0 + 1, y0) - h(x0, y0)) * fx, h(x0, y0 + 1) + (h(x0 + 1, y0 + 1) - h(x0, y0 + 1)) * fx
    return a + (b - a) * fy


def textures(out):
    """Painted planks with grime: base colour, roughness, metallic and a normal map, 256 px."""
    os.makedirs(out, exist_ok=True)
    n = 256
    grime = [[noise(x / 16, y / 16, 1) * 0.6 + noise(x / 4, y / 4, 2) * 0.4 for x in range(n)] for y in range(n)]
    plank = lambda y: (y // 32) % 2
    png(os.path.join(out, "mesh_crate_paint_baseColor.png"), n, n, lambda x, y: (
        int(150 - 60 * grime[y][x] - 20 * plank(y)), int(120 - 50 * grime[y][x] - 15 * plank(y)), int(80 - 40 * grime[y][x])))
    png(os.path.join(out, "mesh_crate_paint_roughness.png"), n, n, lambda x, y: (int(120 + 120 * grime[y][x]),) * 3)
    png(os.path.join(out, "mesh_crate_paint_metallic.png"), n, n, lambda x, y: (0, 0, 0))
    # Grooves between planks, as a tangent-space normal map (+Y up).
    png(os.path.join(out, "mesh_crate_paint_normal.png"), n, n, lambda x, y: (
        128, 128 + (60 if y % 32 == 0 else -60 if y % 32 == 31 else 0), 235))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--sculta", default=os.path.join(REPO, "target", "release", "sculta" + EXE))
    ap.add_argument("--threads", default="1")
    ap.add_argument("--reference", action="store_true")
    a = ap.parse_args()
    work = os.path.join(REPO, "target", "bench-shot")
    os.makedirs(work, exist_ok=True)
    subprocess.run([a.sculta, "eval", "--strict", "--scene", "--out", os.path.join(work, "models.glb"),
                    os.path.join(HERE, "models.sculta")], check=True, stdout=subprocess.DEVNULL)
    textures(os.path.join(work, "tex"))
    shot = json.load(open(os.path.join(HERE, "shot.json")))
    shot["root"] = work
    if a.reference:
        shot["shading"] = "full"
    path = os.path.join(work, "shot.json")
    json.dump(shot, open(path, "w"))
    ref = os.path.join(HERE, "ref", "f_%04d.png")
    out = ref if a.reference else os.path.join(work, "frames", "f_%04d.png")
    cmd = [a.sculta, "shot", path, "-o", out, "--threads", a.threads, "--timings"]
    if not a.reference:
        cmd += ["--compare", ref]
    sys.exit(subprocess.run(cmd).returncode)


if __name__ == "__main__":
    main()
