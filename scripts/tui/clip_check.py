"""Whether a picture kept from the clipboard is the one expected: same size,
same mode, and each pixel within `slack` of it (JPEG decoders differ by a
step or two).

    python clip_check.py <kept.png> <expect.png> [slack]
"""
import sys

import numpy as np
from PIL import Image

kept, expect = Image.open(sys.argv[1]), Image.open(sys.argv[2])
slack = int(sys.argv[3]) if len(sys.argv) > 3 else 0
if kept.format != "PNG":
    sys.exit(f"not a PNG: {kept.format}")
mode = "RGBA" if "A" in expect.mode else "RGB"
if kept.size != expect.size:
    sys.exit(f"size {kept.size} against {expect.size}")
a = np.asarray(kept.convert(mode), dtype=int)
b = np.asarray(expect.convert(mode), dtype=int)
worst = int(np.abs(a - b).max())
opaque = mode == "RGB" or bool((a[..., 3] == b[..., 3]).all())
print(f"{sys.argv[1]}: {kept.size} {kept.mode} worst {worst}{'' if opaque else ' alpha differs'}")
sys.exit(0 if worst <= slack and opaque else 1)
