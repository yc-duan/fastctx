"""Plays a TUI script (the script driver's steps) against the real program
in tmux, as a Linux user runs it: keys go in with `send-keys`, screens come
out with `capture-pane`, plain (.txt) and with their colours (.ans, which
ans_cells.py turns into cells on the desktop). What the program wrote to
the pane is kept too (raw.txt, from `pipe-pane`), with checks.txt saying
what it shows of the ground asked for, the alternate screen and the cursor.

    python3 tmux_drive.py <script> <out-dir> <COLSxROWS> -- <command...>
"""
from pathlib import Path
import os
import shlex
import subprocess
import sys
import time

SOCKET = ["tmux", "-L", "tuilab"]
KEYS = {
    "enter": "Enter", "esc": "Escape", "tab": "Tab", "backtab": "BTab", "space": "Space",
    "backspace": "BSpace", "up": "Up", "down": "Down", "left": "Left", "right": "Right",
    "home": "Home", "end": "End", "pgup": "PPage", "pgdn": "NPage", "delete": "DC",
}


def tmux(*args, check=True):
    return subprocess.run([*SOCKET, *args], capture_output=True, text=True, check=check).stdout


def send(name):
    if name in KEYS:
        tmux("send-keys", "-t", "run", KEYS[name])
    elif name.startswith("f") and name[1:].isdigit():
        tmux("send-keys", "-t", "run", name.upper())
    elif name.startswith("ctrl+") and len(name) == 6:
        tmux("send-keys", "-t", "run", f"C-{name[-1]}")
    elif len(name) == 1:
        tmux("send-keys", "-t", "run", "-l", name)
    else:
        raise SystemExit(f"no such key: {name}")


def screen(colours=False):
    # -N keeps the spaces at the ends of lines, whose ground counts.
    return tmux("capture-pane", "-t", "run", "-p", *(["-e", "-N"] if colours else []), check=False)


# The ground of the row the keys are on, as `capture-pane -e` writes it:
# the warm black theme's cursor in 24-bit colour unless told otherwise.
CURSOR = os.environ.get("CURSOR_SGR", "48;2;59;45;40")


def on_line():
    """The text of the row the keys are on, or None."""
    coloured = screen(colours=True).split("\n")
    plain = screen().split("\n")
    for number, line in enumerate(coloured):
        if CURSOR in line and number < len(plain):
            return plain[number]
    return None


def alive():
    return subprocess.run([*SOCKET, "has-session", "-t", "run"], capture_output=True).returncode == 0


def main():
    args = sys.argv[1:]
    at = args.index("--")
    (script, out, size), command = args[:at], args[at + 1:]
    cols, rows = size.split("x")
    out = Path(out)
    out.mkdir(parents=True, exist_ok=True)
    (out / "size.txt").write_text(size)
    raw = out / "raw.bin"
    subprocess.run([*SOCKET, "kill-server"], capture_output=True)
    # The program starts a moment after the pane, so that what it writes
    # from its first byte is piped out.
    line = "sleep 1; exec " + " ".join(shlex.quote(part) for part in command)
    tmux("new-session", "-d", "-s", "run", "-x", cols, "-y", rows, line)
    tmux("set-option", "-s", "escape-time", "10")
    tmux("pipe-pane", "-t", "run", "-o", f"cat > {shlex.quote(str(raw))}")
    failed = None
    for number, text in enumerate(Path(script).read_text(encoding="utf-8").splitlines(), 1):
        text = text.strip()
        if not text or text.startswith("#"):
            continue
        step, _, rest = text.partition(" ")
        if step == "key":
            send(rest)
            time.sleep(0.05)
        elif step == "type":
            tmux("send-keys", "-t", "run", "-l", rest)
        elif step == "wait":
            time.sleep(int(rest) / 1000)
        elif step == "until":
            words, _, limit = rest.rpartition(" ")
            if not words:
                words, limit = rest, "8000"
            deadline = time.time() + int(limit) / 1000
            while words not in screen() and time.time() < deadline:
                time.sleep(0.1)
            if words not in screen():
                failed = f"line {number}: 「{words}」 never came"
                break
        elif step == "seek":
            for _ in range(40):
                line = on_line()
                if line is not None and rest in line:
                    break
                send("down")
                time.sleep(0.2)
            else:
                failed = f"line {number}: the keys never came to 「{rest}」"
                break
        elif step == "shot":
            time.sleep(0.2)
            (out / f"{rest}.txt").write_text(screen(), encoding="utf-8")
            (out / f"{rest}.ans").write_text(screen(colours=True), encoding="utf-8")
    (out / "end.txt").write_text(screen(), encoding="utf-8")
    for keys, pause in (("esc", 0.3), ("q", 0.8), ("enter", 0)):
        if alive():
            send(keys)
            time.sleep(pause)
    deadline = time.time() + 6
    while alive() and time.time() < deadline:
        time.sleep(0.2)
    ended = not alive()
    subprocess.run([*SOCKET, "kill-server"], capture_output=True)
    time.sleep(0.3)
    data = raw.read_bytes().decode("utf-8", "replace") if raw.exists() else ""
    (out / "raw.txt").write_text(data.encode("unicode_escape").decode("ascii"), encoding="utf-8")
    esc = "\x1b"
    checks = [
        f"ground asked (OSC 11): {data.count(esc + ']11;')}",
        f"ground given back (OSC 111): {data.count(esc + ']111')}",
        f"alternate screen entered: {data.count(esc + '[?1049h')}, left: {data.count(esc + '[?1049l')}",
        f"cursor hidden: {data.count(esc + '[?25l')}, shown: {data.count(esc + '[?25h')}",
        f"clipboard written (OSC 52): {data.count(esc + ']52;')}",
        f"ended by itself: {ended}",
    ]
    (out / "checks.txt").write_text("\n".join(checks) + "\n", encoding="utf-8")
    print("\n".join(checks))
    if failed:
        print(failed)
        sys.exit(1)


if __name__ == "__main__":
    main()
