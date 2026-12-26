# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: MIT

"""Build gfx-hud's game movie, hud/speed.gfx:

    python build_movie.py

A game movie is an uncompressed Scaleform file (a `GFX` header, then SWF tags) for ActionScript 3
with no script in it: shapes, text fields, fonts, sprites and frames only. This script writes one
from nothing: a dark box, a text field named `speed` in a block font drawn here, a label, and a
sprite named `bar` with 30 frames, each a longer bar, for the in-game function to move with
`gotoAndStop`. Change it and run it again to change the movie.
"""
import os
import struct

TWIPS = 20
STAGE = (360, 160)  # pixels
FRAME_RATE = 30
BAR_FRAMES = 30

# Tag codes.
END, SHOW_FRAME, DEFINE_SHAPE_3, PLACE_OBJECT_2 = 0, 1, 32, 26
DEFINE_EDIT_TEXT, DEFINE_SPRITE, FILE_ATTRIBUTES, DEFINE_FONT_3 = 37, 39, 69, 75
# FileAttributes: the movie is ActionScript 3 (the game's player has no ActionScript 2).
AS3 = 0x08


class Bits:
    def __init__(self):
        self.out = bytearray()
        self.acc = 0
        self.n = 0

    def put(self, value, count):
        for i in range(count - 1, -1, -1):
            self.acc = (self.acc << 1) | ((value >> i) & 1)
            self.n += 1
            if self.n == 8:
                self.out.append(self.acc)
                self.acc = self.n = 0

    def signed(self, value, count):
        self.put(value & ((1 << count) - 1), count)

    def align(self):
        if self.n:
            self.put(0, 8 - self.n)

    def bytes(self):
        self.align()
        return bytes(self.out)


def sbits(*values):
    """Bits a signed field needs to hold every value."""
    need = 1
    for v in values:
        n = 1
        while not (-(1 << (n - 1)) <= v < (1 << (n - 1))):
            n += 1
        need = max(need, n)
    return need


def rect(x0, x1, y0, y1):
    b = Bits()
    n = sbits(x0, x1, y0, y1)
    b.put(n, 5)
    for v in (x0, x1, y0, y1):
        b.signed(v, n)
    return b.bytes()


def matrix(x=0, y=0, sx=None):
    b = Bits()
    if sx is not None:
        fixed = int(round(sx * 65536))
        n = sbits(fixed, 65536)
        b.put(1, 1)
        b.put(n, 5)
        b.signed(fixed, n)
        b.signed(65536, n)
    else:
        b.put(0, 1)
    b.put(0, 1)  # no rotate
    n = sbits(x, y) if (x or y) else 0
    b.put(n, 5)
    if n:
        b.signed(x, n)
        b.signed(y, n)
    return b.bytes()


def tag(code, body=b""):
    if len(body) < 0x3F:
        return struct.pack("<H", (code << 6) | len(body)) + body
    return struct.pack("<HI", (code << 6) | 0x3F, len(body)) + body


def cstr(text):
    return text.encode("utf-8") + b"\0"


def rect_records(b, rects, fill_bits, with_style):
    """Each rectangle (x0, y0, x1, y1) as a closed contour, clockwise on screen (y down), filled
    with fill style 0: how the key prompts' shapes are written, which the game draws."""
    first = True
    for x0, y0, x1, y1 in rects:
        b.put(0, 1)  # style change record
        flags = 0b00001 | (0b00010 if first and with_style else 0)
        b.put(flags, 5)
        n = sbits(x0, y0)
        b.put(n, 5)
        b.signed(x0, n)
        b.signed(y0, n)
        if first and with_style:
            b.put(1, fill_bits)
        first = False
        for dx, dy in ((x1 - x0, 0), (0, y1 - y0), (x0 - x1, 0), (0, y0 - y1)):
            n = max(sbits(dx, dy), 2)
            b.put(0b11, 2)
            b.put(n - 2, 4)
            if dx and dy:
                b.put(1, 1)
                b.signed(dx, n)
                b.signed(dy, n)
            else:
                b.put(0, 1)
                b.put(1 if dx == 0 else 0, 1)  # 1: vertical
                b.signed(dy if dx == 0 else dx, n)
    b.put(0, 6)  # end of shape


def define_shape(cid, rects, rgba):
    xs = [v for r in rects for v in (r[0], r[2])]
    ys = [v for r in rects for v in (r[1], r[3])]
    body = struct.pack("<H", cid) + rect(min(xs), max(xs), min(ys), max(ys))
    body += bytes([1, 0x00]) + bytes(rgba)  # one solid fill
    body += bytes([0])  # no line styles
    b = Bits()
    b.put(1, 4)  # fill bits
    b.put(0, 4)  # line bits
    rect_records(b, rects, 1, True)
    return tag(DEFINE_SHAPE_3, body + b.bytes())


# A 5x7 block font: digits and the letters of "km/h".
GLYPHS = {
    "0": ["01110", "10001", "10011", "10101", "11001", "10001", "01110"],
    "1": ["00100", "01100", "00100", "00100", "00100", "00100", "01110"],
    "2": ["01110", "10001", "00001", "00010", "00100", "01000", "11111"],
    "3": ["11110", "00001", "00001", "01110", "00001", "00001", "11110"],
    "4": ["00010", "00110", "01010", "10010", "11111", "00010", "00010"],
    "5": ["11111", "10000", "11110", "00001", "00001", "10001", "01110"],
    "6": ["00110", "01000", "10000", "11110", "10001", "10001", "01110"],
    "7": ["11111", "00001", "00010", "00100", "01000", "01000", "01000"],
    "8": ["01110", "10001", "10001", "01110", "10001", "10001", "01110"],
    "9": ["01110", "10001", "10001", "01111", "00001", "00010", "01100"],
    "k": ["10000", "10000", "10010", "10100", "11000", "10100", "10010"],
    "m": ["00000", "00000", "11010", "10101", "10101", "10001", "10001"],
    "h": ["10000", "10000", "10110", "11001", "10001", "10001", "10001"],
    "/": ["00001", "00010", "00010", "00100", "01000", "01000", "10000"],
    " ": ["00000"] * 7,
    "-": ["00000", "00000", "00000", "11111", "00000", "00000", "00000"],
    ".": ["00000", "00000", "00000", "00000", "00000", "01100", "01100"],
}
EM = 1024 * 20  # DefineFont3 units: 1/20 of a twip, em square 1024 twips
CELL = EM // 8  # one block


def glyph_rects(rows):
    """Lit blocks merged per row into rectangles, in font units (y up from the baseline is
    negative y: rows above the baseline)."""
    out = []
    for r, row in enumerate(rows):
        c = 0
        while c < len(row):
            if row[c] == "1":
                s = c
                while c < len(row) and row[c] == "1":
                    c += 1
                y0 = (r - 7) * CELL
                out.append((s * CELL, y0, c * CELL, y0 + CELL))
            else:
                c += 1
    return out


def define_font(fid, name):
    chars = sorted(GLYPHS)
    shapes = []
    for ch in chars:
        b = Bits()
        b.put(1, 4)
        b.put(0, 4)
        rs = glyph_rects(GLYPHS[ch])
        if rs:
            rect_records(b, rs, 1, True)
        else:
            b.put(0, 6)
        shapes.append(b.bytes())
    n = len(chars)
    # Wide offsets: offsets (u32) from the start of the offset table.
    table = 4 * (n + 1)
    offsets, at = [], table
    for s in shapes:
        offsets.append(at)
        at += len(s)
    code_offset = at
    body = struct.pack("<H", fid)
    body += bytes([0x80 | 0x08 | 0x04, 1])  # layout, wide offsets, wide codes; Latin
    body += bytes([len(name)]) + name.encode()
    body += struct.pack("<H", n)
    body += b"".join(struct.pack("<I", o) for o in offsets) + struct.pack("<I", code_offset)
    body += b"".join(shapes)
    body += b"".join(struct.pack("<H", ord(ch)) for ch in chars)
    body += struct.pack("<HHh", 7 * CELL, CELL, 0)  # ascent, descent, leading
    body += b"".join(struct.pack("<h", 6 * CELL) for _ in chars)  # advances
    body += b"".join(rect(0, 5 * CELL, -7 * CELL, 0) for _ in chars)
    body += struct.pack("<H", 0)  # no kerning
    return tag(DEFINE_FONT_3, body)


def define_text(cid, font, width, height, text, size_px, rgba=(255, 255, 255, 255)):
    body = struct.pack("<H", cid) + rect(0, width * TWIPS, 0, height * TWIPS)
    # HasText, ReadOnly, HasTextColor, HasFont | NoSelect, UseOutlines
    body += bytes([0x80 | 0x08 | 0x04 | 0x01, 0x10 | 0x01])
    body += struct.pack("<HH", font, size_px * TWIPS) + bytes(rgba)
    body += cstr("") + cstr(text)
    return tag(DEFINE_EDIT_TEXT, body)


def place(depth, cid=None, name=None, x=0, y=0, sx=None, move=False):
    flags = 0x04  # has matrix
    if cid is not None:
        flags |= 0x02
    if name is not None:
        flags |= 0x20
    if move:
        flags |= 0x01
    body = bytes([flags]) + struct.pack("<H", depth)
    if cid is not None:
        body += struct.pack("<H", cid)
    body += matrix(x * TWIPS, y * TWIPS, sx)
    if name is not None:
        body += cstr(name)
    return tag(PLACE_OBJECT_2, body)


def movie(tags, frames=1):
    w, h = STAGE
    head = rect(0, w * TWIPS, 0, h * TWIPS) + struct.pack("<HH", FRAME_RATE << 8, frames)
    body = tag(FILE_ATTRIBUTES, struct.pack("<I", AS3)) + b"".join(tags) + tag(END)
    length = 8 + len(head) + len(body)
    return b"GFX" + bytes([10]) + struct.pack("<I", length) + head + body


def speed_movie():
    sprite = struct.pack("<HH", 11, BAR_FRAMES)
    for frame in range(BAR_FRAMES):
        scale = (frame + 1) / BAR_FRAMES
        sprite += place(1, 10, sx=scale) if frame == 0 else place(1, None, sx=scale, move=True)
        sprite += tag(SHOW_FRAME)
    sprite += tag(END)
    tags = [
        define_shape(1, [(0, 0, 360 * TWIPS, 160 * TWIPS)], (16, 16, 24, 190)),
        define_font(2, "GfxHudBlocks"),
        define_text(3, 2, 220, 80, "0", 64),
        define_text(4, 2, 120, 40, "km/h", 28, (200, 200, 210, 255)),
        define_shape(10, [(0, 0, 320 * TWIPS, 12 * TWIPS)], (90, 200, 120, 255)),
        tag(DEFINE_SPRITE, sprite),
        place(1, 1),
        place(2, 3, name="speed", x=20, y=24),
        place(3, 4, name="unit", x=240, y=64),
        place(4, 11, name="bar", x=20, y=128),
        tag(SHOW_FRAME),
    ]
    return movie(tags)


if __name__ == "__main__":
    out = os.path.join(os.path.dirname(os.path.abspath(__file__)), "hud", "speed.gfx")
    with open(out, "wb") as file:
        file.write(speed_movie())
    print(f"{out}: {os.path.getsize(out)} bytes")
