"""Turns the screens tmux_drive.py kept with their colours (.ans, from
`tmux capture-pane -e`) into cells in the script driver's form, so that
render_cells.py, lint_cells.py and agree.py take them:
    python ans_cells.py <dir>   (every NAME.ans gets a NAME.json beside it;
                                 the pane's size is in size.txt)"""
from pathlib import Path
import json
import sys

import pyte

sys.path.insert(0, str(Path(__file__).parent))
from conpty_drive import colour  # noqa: E402

source = Path(sys.argv[1])
cols, rows = map(int, (source / "size.txt").read_text().strip().split("x"))
for ans in sorted(source.glob("*.ans")):
    lines = ans.read_text(encoding="utf-8").split("\n")[:rows]
    screen = pyte.Screen(cols, rows)
    pyte.Stream(screen).feed("\r\n".join(lines))
    cells = []
    for y in range(rows):
        row = screen.buffer[y]
        for x in range(cols):
            char = row[x]
            cells.append({
                "text": char.data, "fg": colour(char.fg), "bg": colour(char.bg), "reverse": bool(char.reverse),
                "bold": bool(char.bold), "underline": bool(char.underscore), "dim": False,
            })
    dump = {"width": cols, "height": rows, "cells": cells}
    (source / f"{ans.stem}.json").write_text(json.dumps(dump, ensure_ascii=False), encoding="utf-8")
print(f"{len(list(source.glob('*.ans')))} screens")
