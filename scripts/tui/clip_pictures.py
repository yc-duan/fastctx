"""Pictures as a clipboard holds them, for checking what the interface
keeps of each: a PNG with bytes after its end (a Windows clipboard block
may be longer), the device-independent bitmaps Windows hands over (24-bit,
32-bit with an empty fourth byte, 32-bit bitfields stored top-down, 8-bit
with a palette, each followed by spare bytes), and a JPEG.

    python clip_pictures.py <dir>     writes them and expect-<name>.png,
                                      the picture each must come out as
"""
import io
import struct
import sys
from pathlib import Path

from PIL import Image

out = Path(sys.argv[1])
out.mkdir(parents=True, exist_ok=True)
W, H = 67, 41  # odd sizes, so rows need padding

src = Image.new("RGB", (W, H))
src.putdata([((x * 37 + y * 11) % 256, (x * 5 + y * 23) % 256, (x * y * 3 + 90) % 256) for y in range(H) for x in range(W)])


def header(bits, compression, height, image_size, used=0):
    # BITMAPINFOHEADER: size, width, height, planes, bits, compression,
    # image size, pixels per metre twice, colours used, colours important.
    return struct.pack("<IiiHHIIiiII", 40, W, height, 1, bits, compression, image_size, 2835, 2835, used, 0)


def rows(pixel, bits, top_down=False):
    stride = (W * bits // 8 + 3) & ~3
    lines = []
    for y in range(H):
        line = b"".join(pixel(x, y) for x in range(W))
        lines.append(line + b"\0" * (stride - len(line)))
    if not top_down:
        lines.reverse()
    return b"".join(lines)


px = src.load()
# 24-bit, bottom-up.
body = rows(lambda x, y: bytes((px[x, y][2], px[x, y][1], px[x, y][0])), 24)
(out / "rgb24.dib").write_bytes(header(24, 0, H, len(body)) + body + b"\0" * 100)
src.save(out / "expect-rgb24.png")
# 32-bit with the fourth byte empty, as Windows makes of a screenshot.
body = rows(lambda x, y: bytes((px[x, y][2], px[x, y][1], px[x, y][0], 0)), 32)
(out / "rgb32.dib").write_bytes(header(32, 0, H, len(body)) + body + b"\0" * 100)
src.save(out / "expect-rgb32.png")
# 32-bit bitfields, top-down: the three masks follow the header.
body = rows(lambda x, y: bytes((px[x, y][2], px[x, y][1], px[x, y][0], 0)), 32, top_down=True)
masks = struct.pack("<III", 0x00FF0000, 0x0000FF00, 0x000000FF)
(out / "bitfields32.dib").write_bytes(header(32, 3, -H, len(body)) + masks + body + b"\0" * 100)
src.save(out / "expect-bitfields32.png")
# 8-bit with a palette of 256.
pal = src.quantize(256)
palette = pal.getpalette()[: 256 * 3]
palette += [0] * (256 * 3 - len(palette))
table = b"".join(bytes((palette[i * 3 + 2], palette[i * 3 + 1], palette[i * 3], 0)) for i in range(256))
ix = pal.load()
body = rows(lambda x, y: bytes((ix[x, y],)), 8)
(out / "pal8.dib").write_bytes(header(8, 0, H, len(body), 256) + table + body + b"\0" * 100)
pal.convert("RGB").save(out / "expect-pal8.png")
# A PNG with alpha, and spare bytes after its end.
alpha = src.convert("RGBA")
alpha.putalpha(Image.linear_gradient("L").resize((W, H)))
buffer = io.BytesIO()
alpha.save(buffer, "PNG")
(out / "whole.png").write_bytes(buffer.getvalue())
(out / "tail.png").write_bytes(buffer.getvalue() + b"\xAB" * 300)
alpha.save(out / "expect-tail.png")
# A JPEG, which is made into a PNG.
src.save(out / "photo.jpg", quality=95)
Image.open(out / "photo.jpg").convert("RGB").save(out / "expect-photo.png")
print("written", sorted(p.name for p in out.iterdir()))
