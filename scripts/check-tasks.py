#!/usr/bin/env python3
"""Checks that work which serves for as long as its process runs is started so it is made again
after a fault.

A task or thread whose body loops, started with a plain spawn, is gone for good where it stops on a
fault: what it served is unserved until the process starts again (`fastctx_platform::lasting`,
history note `fault-containment`). This finds, by the shape of the code, every spawn of a task or a
thread in the crates whose body holds a `loop`, `while` or `for` and that is not
`lasting::spawn`/`lasting::spawn_on`. Each must be made lasting, or be named in
`scripts/check-tasks-allow.txt` with why it may end on a fault: its loop is bounded, it serves one
connection or one caller that is told of the fault, or something else makes it again.

    python scripts/check-tasks.py [--list]

Exits 1 when a spawn is neither lasting nor allowed, or the allow list names one that is no more.
--list prints every spawn found with a loop, allowed or not.
"""
import argparse
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ALLOW = ROOT / "scripts" / "check-tasks-allow.txt"
# The ways a task or thread is started: plain ones only, `lasting::` is what is asked for.
SPAWN = re.compile(r"(?<![\w:])(?:(?:fastctx_platform::)?task::spawn(?:_on)?|tokio::spawn|tokio::task::spawn|"
                   r"std::thread::spawn|thread::spawn|(?:std::thread::)?Builder::new\(\)[^;]*?\.spawn)\s*\(")
LOOPS = re.compile(r"(?<![\w])(loop\s*\{|while\s|for\s+[\w(),\s]+\s+in\s)")
FN = re.compile(r"\bfn\s+([A-Za-z_][A-Za-z0-9_]*)")


def blank(text):
    """`text` with its comments, strings and character literals blanked out, its length kept."""
    out, at, n = [], 0, len(text)
    while at < n:
        two = text[at:at + 2]
        if two == "//":
            end = text.find("\n", at)
            end = n if end < 0 else end
            out.append(" " * (end - at))
            at = end
        elif two == "/*":
            end = text.find("*/", at + 2)
            end = n if end < 0 else end + 2
            out.append(re.sub(r"[^\n]", " ", text[at:end]))
            at = end
        elif text[at] == '"' or (text[at] == "r" and re.match(r'r#*"', text[at:at + 8]) and not text[at - 1:at].isalnum()):
            raw = re.match(r'r(#*)"', text[at:at + 8])
            if raw:
                close = '"' + raw.group(1)
                end = text.find(close, at + len(raw.group(0)))
                end = n if end < 0 else end + len(close)
            else:
                end = at + 1
                while end < n and text[end] != '"':
                    end += 2 if text[end] == "\\" else 1
                end += 1
            out.append(re.sub(r"[^\n]", " ", text[at:end]))
            at = end
        elif text[at] == "'" and re.match(r"'(\\.|[^\\'])'", text[at:at + 4]):
            literal = re.match(r"'(\\.|[^\\'])'", text[at:at + 4]).group(0)
            out.append(" " * len(literal))
            at += len(literal)
        else:
            out.append(text[at])
            at += 1
    return "".join(out)


def argument(code, start):
    """The text of the call's arguments, from just after its `(` to its matching `)`."""
    depth, at = 1, start
    while at < len(code) and depth:
        if code[at] in "([{":
            depth += 1
        elif code[at] in ")]}":
            depth -= 1
        at += 1
    return code[start:at - 1]


def spawns():
    """Each plain spawn whose body loops: (file, enclosing function, line)."""
    found = []
    for path in sorted((ROOT / "crates").rglob("*.rs")):
        relative = path.relative_to(ROOT).as_posix()
        if "/tests/" in relative or relative.endswith("_test.rs") or "/benches/" in relative:
            continue
        text = path.read_text(encoding="utf-8", errors="replace")
        code = blank(text)
        # Code under a test configuration does not serve a process.
        test_spans = []
        for match in re.finditer(r"#\[cfg\(test\)\]\s*mod\s+\w+\s*\{", code):
            body = argument(code, match.end())
            test_spans.append((match.start(), match.end() + len(body)))
        for match in SPAWN.finditer(code):
            if any(begin <= match.start() <= end for begin, end in test_spans):
                continue
            body = argument(code, match.end())
            if not LOOPS.search(body):
                continue
            before = code[:match.start()]
            names = FN.findall(before)
            function = names[-1] if names else "?"
            line = before.count("\n") + 1
            found.append((relative, function, line))
    return found


def allowed():
    """The allow list: `file::function` to why."""
    named = {}
    if not ALLOW.exists():
        return named
    for number, line in enumerate(ALLOW.read_text(encoding="utf-8").splitlines(), 1):
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        where, _, why = line.partition(" ")
        if not why.strip():
            sys.exit(f"{ALLOW.name}:{number}: {where} says no reason")
        named[where] = why.strip()
    return named


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--list", action="store_true")
    args = parser.parse_args()
    found, allow = spawns(), allowed()
    keys = {f"{file}::{function}" for file, function, _ in found}
    bad = [(file, function, line) for file, function, line in found if f"{file}::{function}" not in allow]
    stale = sorted(key for key in allow if key not in keys)
    if args.list:
        for file, function, line in found:
            key = f"{file}::{function}"
            print(f"{'allowed' if key in allow else 'PLAIN  '} {file}:{line} in {function}")
    for file, function, line in bad:
        print(f"{file}:{line}: a task or thread that loops, in {function}, is started plainly: "
              f"start it with fastctx_platform::lasting::spawn, or name {file}::{function} in "
              f"{ALLOW.relative_to(ROOT).as_posix()} with why it may end on a fault")
    for key in stale:
        print(f"{ALLOW.relative_to(ROOT).as_posix()}: {key} starts no looping task any more; take it out")
    print(f"{len(found)} looping spawns found; {len(found) - len(bad)} allowed; {len(bad)} plain; {len(stale)} stale")
    return 1 if bad or stale else 0


if __name__ == "__main__":
    sys.exit(main())
