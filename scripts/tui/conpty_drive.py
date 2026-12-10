"""Plays a TUI script (the script driver's steps) against the real program
in a real Windows pseudo console: ConPTY, which Windows Terminal draws
from. What the program writes is read back into a screen by a terminal
emulator (pyte), and each `shot` is kept as text and as cells in the form
the script driver writes, so render_cells.py and lint_cells.py take them.

    python conpty_drive.py <program> <script> <out-dir> [COLSxROWS] [-- program args]

Also kept: raw.txt (all the program wrote) and checks.txt (what the raw
stream says of the ground asked for, the alternate screen and the cursor
at the start and at the end).
"""
from pathlib import Path
import json
import os
import sys
import threading
import time

import pyte
from winpty import PtyProcess

KEYS = {
    "enter": "\r", "esc": "\x1b", "tab": "\t", "backtab": "\x1b[Z", "space": " ", "backspace": "\x7f",
    "up": "\x1b[A", "down": "\x1b[B", "right": "\x1b[C", "left": "\x1b[D",
    "home": "\x1b[H", "end": "\x1b[F", "pgup": "\x1b[5~", "pgdn": "\x1b[6~", "delete": "\x1b[3~",
    "f1": "\x1bOP", "f2": "\x1bOQ", "f3": "\x1bOR", "f4": "\x1bOS",
}
NAMES = {
    "black": "Black", "red": "Red", "green": "Green", "brown": "Yellow", "blue": "Blue", "magenta": "Magenta",
    "cyan": "Cyan", "white": "Gray", "brightblack": "DarkGray", "brightred": "LightRed",
    "brightgreen": "LightGreen", "brightbrown": "LightYellow", "brightblue": "LightBlue",
    "brightmagenta": "LightMagenta", "brightcyan": "LightCyan", "brightwhite": "White",
}


def colour(value):
    if value == "default":
        return "Reset"
    if len(value) == 6 and all(c in "0123456789abcdefABCDEF" for c in value):
        r, g, b = (int(value[i:i + 2], 16) for i in (0, 2, 4))
        return f"Rgb({r}, {g}, {b})"
    return NAMES.get(value, "Reset")


def key_text(name):
    if name in KEYS:
        return KEYS[name]
    if name.startswith("ctrl+") and len(name) == 6:
        return chr(ord(name[-1].lower()) & 0x1F)
    if name.startswith("alt+") and len(name) == 5:
        return "\x1b" + name[-1]
    if len(name) == 1:
        return name
    raise SystemExit(f"no such key: {name}")


class Terminal:
    def __init__(self, argv, cols, rows):
        env = {k: v for k, v in os.environ.items() if k not in ("TERM", "COLORTERM", "TERM_PROGRAM")}
        env["WT_SESSION"] = "00000000-0000-0000-0000-000000000000"
        for name in [k for k in env if k.startswith("FASTCTX_") and k not in ("FASTCTX_HOME",)]:
            del env[name]
        self.process = PtyProcess.spawn(argv, dimensions=(rows, cols), env=env)
        self.screen = pyte.Screen(cols, rows)
        self.stream = pyte.Stream(self.screen)
        self.raw = []
        self.lock = threading.Lock()
        self.pending = []
        threading.Thread(target=self.read, daemon=True).start()

    def read(self):
        while True:
            try:
                text = self.process.read(65536)
            except EOFError:
                return
            except Exception:
                return
            if text:
                with self.lock:
                    self.pending.append(text)
                    self.raw.append(text)

    def settle(self):
        with self.lock:
            pending, self.pending = self.pending, []
        for text in pending:
            self.stream.feed(text)

    def text(self):
        self.settle()
        return "\n".join(line.rstrip() for line in self.screen.display)

    def cells(self):
        self.settle()
        cells = []
        cursor = self.screen.cursor
        for y in range(self.screen.lines):
            row = self.screen.buffer[y]
            for x in range(self.screen.columns):
                char = row[x]
                caret = not cursor.hidden and cursor.x == x and cursor.y == y
                cells.append({
                    "text": char.data, "fg": colour(char.fg), "bg": colour(char.bg),
                    "reverse": bool(char.reverse) or caret, "bold": bool(char.bold),
                    "underline": bool(char.underscore), "dim": False,
                })
        return {"width": self.screen.columns, "height": self.screen.lines, "cells": cells}


def main():
    args = sys.argv[1:]
    extra = []
    if "--" in args:
        at = args.index("--")
        args, extra = args[:at], args[at + 1:]
    program, script, out = args[0], Path(args[1]), Path(args[2])
    cols, rows = (120, 36)
    if len(args) > 3:
        cols, rows = map(int, args[3].split("x"))
    out.mkdir(parents=True, exist_ok=True)
    term = Terminal([program, *extra], cols, rows)
    failed = None
    for number, line in enumerate(script.read_text(encoding="utf-8").splitlines(), 1):
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        step, _, rest = line.partition(" ")
        if step == "key":
            term.process.write(key_text(rest))
            time.sleep(0.05)
        elif step == "type":
            for character in rest:
                term.process.write(character)
                time.sleep(0.01)
        elif step == "wait":
            time.sleep(int(rest) / 1000)
        elif step == "until":
            words, _, limit = rest.rpartition(" ")
            if not words:
                words, limit = rest, "8000"
            deadline = time.time() + int(limit) / 1000
            while words not in term.text() and time.time() < deadline:
                time.sleep(0.1)
            if words not in term.text():
                failed = f"line {number}: 「{words}」 never came"
                break
        elif step == "shot":
            time.sleep(0.2)
            (out / f"{rest}.txt").write_text(term.text() + "\n", encoding="utf-8")
            (out / f"{rest}.json").write_text(json.dumps(term.cells(), ensure_ascii=False), encoding="utf-8")
        else:
            # Steps the real terminal cannot take (seek, paste, ask...) are left out.
            pass
    (out / "end.txt").write_text(term.text() + "\n", encoding="utf-8")
    # Leave as a user would: q, then the confirm the interface may ask.
    for keys, pause in (("\x1b", 0.3), ("q", 0.8), ("\r", 0)):
        try:
            term.process.write(keys)
        except EOFError:
            break
        time.sleep(pause)
    deadline = time.time() + 6
    while term.process.isalive() and time.time() < deadline:
        time.sleep(0.2)
    alive = term.process.isalive()
    if alive:
        term.process.terminate(force=True)
    time.sleep(0.3)
    raw = "".join(term.raw)
    (out / "raw.txt").write_text(raw.encode("unicode_escape").decode("ascii"), encoding="utf-8")
    checks = [
        f"ground asked (OSC 11): {raw.count(chr(27) + ']11;')}",
        f"ground given back (OSC 111): {raw.count(chr(27) + ']111')}",
        f"alternate screen entered: {raw.count(chr(27) + '[?1049h')}, left: {raw.count(chr(27) + '[?1049l')}",
        f"cursor hidden: {raw.count(chr(27) + '[?25l')}, shown: {raw.count(chr(27) + '[?25h')}",
        f"ended by itself: {not alive}",
    ]
    (out / "checks.txt").write_text("\n".join(checks) + "\n", encoding="utf-8")
    print("\n".join(checks))
    if failed:
        print(failed)
        sys.exit(1)


if __name__ == "__main__":
    main()
