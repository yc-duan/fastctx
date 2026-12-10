"""Compares the screens two runs of one script kept, shot by shot: the
script driver's screen in memory against the real program in a real
terminal (conpty_drive.py, or tmux on Linux). Times and the breath of
busy marks differ between runs; they are masked before comparing.

    python agree.py <dir-a> <dir-b>

Prints each shot that differs with its differing lines; exits 1 when one does.
"""
from pathlib import Path
import re
import sys

MASKS = [
    re.compile(r"\d+(\.\d+)?\s*(秒|分钟|分|小时|天|周|个月|年)"),
    re.compile(r"\b\d+(\.\d+)?\s*(s|sec|min|mins|h|hr|hours?|d|days?|weeks?|months?)\b"),
    re.compile(r"\d+(\.\d+)?\s*(%|GB|MB|KB)"),
    re.compile(r"\b\d{1,2}:\d{2}(:\d{2})?\b"),
    re.compile(r"\b\d{2}-\d{2}\b"),
    re.compile(r"刚刚|just now"),
    re.compile(r"\$\d+(\.\d+)?"),
    re.compile(r"\d+(\.\d+)?k\b"),
]


def masked(line):
    for mask in MASKS:
        line = mask.sub("~", line)
    return re.sub(r"\s+", " ", line).strip()


def lines(path):
    return [masked(line) for line in path.read_text(encoding="utf-8").splitlines()]


def main():
    a, b = Path(sys.argv[1]), Path(sys.argv[2])
    names = sorted({p.stem for p in a.glob("*.txt")} & {p.stem for p in b.glob("*.txt")} - {"end", "checks", "raw"})
    differing = 0
    for name in names:
        left, right = lines(a / f"{name}.txt"), lines(b / f"{name}.txt")
        if left == right:
            continue
        differing += 1
        print(f"== {name}")
        for number in range(max(len(left), len(right))):
            one = left[number] if number < len(left) else ""
            other = right[number] if number < len(right) else ""
            if one != other:
                print(f"  {number:3}  a: {one[:110]}")
                print(f"       b: {other[:110]}")
    print(f"{len(names)} shots compared, {differing} differ")
    sys.exit(1 if differing else 0)


if __name__ == "__main__":
    main()
