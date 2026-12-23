"""Regenerate ui/unison-audio.ico (the exe icon) to match ui/logo.svg.

    python ui/make_icon.py

Draws at 1024 px and downsamples, so no SVG library is needed (only Pillow).
"""

from pathlib import Path

from PIL import Image, ImageDraw

S = 1024
BG, AMBER = (0x1E, 0x1C, 0x19, 255), (0xE9, 0xA2, 0x3B, 255)


def quad(p0, p1, p2, n=600):
    return [
        ((1 - t) ** 2 * p0[0] + 2 * (1 - t) * t * p1[0] + t * t * p2[0],
         (1 - t) ** 2 * p0[1] + 2 * (1 - t) * t * p1[1] + t * t * p2[1])
        for t in (i / n for i in range(n + 1))
    ]


def wave(y):
    # M3 y Q7.5 y-4 12 y T21 y  (24-unit grid, placed in the middle 48/64 of the tile)
    a = quad((3, y), (7.5, y - 4), (12, y))
    b = quad((12, y), (16.5, y + 4), (21, y))
    k = S / 64 * 2
    return [((8 * S / 64) + x * k, (8 * S / 64) + yy * k) for x, yy in a + b[1:]]


img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
d = ImageDraw.Draw(img)
d.rounded_rectangle((0, 0, S - 1, S - 1), radius=S * 14 / 64, fill=BG)
w = round(2.4 * S / 64 * 2)
for y in (6.5, 12, 17.5):
    for x, yy in wave(y):  # a dense chain of discs = a clean round-capped stroke
        d.ellipse((x - w / 2, yy - w / 2, x + w / 2, yy + w / 2), fill=AMBER)

out = Path(__file__).with_name("unison-audio.ico")
img.save(out, sizes=[(16, 16), (20, 20), (24, 24), (32, 32), (40, 40), (48, 48), (64, 64), (128, 128), (256, 256)])
print("wrote", out)
