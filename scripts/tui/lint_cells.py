"""Checks screens the TUI drew (the cell dumps the script driver and the
scenes example write) for what no design means:

- text the eye cannot tell from its ground: contrast under 1.6 to 1;
- ground left to the terminal: a cell with no ground of its own where the
  screen has colours, so a terminal that ignores the ground it was asked
  for shows its own there;
- a wide character cut at the right edge, or written over;
- a screen with almost nothing on it;
- words of failure, listed to be looked at.

    python lint_cells.py <dir-or-json>... [--quiet]

One line a finding, then a summary; exits 1 when one of them is an error.
"""
from pathlib import Path
import json
import re
import sys

from wcwidth import wcswidth

ERROR, WARN, LOOK = "error", "warn", "look"
# Below this the text is not read; the faintest words of a design stand well above it.
UNREADABLE = 1.6
# Glyphs that are edges of a ground rather than text: their two colours are
# meant to be near.
EDGES = set("▄▀█▌▐▁▂▃▅▇")
# Rules and leaders, which may step far back but must not vanish.
RULES = set("━─·")
VANISHED = 1.15
FAILURE = re.compile(r"panick|Error|error:|失败|出错|未能|无法|not found|unknown", re.IGNORECASE)
NAMED = {
    "Black": (12, 12, 12), "Red": (197, 15, 31), "Green": (19, 161, 14), "Yellow": (193, 156, 0),
    "Blue": (0, 55, 218), "Magenta": (136, 23, 152), "Cyan": (58, 150, 221), "Gray": (204, 204, 204),
    "DarkGray": (118, 118, 118), "LightRed": (231, 72, 86), "LightGreen": (22, 198, 12),
    "LightYellow": (249, 241, 165), "LightBlue": (59, 120, 255), "LightMagenta": (180, 0, 158),
    "LightCyan": (97, 214, 214), "White": (242, 242, 242),
}


def xterm(n):
    if n < 16:
        return list(NAMED.values())[[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15][n]]
    if n < 232:
        n -= 16
        level = lambda v: 0 if v == 0 else 55 + v * 40
        return (level(n // 36), level((n // 6) % 6), level(n % 6))
    v = 8 + (n - 232) * 10
    return (v, v, v)


def rgb(value):
    """The colour a cell names, or None where the terminal decides."""
    if m := re.fullmatch(r"Rgb\((\d+), (\d+), (\d+)\)", value):
        return tuple(map(int, m.groups()))
    if m := re.fullmatch(r"Indexed\((\d+)\)", value):
        return xterm(int(m.group(1)))
    return NAMED.get(value)


def luminance(colour):
    def linear(channel):
        channel /= 255
        return channel / 12.92 if channel <= 0.03928 else ((channel + 0.055) / 1.055) ** 2.4
    r, g, b = colour
    return 0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)


def contrast(one, other):
    a, b = sorted((luminance(one), luminance(other)), reverse=True)
    return (a + 0.05) / (b + 0.05)


def check(path):
    """The findings of one screen, as (level, what) pairs."""
    data = json.loads(path.read_text(encoding="utf-8"))
    width, height, cells = data["width"], data["height"], data["cells"]
    coloured = any(cell["bg"].startswith(("Rgb", "Indexed")) for cell in cells)
    findings = []
    worst = {}
    unground = 0
    shown = 0
    for y in range(height):
        row = cells[y * width:(y + 1) * width]
        trailing = False
        line = []
        for x, cell in enumerate(row):
            text = cell["text"]
            if trailing:
                trailing = False
                if text not in ("", " "):
                    findings.append((ERROR, f"({x},{y}) {text!r} is written over a wide character"))
                continue
            cells_wide = wcswidth(text) if text else 1
            if cells_wide == 2:
                trailing = True
                if x == width - 1:
                    findings.append((ERROR, f"({x},{y}) {text!r} is cut at the right edge"))
            line.append(text or " ")
            if coloured and cell["bg"] == "Reset":
                unground += 1
            if not text.strip():
                continue
            shown += 1
            if text in EDGES or cell.get("reverse"):
                continue
            fg, bg = rgb(cell["fg"]), rgb(cell["bg"])
            if fg is None or bg is None:
                continue
            ratio = contrast(fg, bg)
            key = (cell["fg"], cell["bg"])
            least = VANISHED if text in RULES else UNREADABLE
            if ratio < least and (key not in worst or worst[key][0] > ratio):
                worst[key] = (ratio, x, y, text)
        said = "".join(line)
        for match in FAILURE.finditer(said):
            start = max(0, match.start() - 24)
            findings.append((LOOK, f"row {y}: …{said[start:match.end() + 24].strip()}…"))
    for (fg, bg), (ratio, x, y, text) in sorted(worst.items(), key=lambda item: item[1][0]):
        findings.append((ERROR, f"({x},{y}) {text!r} {fg} on {bg}: contrast {ratio:.2f}"))
    if unground:
        findings.append((WARN, f"{unground} cells have no ground of their own"))
    if shown < 25:
        findings.append((WARN, f"only {shown} cells say anything"))
    return findings


def main():
    quiet = "--quiet" in sys.argv
    paths = []
    for name in (arg for arg in sys.argv[1:] if not arg.startswith("--")):
        source = Path(name)
        paths.extend(sorted(source.rglob("*.json")) if source.is_dir() else [source])
    screens = [path for path in paths if path.name not in ("came.json",)]
    counts = {ERROR: 0, WARN: 0, LOOK: 0}
    for path in screens:
        try:
            findings = check(path)
        except (KeyError, ValueError):
            continue
        for level, what in findings:
            counts[level] += 1
            if not quiet or level == ERROR:
                print(f"{level:5}  {path}: {what}")
    print(f"{len(screens)} screens: {counts[ERROR]} errors, {counts[WARN]} warnings, {counts[LOOK]} to look at")
    sys.exit(1 if counts[ERROR] else 0)


if __name__ == "__main__":
    main()
