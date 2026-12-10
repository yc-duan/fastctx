"""Render the cell dumps the TUI's script driver and scenes write to PNG with a real monospace grid
(Windows fonts).

Each cell is drawn on a fixed 11x22 px grid so block elements tile without seams, the way a
terminal draws them. Cascadia Mono covers Latin, box drawing, block elements and Braille;
Microsoft YaHei fills in CJK. Colours accept Rgb(r, g, b), Indexed(n) and the named palette.
"""
from pathlib import Path
import json
import os
import re
import sys
from wcwidth import wcswidth
from PIL import Image, ImageDraw, ImageFont

if len(sys.argv) < 2:
    sys.exit("usage: render_cells.py <dir of cell dumps>")
SOURCE = Path(sys.argv[1])
CELL_W, CELL_H = 11, 22
mono = ImageFont.truetype("C:/Windows/Fonts/CascadiaMono.ttf", 17)
mono_bold = ImageFont.truetype("C:/Windows/Fonts/CascadiaMono.ttf", 17)
try:
    mono_bold.set_variation_by_name("Bold")
except (OSError, ValueError):
    pass
CJK_PX = int(os.environ.get("CJK_PX", "16"))
cjk = ImageFont.truetype("C:/Windows/Fonts/msyh.ttc", CJK_PX)
cjk_bold = ImageFont.truetype("C:/Windows/Fonts/msyhbd.ttc", CJK_PX)
korean = ImageFont.truetype("C:/Windows/Fonts/malgun.ttf", 16)
korean_bold = ImageFont.truetype("C:/Windows/Fonts/malgunbd.ttf", 16)
japanese = ImageFont.truetype("C:/Windows/Fonts/YuGothR.ttc", 16)
japanese_bold = ImageFont.truetype("C:/Windows/Fonts/YuGothB.ttc", 16)
emoji = ImageFont.truetype("C:/Windows/Fonts/seguiemj.ttf", 17)
# What Cascadia lacks and terminals take from their symbol fallback.
symbol = ImageFont.truetype("C:/Windows/Fonts/seguisym.ttf", 16)
from fontTools.ttLib import TTFont
MONO_HAS = set(TTFont("C:/Windows/Fonts/CascadiaMono.ttf").getBestCmap())
BG = (4, 6, 7)
NAMED = {"Black": (12, 12, 12), "White": (242, 242, 242), "Gray": (204, 204, 204), "DarkGray": (118, 118, 118),
         "Green": (19, 161, 14), "Yellow": (193, 156, 0), "Red": (197, 15, 31), "Blue": (0, 55, 218),
         "Cyan": (58, 150, 221), "Magenta": (136, 23, 152)}

def xterm(n):
    if n < 16:
        base = [(0,0,0),(128,0,0),(0,128,0),(128,128,0),(0,0,128),(128,0,128),(0,128,128),(192,192,192),
                (128,128,128),(255,0,0),(0,255,0),(255,255,0),(0,0,255),(255,0,255),(0,255,255),(255,255,255)]
        return base[n]
    if n < 232:
        n -= 16
        r, g, b = n // 36, (n // 6) % 6, n % 6
        conv = lambda v: 0 if v == 0 else 55 + v * 40
        return (conv(r), conv(g), conv(b))
    v = 8 + (n - 232) * 10
    return (v, v, v)

def color(value, default):
    if m := re.fullmatch(r"Rgb\((\d+), (\d+), (\d+)\)", value):
        return tuple(map(int, m.groups()))
    if m := re.fullmatch(r"Indexed\((\d+)\)", value):
        return xterm(int(m.group(1)))
    return NAMED.get(value, default)

def block_rect(text):
    """Geometry for block elements so they tile exactly; None for ordinary glyphs."""
    return {"█": (0, 0, 1, 1), "▀": (0, 0, 1, 0.5), "▄": (0, 0.5, 1, 1), "▌": (0, 0, 0.5, 1), "▐": (0.5, 0, 1, 1),
            "░": None, "▁": (0, 0.875, 1, 1), "▏": (0, 0, 0.125, 1), "▎": (0, 0, 0.25, 1),
            "▍": (0, 0, 0.375, 1)}.get(text, "glyph")

for source in sorted(SOURCE.glob("*.json")):
    data = json.loads(source.read_text(encoding="utf-8"))
    width, height = data["width"], data["height"]
    image = Image.new("RGB", (width * CELL_W + 32, height * CELL_H + 32), BG)
    draw = ImageDraw.Draw(image)
    cells = data["cells"]
    skip = 0
    for index, cell in enumerate(cells):
        if skip:
            skip -= 1
            continue
        x, y = index % width, index // width
        text = cell["text"]
        occupied = max(1, wcswidth(text)) if text else 1
        skip = occupied - 1
        fg = color(cell["fg"], (211, 215, 218))
        bg = color(cell["bg"], BG)
        if cell["reverse"]:
            fg, bg = bg, fg
        if cell.get("dim"):
            # Terminals draw DIM as the colour pulled halfway to the ground.
            fg = tuple((f + b) // 2 for f, b in zip(fg, bg))
        left, top = 16 + x * CELL_W, 16 + y * CELL_H
        if bg != BG:
            draw.rectangle((left, top, left + occupied * CELL_W - 1, top + CELL_H - 1), fill=bg)
        if cell.get("underline"):
            draw.line((left, top + CELL_H - 2, left + occupied * CELL_W - 1, top + CELL_H - 2), fill=fg)
        if not text.strip():
            continue
        geometry = block_rect(text)
        if geometry is None:
            # Light shade: checkerboard the foreground over the background.
            for dy in range(0, CELL_H, 2):
                for dx in range(0, CELL_W, 2):
                    draw.point((left + dx, top + dy), fill=fg)
            continue
        if geometry != "glyph":
            x0, y0, x1, y1 = geometry
            draw.rectangle((left + x0 * CELL_W, top + y0 * CELL_H, left + x1 * CELL_W - 1, top + y1 * CELL_H - 1), fill=fg)
            continue
        bold = cell.get("bold", False)
        if any(0xAC00 <= ord(ch) <= 0xD7AF or 0x1100 <= ord(ch) <= 0x11FF for ch in text):
            font = korean_bold if bold else korean
        elif any(0x3040 <= ord(ch) <= 0x30FF for ch in text):
            font = japanese_bold if bold else japanese
        elif any(0x2E80 <= ord(ch) <= 0x9FFF or 0xFF00 <= ord(ch) <= 0xFFEF for ch in text):
            font = cjk_bold if bold else cjk
        elif any(0x1F000 <= ord(ch) <= 0x1FAFF for ch in text):
            font = emoji
        elif any(ord(ch) not in MONO_HAS for ch in text):
            font = symbol
        else:
            font = mono_bold if bold else mono
        lift = -2 if font in (cjk, cjk_bold) and CJK_PX > 16 else 1
        draw.text((left, top + lift), text, font=font, fill=fg, stroke_width=0)
    image.save(source.with_suffix(".png"))
print("Rendered", len(list(SOURCE.glob("*.png"))), "buffers from", SOURCE)
