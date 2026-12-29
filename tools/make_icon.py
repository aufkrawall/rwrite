#!/usr/bin/env python3
"""Regenerates the icon files in assets/ from the geometry below.

Only needed when the design changes; the results are committed, so a normal build
does not run this script. Requires Pillow.
"""
from pathlib import Path

from PIL import Image, ImageDraw

ASSETS = Path(__file__).resolve().parent.parent / "assets"
CANVAS = 256
ICO_SIZES = (16, 20, 24, 32, 40, 48, 64, 128, 256)

# A sheet with three lines of text and a caret at the end of the last one.
SHEET = (20, 20, 236, 236)
RADIUS = 48
TOP, BOTTOM = (0x3D, 0x8B, 0xE8), (0x1B, 0x4F, 0xA8)
LINES = [(60, 76, 196, 96), (60, 118, 170, 138), (60, 160, 124, 180)]
CARET = (144, 146, 160, 194)
WHITE, AMBER = (255, 255, 255), (0xFF, 0xC8, 0x57)
# In tiny sizes, fewer and thicker lines are easier to recognize.
SMALL_LINES = [(56, 68, 200, 96), (56, 140, 116, 168)]
SMALL_CARET = (140, 122, 168, 188)


def render(size: int) -> Image.Image:
    big = size * max(4, 1024 // size)
    scale = big / CANVAS

    def box(rect):
        return [rect[0] * scale, rect[1] * scale, rect[2] * scale - 1, rect[3] * scale - 1]

    gradient = Image.new("RGB", (1, big))
    for y in range(big):
        t = min(1, max(0, (y / scale - SHEET[1]) / (SHEET[3] - SHEET[1])))
        gradient.putpixel((0, y), tuple(round(a + (b - a) * t) for a, b in zip(TOP, BOTTOM)))
    mask = Image.new("L", (big, big), 0)
    sheet = SHEET if size > 24 else (8, 8, 248, 248)
    ImageDraw.Draw(mask).rounded_rectangle(box(sheet), RADIUS * scale, fill=255)
    image = Image.new("RGBA", (big, big), (0, 0, 0, 0))
    image.paste(gradient.resize((big, big)), (0, 0), mask)
    draw = ImageDraw.Draw(image)
    lines, caret = (LINES, CARET) if size > 24 else (SMALL_LINES, SMALL_CARET)
    for line in lines:
        draw.rounded_rectangle(box(line), (line[3] - line[1]) / 2 * scale, fill=WHITE)
    draw.rounded_rectangle(box(caret), (caret[2] - caret[0]) / 2 * scale, fill=AMBER)
    return image.convert("RGBa").resize((size, size), Image.Resampling.BOX).convert("RGBA")


def svg() -> str:
    def rect(r, radius, fill):
        x, y, right, bottom = r
        return f'  <rect x="{x}" y="{y}" width="{right - x}" height="{bottom - y}" rx="{radius:g}" fill="{fill}"/>\n'

    def color(rgb):
        return "#%02X%02X%02X" % rgb

    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {CANVAS} {CANVAS}">\n'
        "  <title>rWrite</title>\n"
        f'  <defs><linearGradient id="g" x2="0" y2="1"><stop stop-color="{color(TOP)}"/>'
        f'<stop offset="1" stop-color="{color(BOTTOM)}"/></linearGradient></defs>\n'
        + rect(SHEET, RADIUS, "url(#g)")
        + "".join(rect(line, (line[3] - line[1]) / 2, color(WHITE)) for line in LINES)
        + rect(CARET, (CARET[2] - CARET[0]) / 2, color(AMBER))
        + "</svg>\n"
    )


def main() -> None:
    frames = [render(size) for size in ICO_SIZES]
    frames[-1].save(ASSETS / "rwrite.png", optimize=True)
    frames[-1].save(
        ASSETS / "rwrite.ico",
        sizes=[(size, size) for size in ICO_SIZES],
        append_images=frames[:-1],
    )
    (ASSETS / "rwrite.svg").write_text(svg(), encoding="utf-8", newline="\n")


if __name__ == "__main__":
    main()
