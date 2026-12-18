"""Make bend_painted.glb from bend.glb: the arm turns white and gets COLOR_0 (green below the elbow, blue
above), the tip a material whose base colour and emissive maps are a PNG inside the .glb.

    python paint_bend.py   (run in this folder)
"""
import json
import struct
import zlib

b = open("bend.glb", "rb").read()
jl = struct.unpack("<I", b[12:16])[0]
j = json.loads(b[20:20 + jl])
bin_at = 20 + jl
bl = struct.unpack("<I", b[bin_at:bin_at + 4])[0]
blob = bytearray(b[bin_at + 8:bin_at + 8 + bl])


def view(data, target=None):
    while len(blob) % 4:
        blob.append(0)
    v = {"buffer": 0, "byteOffset": len(blob), "byteLength": len(data)}
    if target:
        v["target"] = target
    blob.extend(data)
    j["bufferViews"].append(v)
    return len(j["bufferViews"]) - 1


def accessor(data, ctype, count, kind, normalized=False):
    a = {"bufferView": view(data, 34962), "componentType": ctype, "count": count, "type": kind}
    if normalized:
        a["normalized"] = True
    j["accessors"].append(a)
    return len(j["accessors"]) - 1


def png(w, h, rgb):
    rows = b"".join(b"\0" + bytes(rgb) * w for _ in range(h))
    chunk = lambda k, d: struct.pack(">I", len(d)) + k + d + struct.pack(">I", zlib.crc32(k + d) & 0xFFFFFFFF)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))


# Arm: a colour per vertex from its height (glTF is y-up; the elbow is at y = 1).
arm = j["meshes"][0]["primitives"][0]
pa = j["accessors"][arm["attributes"]["POSITION"]]
pv = j["bufferViews"][pa["bufferView"]]
start = pv.get("byteOffset", 0) + pa.get("byteOffset", 0)
ys = [struct.unpack_from("<3f", blob, start + 12 * i)[1] for i in range(pa["count"])]
cols = b"".join(bytes([0, 255, 0, 255]) if y < 1.0 else bytes([0, 0, 255, 255]) for y in ys)
arm["attributes"]["COLOR_0"] = accessor(cols, 5121, pa["count"], "VEC4", normalized=True)
j["materials"][arm["material"]]["pbrMetallicRoughness"]["baseColorFactor"] = [1.0, 1.0, 1.0, 1.0]  # COLOR_0 multiplies it

# Tip: UVs at the middle of a yellow image, used for both its base colour and its glow.
tip = j["meshes"][2]["primitives"][0]
n = j["accessors"][tip["attributes"]["POSITION"]]["count"]
tip["attributes"]["TEXCOORD_0"] = accessor(struct.pack("<2f", 0.5, 0.5) * n, 5126, n, "VEC2")
j["images"] = [{"name": "yellow", "mimeType": "image/png", "bufferView": view(png(4, 4, (255, 220, 0)))}]
j["textures"] = [{"source": 0}]
j["materials"].append({
    "name": "lamp",
    "pbrMetallicRoughness": {"baseColorTexture": {"index": 0}, "metallicFactor": 0.0, "roughnessFactor": 0.5},
    "emissiveTexture": {"index": 0},
    "emissiveFactor": [1.0, 1.0, 1.0],
})
tip["material"] = len(j["materials"]) - 1

while len(blob) % 4:
    blob.append(0)
j["buffers"][0]["byteLength"] = len(blob)
js = json.dumps(j, separators=(",", ":")).encode()
js += b" " * (-len(js) % 4)
out = struct.pack("<4sII", b"glTF", 2, 12 + 8 + len(js) + 8 + len(blob))
out += struct.pack("<I4s", len(js), b"JSON") + js + struct.pack("<I4s", len(blob), b"BIN\0") + bytes(blob)
open("bend_painted.glb", "wb").write(out)
