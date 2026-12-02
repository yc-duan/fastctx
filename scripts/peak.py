#!/usr/bin/env python3
"""The peak drill: several conversations at once, each with many subagents at work.

One node in a fresh directory, in a network of its own, and the official Claude Code pointed at a
stand-in model here: no account, no key, no request to any vendor. CONVERSATIONS conversations are
opened at once. In each the stand-in has Claude Code start AGENTS subagents, and each subagent
makes STEPS calls of the World's `run`, saying a few words before each.

While they work the node is measured from outside: its processor time, what it read and wrote,
each database writer's share, and its own readings where the kernel keeps them (rows changed by
table, pages added to each log). The drill checks that every conversation's turn ends, that as
many subagents asked the stand-in as were started and each made its calls, and that the node's
log tells of nothing stuck, no lock out of order and no panic. The measures are printed and kept
(`ROOT/peak.json`), a whole and per subagent step: for comparing one kernel with another on the
same machine. This drill judges none of them.

    python3 scripts/peak.py --kernel PROGRAM --claude CLAUDE --root NEW_DIRECTORY
                            [--conversations 3] [--agents 35] [--steps 4]

Linux, root, iproute2 and unshare; tested with Claude Code 2.1.322. ROOT must not exist.
"""
import argparse
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

PORT = 18765
# How long the stand-in is not asked before the work counts as over.
QUIET = 5.0
STARTED = int(time.time())
WORK = re.compile(r"\[\[(agents|steps):\s*(\d+)\s*(?:\|\s*(.*?))?\]\]", re.S)
BAD_LINES = re.compile(r"lock order:|stuck for \d+ s|in a circle|held outside:|panicked at", re.I)


def texts(content):
    if isinstance(content, str):
        return [content]
    return [block.get("text", "") for block in content or [] if isinstance(block, dict) and block.get("type") == "text"]


def plan(messages):
    """The latest words that say what to do, and how many tool calls were made since."""
    calls = 0
    for message in reversed(messages):
        content = message.get("content")
        if message.get("role") == "assistant":
            calls += sum(1 for block in content if isinstance(block, dict) and block.get("type") == "tool_use") \
                if isinstance(content, list) else 0
        elif message.get("role") == "user":
            marked = [text for text in texts(content) if WORK.search(text)]
            if marked:
                return marked[-1], calls
    return "", calls


def tool(tools, *names):
    for offered in tools or []:
        name = offered.get("name", "")
        if any(name == wanted or name.endswith("__" + wanted) for wanted in names):
            return name
    return None


class Model(BaseHTTPRequestHandler):
    """The stand-in: Anthropic's Messages API as Claude Code asks it."""

    protocol_version = "HTTP/1.1"
    lock = threading.Lock()
    requests = 0
    # Calls of `run` made, by the worker's own words; the workers that said they were done; subagents
    # started, by conversation; when the stand-in was last asked.
    steps = {}
    done = set()
    started = {}
    asked = 0.0

    def log_message(self, *_):
        pass

    def reply(self, body):
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        self.reply(b"{}")

    def do_POST(self):
        raw = self.rfile.read(int(self.headers.get("content-length", 0)))
        if "count_tokens" in self.path:
            self.reply(b'{"input_tokens":1000}')
            return
        request = json.loads(raw)
        with self.lock:
            type(self).requests += 1
            type(self).asked = time.monotonic()
            number = type(self).requests
        blocks = self.answer(request, number)
        model = request.get("model", "claude-fable-5-2")
        usage = {"input_tokens": 10, "cache_read_input_tokens": 1000, "cache_creation_input_tokens": 0, "output_tokens": 20}
        stop, details = self.stop_of(request, blocks)
        message = {"id": f"msg_peak_{number}", "type": "message", "role": "assistant", "model": model, "content": [],
                   "stop_reason": None, "stop_sequence": None, "usage": usage}
        told = {"stop_details": details} if details else {}
        if not request.get("stream", False):
            self.reply(json.dumps(dict(message, content=blocks, stop_reason=stop, **told)).encode())
            return
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Connection", "close")
        self.end_headers()
        events = [(0.0, "message_start", {"message": message})]
        for index, block in enumerate(blocks):
            if block["type"] == "text":
                events.append((0.0, "content_block_start", {"index": index, "content_block": {"type": "text", "text": ""}}))
                # Words come a piece at a time, as a model's do.
                piece = max(1, len(block["text"]) // 8)
                for at in range(0, len(block["text"]), piece):
                    events.append((0.03, "content_block_delta", {"index": index, "delta": {
                        "type": "text_delta", "text": block["text"][at:at + piece]}}))
            else:
                events.append((0.0, "content_block_start", {"index": index, "content_block": dict(block, input={})}))
                events.append((0.0, "content_block_delta", {"index": index, "delta": {
                    "type": "input_json_delta", "partial_json": json.dumps(block["input"])}}))
            events.append((0.0, "content_block_stop", {"index": index}))
        events.append((0.0, "message_delta", {"delta": dict({"stop_reason": stop, "stop_sequence": None}, **told),
                                               "usage": {"output_tokens": 20}}))
        events.append((0.0, "message_stop", {}))
        try:
            for wait, kind, body in events:
                if wait:
                    time.sleep(wait)
                self.wfile.write(f"event: {kind}\ndata: {json.dumps(dict(type=kind, **body))}\n\n".encode())
                self.wfile.flush()
        except (BrokenPipeError, ConnectionResetError):
            pass
        self.close_connection = True

    def stop_of(self, request, blocks):
        """How an answer of `blocks` stops, and what its stop says of itself where it says anything."""
        return ("tool_use" if any(block["type"] == "tool_use" for block in blocks) else "end_turn"), None

    def answer(self, request, number):
        """What this request is answered with: a few words, and the calls its words ask for."""
        tools = request.get("tools") or []
        words, calls = plan(request.get("messages", []))
        found = WORK.search(words)
        if not tools or not found:
            return [{"type": "text", "text": "ok"}]
        kind, count, rest = found.group(1), int(found.group(2)), (found.group(3) or "").strip()
        # What follows the marker names whose work this is: its conversation, and its worker.
        whose = " ".join(words[found.end():].split())
        if kind == "agents":
            starting = tool(tools, "Agent", "Task")
            if calls or not starting:
                return [{"type": "text", "text": "Every worker came back." if calls else "No tool starts a subagent here."}]
            with self.lock:
                self.started[whose] = count
            said = [{"type": "text", "text": f"Starting {count} workers, each to make its calls and say when it is done."}]
            return said + [{
                "type": "tool_use", "id": f"toolu_peak_{STARTED}_{number}_{worker}", "name": starting,
                "input": {"description": f"worker {worker}", "subagent_type": "general-purpose",
                          "prompt": f"[[steps: {rest}]] worker {worker} of {count} in {whose}"}}
                for worker in range(count)]
        running = tool(tools, "run")
        if calls >= count or not running:
            with self.lock:
                self.done.add(whose)
            return [{"type": "text", "text": "This worker made its calls." if running else "No run tool was offered."}]
        with self.lock:
            # Asked again for the same call, as Claude Code asks after a request that broke, it is one call.
            self.steps[whose] = max(self.steps.get(whose, 0), calls + 1)
        # A worker's marker carries the command alone after its count.
        return [{"type": "text", "text": f"Call {calls + 1} of {count}: running the command and reading what it prints."},
                {"type": "tool_use", "id": f"toolu_peak_{STARTED}_{number}", "name": running,
                 "input": {"command": rest}}]


class Server(ThreadingHTTPServer):
    """The stand-in's listener: a hundred subagents ask at the same moment."""

    request_queue_size = 1024
    daemon_threads = True


class Lab:
    """A World of its own with a Claude Code login that asks the stand-in.

    Another drill may give its own stand-in (`model`), more of the node's environment (`node_env`)
    and the World's `earlier-ways.json` (`earlier`)."""

    def __init__(self, args, model=None, node_env=None, earlier=None):
        self.root = Path(args.root)
        self.root.mkdir()
        for name in ("bin", "home/.claude", "data/bin"):
            (self.root / name).mkdir(parents=True)
        self.kernel = str(self.root / "data/bin/fastctx")
        shutil.copy2(args.kernel, self.kernel)
        (self.root / "bin/fastctx").symlink_to(self.kernel)
        (self.root / "bin/claude").symlink_to(Path(args.claude).resolve())
        self.env = {
            "PATH": f"{self.root}/bin:/usr/bin:/bin", "HOME": str(self.root / "home"), "LANG": "C.UTF-8",
            "CLAUDE_CONFIG_DIR": str(self.root / "home/.claude"), "FASTCTX_HOME": str(self.root / "data"),
            "FASTCTX_USER_HOME": str(self.root / "home"), "IS_SANDBOX": "1",
            "ANTHROPIC_BASE_URL": f"http://127.0.0.1:{PORT}", "ANTHROPIC_API_KEY": "sk-lab-not-a-key",
            "ANTHROPIC_AUTH_TOKEN": "sk-lab-not-a-token", "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": "1",
            "DISABLE_AUTOUPDATER": "1", "DISABLE_TELEMETRY": "1", "DISABLE_ERROR_REPORTING": "1",
            # Claude Code runs twenty subagents of a conversation at once unless told otherwise, and
            # refuses the rest; the peak drilled is as many as the drill was asked for.
            "CLAUDE_CODE_MAX_CONCURRENT_SUBAGENTS": str(max(20, args.agents)),
            "FASTCTX_UPDATE_RELEASES": "http://127.0.0.1:9/releases"}
        settings = {"env": {key: value for key, value in self.env.items() if key.startswith(("ANTHROPIC_", "CLAUDE_CODE_", "DISABLE_"))},
                    "skipDangerousModePermissionPrompt": True, "permissions": {"defaultMode": "bypassPermissions"}}
        (self.root / "home/.claude/settings.json").write_text(json.dumps(settings))
        onboarding = {"hasCompletedOnboarding": True, "numStartups": 3,
                      "oauthAccount": {"accountUuid": "lab", "emailAddress": "lab@example.invalid",
                                       "organizationUuid": "lab", "organizationName": "Lab"},
                      "customApiKeyResponses": {"approved": ["sk-lab-not-a-key"], "rejected": []}}
        for name in ("home/.claude.json", "home/.claude/.claude.json"):
            (self.root / name).write_text(json.dumps(onboarding))
        # What the node starts finds this lab's programs, not the machine's.
        environment = self.root / "environment"
        environment.write_text(f"PATH={self.env['PATH']}\n")
        subprocess.run(["mount", "--bind", str(environment), "/etc/environment"], check=True)
        self.server = Server(("127.0.0.1", PORT), model or Model)
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        if earlier is not None:
            (self.root / "data/world").mkdir(parents=True, exist_ok=True)
            (self.root / "data/world/earlier-ways.json").write_text(json.dumps(earlier))
        self.node_env = node_env or {}
        for attempt in range(5):
            self.start_node()
            # A command asked of the World while no node serves starts one of its own, without this
            # lab's node environment (its slow and kill points): the node that serves must be the
            # one started here, or the drill would test nothing it was asked to.
            if self.serving() == self.node.pid:
                break
            self.end_world()
        else:
            raise RuntimeError("a node of the lab's own did not come to serve its World")
        self.fastctx("apply", "--target", "claude", "--workbench")
        self.machine = json.loads((self.root / "data/world/machine.json").read_text())["name"]

    def start_node(self):
        output = (self.root / "node-stdio.log").open("a")
        self.node = subprocess.Popen([self.kernel, "node"], env=dict(self.env, **self.node_env), cwd=self.root,
                                     stdout=output, stderr=subprocess.STDOUT)
        output.close()
        end = time.monotonic() + 60
        while self.fastctx("nodes", timeout=5, check=False).returncode != 0:
            if time.monotonic() >= end:
                raise RuntimeError("the node did not start")
            time.sleep(0.2)

    def end_world(self):
        """Ends every process of this lab's World: its node, the World's tools a session runs, the
        sessions, commands; any of them starts a node when none serves."""
        home = f"FASTCTX_HOME={self.root / 'data'}".encode()
        for _ in range(50):
            found = []
            for entry in Path("/proc").iterdir():
                if not entry.name.isdigit() or int(entry.name) == os.getpid():
                    continue
                try:
                    if home in (entry / "environ").read_bytes().split(b"\0"):
                        found.append(int(entry.name))
                except OSError:
                    continue
            if not found:
                break
            for pid in found:
                try:
                    os.kill(pid, 9)
                except ProcessLookupError:
                    pass
            time.sleep(0.2)
        if self.node.poll() is None:
            self.node.wait()

    def fastctx(self, *args, timeout=1800, check=True):
        try:
            done = subprocess.run([self.kernel, *args], env=self.env, cwd=self.root, capture_output=True, text=True, timeout=timeout)
        except subprocess.TimeoutExpired:
            done = subprocess.CompletedProcess(args, -1, "", "it did not return in time")
        if check and done.returncode:
            raise RuntimeError(f"fastctx {' '.join(args)[:120]}: {done.stdout[-600:]}{done.stderr[-600:]}")
        return done

    def node_log(self):
        return (self.root / "data/world/node.log").read_text(errors="replace")

    def serving(self):
        """The process that holds the World: the node as it serves, whatever started it."""
        return json.loads((self.root / "data/world/node.holder").read_text())["pid"]

    def close(self):
        self.server.shutdown()
        if self.node.poll() is None:
            self.node.kill()
            self.node.wait()
        stop_under(self.root)


def stop_under(root):
    """Stops every process whose command names `root`, as the official Claude Code's daemon a lab started does,
    and every process under those: a lab leaves nothing running."""
    parents, named = {}, set()
    for entry in Path("/proc").iterdir():
        if not entry.name.isdigit():
            continue
        try:
            command = (entry / "cmdline").read_bytes().replace(b"\0", b" ").decode(errors="replace")
            parent = int((entry / "stat").read_text().rsplit(")", 1)[1].split()[1])
        except (OSError, ValueError, IndexError):
            continue
        parents[int(entry.name)] = parent
        if str(root) in command and int(entry.name) != os.getpid():
            named.add(int(entry.name))
    found, grown = set(named), True
    while grown:
        grown = False
        for pid, parent in parents.items():
            if parent in found and pid not in found:
                found.add(pid)
                grown = True
    for sig in (signal.SIGTERM, signal.SIGKILL):
        for pid in found:
            try:
                os.kill(pid, sig)
            except OSError:
                pass
        if sig == signal.SIGTERM:
            time.sleep(2)


def measured(pid):
    """What the node spent so far: processor time, bytes, and each database writer's own."""
    stat = Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()
    spent = {"cpu_seconds": (int(stat[11]) + int(stat[12])) / os.sysconf("SC_CLK_TCK")}
    for line in Path(f"/proc/{pid}/io").read_text().splitlines():
        key, value = line.split(": ")
        spent[key] = int(value)
    writers = {}
    for task in Path(f"/proc/{pid}/task").iterdir():
        try:
            name = (task / "comm").read_text().strip()
            if name.startswith(("sqlw-", "sqlite-writer")):
                written = int(re.search(r"^write_bytes: (\d+)", (task / "io").read_text(), re.M).group(1))
                writers[name] = writers.get(name, 0) + written
        except (OSError, AttributeError):
            pass
    spent["writers"] = writers
    return spent


def readings(lab):
    """The node's own counters, where its `doctor readings` tells them as name and number."""
    told = lab.fastctx("doctor", "readings", timeout=60, check=False)
    if told.returncode:
        raise RuntimeError(f"the node told no readings ({told.returncode}): {told.stdout[-300:]}{told.stderr[-300:]}")
    counted = {}
    for name, value in re.findall(r"^\s*((?:storage\.[\w.\-]+(?:\.rows\.[\w\-]+|\.log_pages|\.read_pages|\.page_bytes"
                                  r"|\.commits|\.operations))|content\.(?:frame|object)_bytes)\D+(\d+)\s*$",
                                  told.stdout, re.M):
        counted[name] = int(value)
    return counted, told.stdout


def amplification(counted, rows):
    """What each database read from its files and wrote to its log for each byte of content made, from
    the node's own counts over the drill (`rows`, what changed) and each one's page size (`counted`)."""
    content = sum(rows.get(name, 0) for name in ("content.frame_bytes", "content.object_bytes"))
    databases = {}
    for name, page in counted.items():
        if not name.endswith(".page_bytes"):
            continue
        base = name[: -len(".page_bytes")]
        read, logged = rows.get(f"{base}.read_pages", 0) * page, rows.get(f"{base}.log_pages", 0) * page
        if read or logged:
            databases[base] = {"read_mb": round(read / 1e6, 2), "logged_mb": round(logged / 1e6, 2),
                               "read_per_content": round(read / content, 1) if content else None,
                               "logged_per_content": round(logged / content, 1) if content else None}
    return {"content_bytes": content, "databases": databases}


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--kernel", required=True)
    parser.add_argument("--claude", required=True)
    parser.add_argument("--root", required=True)
    parser.add_argument("--conversations", type=int, default=3)
    parser.add_argument("--agents", type=int, default=35)
    parser.add_argument("--steps", type=int, default=4)
    parser.add_argument("--earlier-ways", help="the World's earlier-ways.json, as JSON, to drill the earlier paths")
    parser.add_argument("--inside", action="store_true", help=argparse.SUPPRESS)
    args = parser.parse_args()
    if os.geteuid() != 0:
        parser.error("run as root inside a disposable Linux environment")
    if not args.inside:
        if Path(args.root).exists():
            parser.error("the drill's root must not exist")
        return subprocess.call(["unshare", "--net", "--mount", "--propagation", "private", sys.executable,
                                str(Path(__file__).resolve()), *sys.argv[1:], "--inside"])
    if os.readlink("/proc/self/ns/net") == os.readlink("/proc/1/ns/net") or \
            os.readlink("/proc/self/ns/mnt") == os.readlink("/proc/1/ns/mnt"):
        parser.error("the drill runs in a network and mounts of its own: start it without --inside")
    subprocess.run(["ip", "link", "set", "lo", "up"], check=True)
    if subprocess.check_output(["ip", "route"]).strip():
        parser.error("the drill's network must have no way out")
    lab, passed = None, []

    def check(label, ok, detail=""):
        passed.append(bool(ok))
        print(f"{'PASS' if ok else 'FAIL'} {label}" + (f"\n     {detail}" if detail and not ok else ""), flush=True)

    try:
        lab = Lab(args, earlier=json.loads(args.earlier_ways) if args.earlier_ways else None)
        command = f"on {lab.machine} <<'RUN'\necho made\nRUN"
        serving = lab.serving()
        before, (counted_before, _) = measured(serving), readings(lab)
        began = time.monotonic()
        answers = [None] * args.conversations

        def converse(index):
            words = f"[[agents: {args.agents} | {args.steps} | {command}]] conversation {index}"
            answers[index] = lab.fastctx("talk", "--open", "claude", "--model", "claude-fable-5-2", words, check=False)

        speakers = [threading.Thread(target=converse, args=(index,), daemon=True) for index in range(args.conversations)]
        for speaker in speakers:
            speaker.start()
        for speaker in speakers:
            speaker.join()
        # Claude Code starts its subagents in the background: the turn that started them ends while
        # they work, and each tells its conversation as it ends. The work is over once every worker
        # said it was done and the stand-in has not been asked for a while.
        workers = args.conversations * args.agents
        give_up = time.monotonic() + 600
        while time.monotonic() < give_up:
            if len(Model.done) >= workers and time.monotonic() - Model.asked >= QUIET:
                break
            time.sleep(0.2)
        seconds = max(Model.asked, began + 0.1) - began
        after, (counted, told) = measured(serving), readings(lab)
        (lab.root / "readings.txt").write_text(told)
        for index, answer in enumerate(answers):
            (lab.root / f"talk-{index}.txt").write_text(answer.stdout + answer.stderr)
        failed = [(index, (answer.stdout + answer.stderr)[-400:]) for index, answer in enumerate(answers)
                  if answer.returncode or "turn completed" not in answer.stdout]
        check(f"every conversation's turn ended ({args.conversations} conversations)", not failed, failed)
        check(f"the stand-in was asked to start {workers} subagents", sum(Model.started.values()) == workers,
              f"{sum(Model.started.values())} started")
        short = sorted(made for made in Model.steps.values() if made != args.steps)
        check(f"each of {workers} subagents made its {args.steps} calls and said so",
              len(Model.steps) == workers and not short and len(Model.done) == workers,
              f"{len(Model.steps)} subagents asked, {len(Model.done)} said they were done; calls made otherwise: {short[:20]}")
        check("the node's log has no lock out of order, nothing stuck, no circle, no panic",
              not [line for line in lab.node_log().splitlines() if BAD_LINES.search(line)],
              [line for line in lab.node_log().splitlines() if BAD_LINES.search(line)][:10])
        made = max(1, workers * args.steps)
        spent = {key: after[key] - before[key] for key in before if key != "writers"}
        spent["writers"] = {name: after["writers"].get(name, 0) - before["writers"].get(name, 0) for name in after["writers"]}
        rows = {name: value - counted_before.get(name, 0) for name, value in counted.items() if value - counted_before.get(name, 0)}
        summary = {"conversations": args.conversations, "agents": args.agents, "steps": args.steps, "seconds": round(seconds, 1),
                   "model_requests": Model.requests, "node": spent, "readings": rows,
                   "per_step": {"cpu_ms": round(spent["cpu_seconds"] * 1000 / made, 2),
                                "read_kb": round(spent["rchar"] / 1024 / made, 1),
                                "written_to_disk_kb": round(spent["write_bytes"] / 1024 / made, 1)}}
        summary["amplification"] = amplification(counted, rows)
        (lab.root / "peak.json").write_text(json.dumps(summary, indent=2))
        print(f"  {workers} subagents, {made} steps in {seconds:.0f} s; the stand-in was asked {Model.requests} times")
        print(f"  the node: {spent['cpu_seconds']:.1f} s of processor ({spent['cpu_seconds'] / seconds * 100:.0f}% of one), "
              f"read {spent['rchar'] / 1e6:.0f} MB, wrote {spent['write_bytes'] / 1e6:.1f} MB to disk")
        print(f"  per step: {summary['per_step']}")
        print(f"  database writers, MB to disk: " + ", ".join(
            f"{name} {written / 1e6:.1f}" for name, written in sorted(spent["writers"].items(), key=lambda item: -item[1])))
        amplified = summary["amplification"]
        if amplified["content_bytes"]:
            print(f"  content made {amplified['content_bytes'] / 1e6:.2f} MB; per byte of it, read and logged: " + ", ".join(
                f"{name} {ratio['read_per_content']}/{ratio['logged_per_content']}" for name, ratio in amplified["databases"].items()))
        else:
            # A lab of no hub keeps no asset timeline, and a release before counts none.
            print("  no content was counted made, so nothing is set against it; read and logged, MB: " + ", ".join(
                f"{name} {ratio['read_mb']}/{ratio['logged_mb']}" for name, ratio in amplified["databases"].items()))
        for name, value in sorted(rows.items(), key=lambda item: -item[1])[:24]:
            print(f"  {value:9d}  {name}")
    except Exception as error:  # noqa: BLE001 - a failed setup is a failed drill, told with what it left
        check("the drill completed", False, f"{type(error).__name__}: {error}")
    finally:
        if lab is not None:
            if not all(passed):
                print("--- node.log (last 40 lines) ---")
                print("\n".join(lab.node_log().splitlines()[-40:]))
            lab.close()
            print(f"lab: {lab.root}")
        if sweep():
            check("everything of the drill's network ended", False, "processes survived ten seconds of ending")
    return 0 if passed and all(passed) else 1


def sweep():
    """Ends everything left in this network of its own, which is the drill's: Claude Code's daemon among
    it, which outlives the sessions it started and starts spare ones again, and the node. How many were
    still there after ten seconds of it."""
    namespace = os.readlink("/proc/self/ns/net")
    give_up = time.monotonic() + 10
    left = 0
    while time.monotonic() < give_up:
        left = 0
        for path in Path("/proc").iterdir():
            if path.name.isdigit() and int(path.name) != os.getpid():
                try:
                    if os.readlink(path / "ns/net") == namespace:
                        os.kill(int(path.name), signal.SIGKILL)
                        left += 1
                except OSError:
                    pass
        if not left:
            return 0
        time.sleep(0.5)
    return left


if __name__ == "__main__":
    sys.exit(main())
