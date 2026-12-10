"""Lays the pictures of one run side by side, smaller, to look over at once:
    python montage.py <dir> [columns] [scale]  ->  <dir>/montage.png"""
from pathlib import Path
import sys

from PIL import Image, ImageDraw

source = Path(sys.argv[1])
columns = int(sys.argv[2]) if len(sys.argv) > 2 else 3
scale = float(sys.argv[3]) if len(sys.argv) > 3 else 0.5
pictures = [p for p in sorted(source.glob("*.png")) if p.name != "montage.png"]
if not pictures:
    sys.exit("no pictures")
shrunk = []
for picture in pictures:
    image = Image.open(picture)
    shrunk.append((picture.stem, image.resize((int(image.width * scale), int(image.height * scale)))))
cell_w = max(image.width for _, image in shrunk)
cell_h = max(image.height for _, image in shrunk) + 18
rows = (len(shrunk) + columns - 1) // columns
sheet = Image.new("RGB", (cell_w * columns, cell_h * rows), (60, 60, 60))
draw = ImageDraw.Draw(sheet)
for index, (name, image) in enumerate(shrunk):
    x, y = (index % columns) * cell_w, (index // columns) * cell_h
    draw.text((x + 4, y + 2), name, fill=(230, 230, 230))
    sheet.paste(image, (x, y + 18))
sheet.save(source / "montage.png")
print(source / "montage.png", sheet.size)
