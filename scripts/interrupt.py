#!/usr/bin/env python3
"""The interrupt drill: words sent while a turn works, then the turn stopped.

One node in a fresh directory, in a network of its own, and the official Claude Code pointed at a
stand-in model here, as in `peak.py`: no account, no key, no request to any vendor. Each round
opens a conversation whose turn calls the World's `run` again and again, each call a command of a
few seconds. While a command runs, words are sent to the conversation; once the stand-in has seen
them, the turn is stopped. Each round tells:

- how long the words took to reach the model (the stand-in seeing them in a request it is sent);
- how long the stop took to end the turn (the `talk` that opened it telling the turn's end);
- whether anything was answered as busy, or the node's log tells of anything stuck.

    python3 scripts/interrupt.py --kernel PROGRAM --claude CLAUDE --root NEW_DIRECTORY
        [--rounds 5] [--slow-build SECONDS] [--slow-agents SECONDS] [--earlier-ways JSON]

With --slow-build every build of a conversation's timeline takes that long while it holds the
conversation's producers (`FASTCTX_LAB_SLOW_AT=timeline-build:SECONDS`), as reading a long history
from its start after a compaction does. With --slow-agents `claude agents` takes that long, as a
slow host does. With --earlier-ways the node's `earlier-ways.json` says it: `{"delivery":
"earlier"}` hands words over as the release before did. The numbers are kept in
`ROOT/interrupt.json`. Linux, root, iproute2 and unshare; tested with Claude Code 2.1.322.
"""
import argparse
import json
import os
import re
import signal
import statistics
import subprocess
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import peak  # noqa: E402

WORK = re.compile(r"\[\[work:\s*(\d+)\s*\|\s*([\d.]+)\s*\|\s*(.*?)\]\]", re.S)
MID = re.compile(r"#mid-\d+\b")
BUSY = re.compile(r"\bis busy\b", re.I)


class Model(peak.Model):
    """The stand-in: a turn that makes call after call of `run`, and the moment each word was seen."""

    seen = {}

    def answer(self, request, number):
        tools = request.get("tools") or []
        messages = request.get("messages", [])
        for message in messages:
            if message.get("role") == "user":
                for text in peak.texts(message.get("content")):
                    for mark in MID.findall(text):
                        with self.lock:
                            self.seen.setdefault(mark, time.monotonic())
        words, calls = "", 0
        for message in reversed(messages):
            content = message.get("content")
            if message.get("role") == "assistant" and isinstance(content, list):
                calls += sum(1 for block in content if isinstance(block, dict) and block.get("type") == "tool_use")
            elif message.get("role") == "user":
                marked = [text for text in peak.texts(content) if WORK.search(text)]
                if marked:
                    words = marked[-1]
                    break
        found = WORK.search(words)
        running = peak.tool(tools, "run")
        if not found or not running:
            return [{"type": "text", "text": "ok"}]
        count, command = int(found.group(1)), found.group(3).strip()
        if calls >= count:
            return [{"type": "text", "text": "Every call was made."}]
        return [{"type": "text", "text": f"Call {calls + 1} of {count}."},
                {"type": "tool_use", "id": f"toolu_interrupt_{peak.STARTED}_{number}", "name": running,
                 "input": {"command": command}}]


class Talk:
    """A `fastctx talk` that runs on its own, its output read as it comes."""

    def __init__(self, lab, *args):
        self.began = time.monotonic()
        self.lines = []
        self.ended = None
        self.process = subprocess.Popen([lab.kernel, "talk", *args], env=lab.env, cwd=lab.root, text=True,
                                        stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        self.reader = threading.Thread(target=self.read, daemon=True)
        self.reader.start()

    def read(self):
        for line in self.process.stdout:
            self.lines.append((time.monotonic(), line.rstrip("\n")))
        self.process.wait()
        self.ended = time.monotonic()

    def opened(self, within=120):
        """The conversation it opened."""
        end = time.monotonic() + within
        while time.monotonic() < end:
            for _, line in self.lines:
                found = re.match(r"=== opened (\S+) on ", line)
                if found:
                    return found.group(1)
            time.sleep(0.05)
        raise RuntimeError("the conversation did not open: " + " | ".join(line for _, line in self.lines[-10:]))

    def turn_end(self):
        """When it told a turn's end, and how."""
        for at, line in self.lines:
            if line.startswith("── ") and "turn started" not in line:
                return at, line
        return None, None

    def text(self):
        return "\n".join(line for _, line in self.lines)

    def close(self, within=60):
        try:
            self.process.wait(timeout=within)
        except subprocess.TimeoutExpired:
            self.process.kill()
        self.reader.join(timeout=5)


def until(probe, within, every=0.05):
    end = time.monotonic() + within
    while time.monotonic() < end:
        found = probe()
        if found:
            return found
        time.sleep(every)
    return None


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--kernel", required=True)
    parser.add_argument("--claude", required=True)
    parser.add_argument("--root", required=True)
    parser.add_argument("--rounds", type=int, default=5)
    parser.add_argument("--slow-build", type=float, default=0.0)
    parser.add_argument("--slow-agents", type=float, default=0.0)
    parser.add_argument("--earlier-ways", metavar="JSON")
    parser.add_argument("--inside", action="store_true", help=argparse.SUPPRESS)
    args = parser.parse_args()
    if os.geteuid() != 0:
        parser.error("run as root inside a disposable Linux environment")
    if not args.inside:
        if Path(args.root).exists():
            parser.error("the drill's root must not exist")
        return subprocess.call(["unshare", "--net", "--mount", "--propagation", "private", sys.executable,
                                str(Path(__file__).resolve()), *sys.argv[1:], "--inside"])
    subprocess.run(["ip", "link", "set", "lo", "up"], check=True)
    if subprocess.check_output(["ip", "route"]).strip():
        parser.error("the drill's network must have no way out")
    args.agents = 20
    node_env = {"FASTCTX_LAB_SLOW_AT": f"timeline-build:{args.slow_build}"} if args.slow_build else {}
    claude = None
    if args.slow_agents:
        # `claude agents` as a slow host answers it; everything else as it is.
        Path(args.root + "-shim").mkdir(parents=True, exist_ok=True)
        claude = Path(args.root + "-shim") / "claude"
        claude.write_text(f'#!/bin/sh\n[ "$1" = agents ] && sleep {args.slow_agents}\n'
                          f'exec {Path(args.claude).resolve()} "$@"\n')
        claude.chmod(0o755)
    earlier = json.loads(args.earlier_ways) if args.earlier_ways else None
    lab, passed, rounds = None, [], []

    def check(label, ok, detail=""):
        passed.append(bool(ok))
        print(f"{'PASS' if ok else 'FAIL'} {label}" + (f"\n     {detail}" if detail and not ok else ""), flush=True)

    try:
        lab = peak.Lab(args, model=Model, node_env=node_env, earlier=earlier, claude=claude)
        command = f"on {lab.machine} <<'RUN'\nsleep 4; echo step\nRUN"
        for index in range(args.rounds):
            mark = f"#mid-{index}"
            opening = Talk(lab, "--open", "claude", "--model", "claude-fable-5-2", f"[[work: 40 | 4 | {command}]] round {index}")
            conversation = opening.opened()
            # Two calls made: a command of the turn runs now.
            if not until(lambda: Model.requests and sum(1 for _, line in opening.lines if "Call " in line) >= 2, 120):
                raise RuntimeError(f"round {index}: the turn made no calls: {opening.text()[-400:]}")
            time.sleep(1.0)
            sent = time.monotonic()
            speaking = Talk(lab, conversation, f"{mark} one more thing, said while the command runs")
            seen = until(lambda: Model.seen.get(mark), 180)
            time.sleep(0.5)
            stopping = time.monotonic()
            stop = subprocess.run([lab.kernel, "stop", conversation], env=lab.env, cwd=lab.root, text=True,
                                  capture_output=True, timeout=180)
            stopped = time.monotonic()
            ended = until(lambda: opening.turn_end()[0], 180)
            opening.close()
            speaking.close()
            told = opening.text() + "\n" + speaking.text() + "\n" + stop.stdout + stop.stderr
            measure = {
                "round": index,
                "words_to_model_s": round(seen - sent, 2) if seen else None,
                "stop_command_s": round(stopped - stopping, 2),
                "stop_to_turn_end_s": round(ended - stopping, 2) if ended else None,
                "turn_end": opening.turn_end()[1],
                "busy": [line for line in told.splitlines() if BUSY.search(line)][:5],
                "stop_said": (stop.stdout + stop.stderr).strip()[-200:],
            }
            rounds.append(measure)
            print(json.dumps(measure, ensure_ascii=False), flush=True)
            time.sleep(2)
        log = lab.node_log().splitlines()
        bad = [line for line in log if peak.BAD_LINES.search(line)]
        check(f"the words reached the model in every round ({args.rounds})",
              all(measure["words_to_model_s"] is not None for measure in rounds))
        check("every stop ended its turn", all(measure["stop_to_turn_end_s"] is not None for measure in rounds))
        check("nothing was answered as busy", not any(measure["busy"] for measure in rounds),
              [measure["busy"] for measure in rounds if measure["busy"]][:3])
        check("the node's log has no lock out of order, nothing stuck, no gate held over a wait outside, no panic",
              not bad, bad[:12])
        numbers = {key: [measure[key] for measure in rounds if measure[key] is not None]
                   for key in ("words_to_model_s", "stop_command_s", "stop_to_turn_end_s")}
        summary = {key: {"median": round(statistics.median(values), 2), "max": max(values)} for key, values in numbers.items() if values}
        summary.update(rounds=rounds, slow_build=args.slow_build, slow_agents=args.slow_agents, earlier_ways=earlier)
        (lab.root / "interrupt.json").write_text(json.dumps(summary, indent=2, ensure_ascii=False))
        for key, value in summary.items():
            if key != "rounds":
                print(f"  {key}: {value}")
    except Exception as error:  # noqa: BLE001 - a failed setup is a failed drill, told with what it left
        check("the drill completed", False, f"{type(error).__name__}: {error}")
    finally:
        if lab is not None:
            if not all(passed):
                print("--- node.log (last 40 lines) ---")
                print("\n".join(lab.node_log().splitlines()[-40:]))
            lab.close()
            print(f"lab: {lab.root}")
        namespace = os.readlink("/proc/self/ns/net")
        for path in Path("/proc").iterdir():
            if path.name.isdigit() and int(path.name) != os.getpid():
                try:
                    if os.readlink(path / "ns/net") == namespace:
                        os.kill(int(path.name), signal.SIGTERM)
                except OSError:
                    pass
    return 0 if passed and all(passed) else 1


if __name__ == "__main__":
    sys.exit(main())
