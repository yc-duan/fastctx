#!/usr/bin/env python3
"""Checks that what a person can ask of the World in the app, a command can ask too (design-2 §7).

Every variant of the calls a node answers (`Call`) and of the changes and actions those carry
(`AccountChange`, `Management`, `Control`, `McpCall`, `DataCall`, `ViewCall`, `HubMoveRequest`) is
either written in the command line's source, `crates/fastctx/src`, or named in
`scripts/check-cli-reach-allow.txt` with why no command asks it: the World's own plumbing, what
only an interface on a screen does, or what a person alone may do.

    python scripts/check-cli-reach.py [--list]

Exits 1 when a variant is neither reached nor allowed, or the allow list names one that is reached
or is no more. --list prints each variant and how it stands.
"""
import argparse
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ALLOW = ROOT / "scripts" / "check-cli-reach-allow.txt"
TYPES = ROOT / "crates" / "fastctx-types" / "src"
CLI = ROOT / "crates" / "fastctx" / "src"
ENUMS = [
    ("Call", TYPES / "calls.rs"),
    ("AccountChange", TYPES / "accounts.rs"),
    ("Management", TYPES / "management.rs"),
    ("Control", TYPES / "session" / "control.rs"),
    ("McpCall", TYPES / "mcp.rs"),
    ("DataCall", TYPES / "data.rs"),
    ("ViewCall", TYPES / "update" / "view.rs"),
    ("HubMoveRequest", TYPES / "hub_move.rs"),
]
VARIANT = re.compile(r"^    ([A-Z][A-Za-z0-9]*)\b")


def variants(name, path):
    """The variants of `pub enum name` in `path`, by their lines at the enum's first indent."""
    text = path.read_text(encoding="utf-8")
    start = re.search(r"^pub enum " + name + r"\b[^\n]*\{\n", text, re.M)
    if not start:
        sys.exit(f"no enum {name} in {path}")
    found, depth = [], 1
    for line in text[start.end():].splitlines():
        if depth == 1:
            match = VARIANT.match(line)
            if match:
                found.append(match.group(1))
        depth += line.count("{") - line.count("}") + line.count("(") - line.count(")")
        if depth <= 0:
            break
    return found


def written():
    """Every `Enum::Variant` written in the command line's source."""
    seen = set()
    for path in CLI.rglob("*.rs"):
        for match in re.finditer(r"\b([A-Z][A-Za-z0-9]*)::([A-Z][A-Za-z0-9]*)\b", path.read_text(encoding="utf-8")):
            seen.add(f"{match.group(1)}::{match.group(2)}")
    return seen


def allowed():
    entries = {}
    for number, line in enumerate(ALLOW.read_text(encoding="utf-8").splitlines(), 1):
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        name, _, why = line.partition(" ")
        if not why.strip():
            sys.exit(f"{ALLOW.name}:{number}: {name} says no why")
        entries[name] = why.strip()
    return entries


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--list", action="store_true")
    args = parser.parse_args()
    seen, allow = written(), allowed()
    every = [f"{name}::{variant}" for name, path in ENUMS for variant in variants(name, path)]
    bad = 0
    for name in every:
        reached, excused = name in seen, name in allow
        if args.list:
            print(f"{'reached' if reached else 'allowed' if excused else 'MISSING'}  {name}")
        if reached and excused:
            print(f"{name} has a command now; take it out of {ALLOW.name}")
            bad += 1
        elif not reached and not excused:
            print(f"{name} has no command and is not in {ALLOW.name}")
            bad += 1
    for name in sorted(set(allow) - set(every)):
        print(f"{ALLOW.name} names {name}, which is no more")
        bad += 1
    if bad:
        sys.exit(1)
    print(f"each of {len(every)} variants has a command or a reason in {ALLOW.name}")


if __name__ == "__main__":
    main()
