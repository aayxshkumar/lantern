"""Generate the Box test font: every printable ASCII glyph is a solid 1em
square sitting from the descender to the ascender, space and no-break space
are empty, every advance is exactly 1em. Ascent 0.8em, descent 0.2em.

With text in this font, Chrome's line boxes and text widths depend only on
font-size, so lantern can be compared with Chrome box for box.

    python3 tools/fontgen.py tools/box.ttf
"""
import struct
import sys

UPEM, ASC, DESC = 1000, 800, 200


def checksum(data):
    data += b"\0" * (-len(data) % 4)
    return sum(struct.unpack(">%dI" % (len(data) // 4), data)) & 0xFFFFFFFF


def square_glyph():
    pts = [(0, -DESC), (0, ASC), (UPEM, ASC), (UPEM, -DESC)]  # clockwise
    g = struct.pack(">hhhhh", 1, 0, -DESC, UPEM, ASC)
    g += struct.pack(">HH", 3, 0) + bytes([0x01] * 4)
    x = y = 0
    xs = ys = b""
    for px, py in pts:
        xs += struct.pack(">h", px - x)
        ys += struct.pack(">h", py - y)
        x, y = px, py
    return g + xs + ys


def cmap():
    # format 4: 0x20 -> 2 (empty), 0x21..0x7E -> 1 (square, through the
    # glyph id array, since idDelta alone maps a range to consecutive ids),
    # 0xA0 -> 2, then the 0xFFFF terminator
    segs = [(0x20, 0x20), (0x21, 0x7E), (0xA0, 0xA0), (0xFFFF, 0xFFFF)]
    n = len(segs)
    ends = b"".join(struct.pack(">H", e) for _, e in segs)
    starts = b"".join(struct.pack(">H", s) for s, _ in segs)
    deltas = struct.pack(">hhhh", 2 - 0x20, 0, 2 - 0xA0, 1)
    ranges = struct.pack(">HHHH", 0, (n - 1) * 2, 0, 0)
    glyph_ids = struct.pack(">%dH" % (0x7E - 0x21 + 1), *([1] * (0x7E - 0x21 + 1)))
    sr = 2 * (1 << (n.bit_length() - 1))
    es = n.bit_length() - 1
    body = (struct.pack(">HHHH", n * 2, sr, es, n * 2 - sr) + ends + b"\0\0" + starts
            + deltas + ranges + glyph_ids)
    sub = struct.pack(">HHH", 4, 6 + len(body), 0) + body
    return struct.pack(">HHHHI", 0, 1, 3, 1, 12) + sub


def name():
    strings = {1: "Box", 2: "Regular", 3: "Box-Regular-lantern", 4: "Box", 6: "Box-Regular"}
    recs, blob = b"", b""
    for nid, s in strings.items():
        enc = s.encode("utf-16-be")
        recs += struct.pack(">HHHHHH", 3, 1, 0x409, nid, len(enc), len(blob))
        blob += enc
    return struct.pack(">HHH", 0, len(strings), 6 + len(recs)) + recs + blob


def build():
    glyph = square_glyph()
    glyf = glyph
    loca = struct.pack(">HHHH", 0, 0, len(glyph) // 2, len(glyph) // 2)
    t = {}
    t[b"head"] = struct.pack(">IIIIHHQQhhhhHHhhh", 0x10000, 0x10000, 0, 0x5F0F3CF5, 0x000B,
                             UPEM, 0, 0, 0, -DESC, UPEM, ASC, 0, 8, 2, 0, 0)
    t[b"hhea"] = struct.pack(">Ihhh H hhh hhh hhhh h H".replace(" ", ""), 0x10000, ASC, -DESC, 0,
                             UPEM, 0, 0, UPEM, 1, 0, 0, 0, 0, 0, 0, 0, 3)
    t[b"maxp"] = struct.pack(">IHHHHHHHHHHHHHH", 0x10000, 3, 4, 1, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0)
    t[b"OS/2"] = (struct.pack(">HhHHH", 4, UPEM, 400, 5, 0)
                  + struct.pack(">hhhhhhhh", 650, 600, 0, 75, 650, 600, 0, 350)
                  + struct.pack(">hhh", 50, 300, 0) + b"\0" * 10
                  + struct.pack(">IIII", 1, 0, 0, 0) + b"NONE"
                  + struct.pack(">HHH", 0x00C0, 0x20, 0xA0)
                  + struct.pack(">hhhHH", ASC, -DESC, 0, ASC, DESC)
                  + struct.pack(">II", 1, 0)
                  + struct.pack(">hhHHH", ASC, ASC, 0, 0x20, 1))
    t[b"hmtx"] = struct.pack(">HhHhHh", UPEM, 0, UPEM, 0, UPEM, 0)
    t[b"cmap"] = cmap()
    t[b"glyf"] = glyf
    t[b"loca"] = loca
    t[b"name"] = name()
    t[b"post"] = struct.pack(">IIhhIIIII", 0x30000, 0, -100, 50, 1, 0, 0, 0, 0)
    assert len(t[b"OS/2"]) == 96 and len(t[b"head"]) == 54 and len(t[b"hhea"]) == 36

    tags = sorted(t)
    n = len(tags)
    sr = 16 * (1 << (n.bit_length() - 1))
    out = struct.pack(">IHHHH", 0x10000, n, sr, n.bit_length() - 1, n * 16 - sr)
    offset = 12 + 16 * n
    dirs, data = b"", b""
    for tag in tags:
        d = t[tag]
        dirs += struct.pack(">4sIII", tag, checksum(d), offset + len(data), len(d))
        data += d + b"\0" * (-len(d) % 4)
    font = bytearray(out + dirs + data)
    head_off = 12 + 16 * n + sum(len(t[x]) + (-len(t[x]) % 4) for x in tags[:tags.index(b"head")])
    adj = (0xB1B0AFBA - checksum(bytes(font))) & 0xFFFFFFFF
    font[head_off + 8:head_off + 12] = struct.pack(">I", adj)
    return bytes(font)


if __name__ == "__main__":
    out = sys.argv[1] if len(sys.argv) > 1 else "tools/box.ttf"
    with open(out, "wb") as f:
        f.write(build())
    print("wrote", out)
