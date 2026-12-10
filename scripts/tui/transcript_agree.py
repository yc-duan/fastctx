"""A conversation is told in two places that must agree: the host's own
record of it (Claude Code's session file, or Codex's rollout) and the
terminal interface's layout of it (crates/fastctx-tui/examples/
transcript_text.rs). Every message the user sent and every answer the host
wrote must appear in the layout among the user's words or the answers, in
the order recorded, as many times as recorded.

    python transcript_agree.py [resident...]

With no residents, every conversation of the logins named is compared.
FASTCTX_HOME names the World; CARGO_TARGET_DIR holds the built example
(`cargo build -p fastctx-tui --features preview --example transcript_text`);
TUI_STANDIN_HOMES names the logins' directories whose records are read, as
`claude=DIR;codex=DIR`. Prints one line a conversation and each
disagreement under it; exits 1 when there is one.
"""
from pathlib import Path
import json
import os
import re
import subprocess
import sys

TARGET = os.environ.get("CARGO_TARGET_DIR", "target")
LAYOUT = str(Path(TARGET) / "debug" / "examples" / ("transcript_text.exe" if os.name == "nt" else "transcript_text"))
HOMES = {
    agent: Path(directory)
    for agent, _, directory in (part.partition("=") for part in os.environ.get("TUI_STANDIN_HOMES", "").split(";"))
    if directory
}
# The command runs as the user, not as a command of a session's job.
ENV = {k: v for k, v in os.environ.items() if not k.startswith("FASTCTX_") or k == "FASTCTX_HOME"}


def residents():
    """Every conversation the World knows, as its `about`."""
    out = subprocess.run([LAYOUT, "--residents"], capture_output=True, text=True, encoding="utf-8", env=ENV)
    if out.returncode != 0:
        sys.exit(f"listing the conversations failed: {out.stderr.strip()[:300]}")
    return [json.loads(line) for line in out.stdout.splitlines() if line.startswith("{")]


def record_of(about):
    """The host's file for the conversation, or None."""
    agent, session = about["host"]["agent"], about.get("session")
    home = HOMES.get(agent)
    if not session or home is None:
        return None
    pattern = f"projects/*/{session}.jsonl" if agent == "claude" else f"sessions/**/rollout-*{session}.jsonl"
    files = sorted(home.glob(pattern))
    return files[0] if files else None


def said_in(record, agent):
    """What the record says the user sent and the host answered, in order."""
    said = []
    # Where in `said` Codex's current task began: a compaction is a task of
    # its own, whose one answer is the summary it wrote.
    task = 0
    for line in record.read_text(encoding="utf-8").splitlines():
        try:
            entry = json.loads(line)
        except ValueError:
            continue
        if agent == "claude":
            message = entry.get("message") or {}
            if entry.get("isMeta") or entry.get("isCompactSummary") or entry.get("isSidechain"):
                continue
            # What Claude Code writes in its own name, as for a turn stopped.
            if message.get("model") == "<synthetic>":
                continue
            content = message.get("content")
            blocks = [{"type": "text", "text": content}] if isinstance(content, str) else (content or [])
            kind = {"user": "user", "assistant": "answer"}.get(entry.get("type"))
            for block in blocks:
                if kind and isinstance(block, dict) and block.get("type") == "text" and block.get("text", "").strip():
                    said.append((kind, block["text"]))
        else:
            payload = entry.get("payload") or {}
            if entry.get("type") == "event_msg" and payload.get("type") == "task_started":
                task = len(said)
            if entry.get("type") == "compacted":
                # The summary a compaction wrote is not an answer anyone reads.
                del said[task:]
                continue
            if entry.get("type") != "response_item" or payload.get("type") != "message":
                continue
            kind = {"user": "user", "assistant": "answer"}.get(payload.get("role"))
            for block in payload.get("content") or []:
                if kind and block.get("type") in ("input_text", "output_text") and block.get("text", "").strip():
                    said.append((kind, block["text"]))
    kept = []
    for kind, text in said:
        text = told_body(text) if kind == "user" else text
        if text is not None:
            kept.append((kind, text))
    return kept


PLUGIN = "The fastctx-world plugin sent a message:"
FROM_FASTCTX = "A message from fastctx, not typed by the user"


def told_body(text):
    """The words of a message that the interface shows as written, or None
    for what it says in its own words or does not show: the host's own
    context, the World's notices (a command ended, a colleague answered,
    the history changed). Words someone named sent come under a head
    `=== from NAME ===`; their body is what is shown."""
    lines = text.strip().split("\n")
    if lines and lines[0].startswith(PLUGIN):
        lines = lines[1:]
    if lines and lines[0].startswith(FROM_FASTCTX):
        lines = lines[1:]
    while lines and not lines[0].strip():
        lines = lines[1:]
    if not lines:
        return None
    head = lines[0].strip()
    # The host's own context, and the World's note of what the user attached
    # (shown under the words as the files themselves).
    if head.startswith(("<", "# AGENTS.md instructions", "The user attached these files", "The goal ")):
        return None
    # What the World itself sends under its own name, as the note of the
    # files the user attached, is shown as what it is about.
    if head.startswith("=== from fastctx"):
        return None
    if head.startswith("=== from ") and head.endswith("==="):
        body = "\n".join(lines[1:]).strip()
        # What the World adds under the words: how the one who sent them
        # stands, under heads of its own.
        body = body.split("\n=== ")[0].strip()
        # Our plugin's word to the model on how the message came.
        body = body.split("\n\nThis is how Claude Code surfaces a prompt")[0].strip()
        return body or None
    if head.startswith("=== ") and " ===" in head:
        return None
    return "\n".join(lines)


def plain(text):
    return re.sub(r"[\s*_`#>]", "", text)


def blocks_of(layout):
    """The layout's items by kind: what the user said, what the agent
    wrote in answer, and the rest, each as plain text run together."""
    kinds = {"heard": [], "message": [], "other": []}
    kind = "other"
    for line in layout.splitlines():
        if line.startswith("\x01"):
            kind = line[1:]
            kinds.setdefault(kind, [])
            kinds[kind].append("")
            continue
        if kinds[kind]:
            kinds[kind][-1] += line + "\n"
    return {kind: [plain(block) for block in found] for kind, found in kinds.items()}


def compare(about):
    record = record_of(about)
    if record is None:
        return None, ["no record of the host found"]
    agent = about["host"]["agent"]
    said = said_in(record, agent)
    env = dict(ENV, TRANSCRIPT_KINDS="1")
    out = subprocess.run([LAYOUT, about["id"], about["machine"], "400"], capture_output=True, text=True,
                         encoding="utf-8", env=env)
    if out.returncode != 0:
        return len(said), [f"the layout failed: {out.stderr.strip()[:200]}"]
    drawn = blocks_of(out.stdout)
    # What the user said is looked for among what is drawn as their words;
    # an answer, among the answers.
    where = {"user": "".join(drawn["heard"]), "answer": "".join(drawn["message"])}
    wrong = []
    at = {"user": 0, "answer": 0}
    for kind, text in said:
        wanted = plain(text)
        found = where[kind].find(wanted, at[kind])
        if found < 0:
            elsewhere = where[kind].find(wanted)
            how = "earlier than recorded" if elsewhere >= 0 else "not drawn"
            wrong.append(f"{kind} {how}: {text.strip()[:80]!r}")
            continue
        at[kind] = found + len(wanted)
    for kind in ("user", "answer"):
        counts = {}
        for one, text in said:
            if one == kind:
                counts[plain(text)] = counts.get(plain(text), 0) + 1
        for wanted, times in counts.items():
            if len(wanted) < 6:
                continue
            shown = where[kind].count(wanted)
            inside = sum(other_times for other, other_times in counts.items() if other != wanted and wanted in other)
            if shown > times + inside:
                wrong.append(f"{kind} drawn {shown} times, recorded {times}: {wanted[:60]!r}")
    return len(said), wrong


def main():
    from concurrent.futures import ThreadPoolExecutor

    known = {about["id"]: about for about in residents()}
    asked = sys.argv[1:] or [rid for rid, about in known.items() if about["host"]["agent"] in HOMES]
    disagreed = 0
    missing = [rid for rid in asked if rid not in known]
    for rid in missing:
        print(f"{rid}: not known to the World", flush=True)
    with ThreadPoolExecutor(max_workers=6) as pool:
        results = pool.map(lambda rid: (rid, compare(known[rid])), [rid for rid in asked if rid in known])
        for rid, (count, wrong) in results:
            if count is None:
                print(f"{rid}: {wrong[0]}", flush=True)
                continue
            print(f"{rid}: {count} said, {'agrees' if not wrong else f'{len(wrong)} disagreements'}", flush=True)
            for line in wrong:
                print(f"    {line}", flush=True)
            disagreed += bool(wrong)
    sys.exit(1 if disagreed or missing else 0)


if __name__ == "__main__":
    main()
