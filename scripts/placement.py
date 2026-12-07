"""Real-node placement drill. The model and every network endpoint live on isolated loopback.

Run with --kernel, --drill and --codex absolute executable paths. Only the outer launcher
uses sudo, to enter private network, mount and PID namespaces; it installs no user or service.
"""
import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import time

from model_mock import Mock
from placement_model import GoalMock


def arguments():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("kernel", "drill", "codex"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--root", type=Path)
    parser.add_argument("--earlier", type=Path, help="the earlier release's kernel, to mix job progress between versions")
    parser.add_argument("--scale", action="store_true", help="measure 300 conversations replicated to 20 real nodes")
    parser.add_argument("--succession", action="store_true",
                        help="count what real nodes, the earlier release's among them, ask of the successions they follow")
    parser.add_argument("--hub-move", action="store_true", help="move the hub to another machine of its super administrator's, alone")
    parser.add_argument("--hub-move-rate", help="with --hub-move, every connection held to this rate (tc, as 10mbit)")
    parser.add_argument("--rate", help="with --succession, every connection on loopback held to this rate (tc, as 11mbit)")
    parser.add_argument("--risk", action="store_true", help="a holder pauses an account's use of a login and lets it go")
    parser.add_argument("--risk-seal", action="store_true",
                        help="a conversation sealed stops its work on other machines, and a holder reads its archive")
    parser.add_argument("--rename", action="store_true",
                        help="machines renamed while they hold direct links keep calling each other over them")
    parser.add_argument("--traffic", action="store_true",
                        help="what a few fixed steps cost on the wire, counted by the hub and by each node")
    parser.add_argument("--mcp", action="store_true",
                        help="MCP servers a machine reaches for its sessions, against the zoo of fake servers")
    parser.add_argument("--mcp-zoo", default="/root/colleague-mcp-zoo", help="with --mcp, where the zoo's scripts are")
    parser.add_argument("--claude", type=Path,
                        help="with --mcp, Claude Code's program: a session of its own calls the servers too")
    parser.add_argument("--pace", action="store_true",
                        help="copies follow the application's use, and the hub keeps background sync to its limit")
    parser.add_argument("--voice", action="store_true",
                        help="a conversation asks what the user may, for its own account and machines alone")
    parser.add_argument("--matrix", action="store_true",
                        help="the command line's rights as a table: each caller on each kind of target, held against the rules")
    parser.add_argument("--intake", action="store_true",
                        help="what programs write into documents' files is taken in, and nothing written is lost")
    parser.add_argument("--skill-folders", action="store_true",
                        help="an account's skills are folders any program may change, kept alike on its computers")
    parser.add_argument("--inside", action="store_true", help=argparse.SUPPRESS)
    return parser.parse_args()


def mount_file(base, name, target, body):
    path = base / name
    path.write_text(body)
    subprocess.run(["mount", "--bind", str(path), target], check=True)


def verify_risk(requests, expectations):
    """What the mock model was asked, held against when the drill paused an account and what it said meanwhile:
    no request of the paused conversation while it was paused, the words held reaching the model only once let
    go, and the others' going on meanwhile."""
    stamped = [(request.get("at", 0.0), json.dumps(request["body"], ensure_ascii=False)) for request in requests]
    paused = expectations["paused"]
    for start, end in paused["windows"]:
        within = [at for at, body in stamped if start < at < end and paused["marker"] in body]
        if within:
            raise AssertionError(f"{len(within)} requests of the paused conversation reached the model while it was paused "
                                 f"({start:.1f}..{end:.1f}): at {within[:5]}")
        print(f"PASS the model was asked nothing of the paused conversation over {end - start:.0f} s paused", flush=True)
    for held in expectations["held"]:
        early = [at for at, body in stamped if held["marker"] in body and at < held["after"]]
        late = [at for at, body in stamped if held["marker"] in body and at >= held["after"]]
        if early or not late:
            raise AssertionError(f"{held['marker']}: asked {len(early)} times before it was let go, {len(late)} after")
        print(f"PASS {held['marker']} reached the model only once the pause was let go", flush=True)
    for going in expectations["going"]:
        start, end = going["within"]
        if not any(start <= at <= end and going["marker"] in body for at, body in stamped):
            raise AssertionError(f"{going['marker']} did not reach the model while the other was paused")
        print(f"PASS {going['marker']} reached the model while the other was paused", flush=True)


def verify(requests, expectations):
    checked = 0
    def check(condition, message):
        nonlocal checked
        if not condition:
            raise AssertionError(message)
        checked += 1
        print("PASS", message, flush=True)

    serialized = [json.dumps(request["body"], ensure_ascii=False) for request in requests]
    for account in ("alice", "bob", "owner", "mobile"):
        marker = account.upper() + "_OPEN"
        matching = [body for body in serialized if marker in body]
        check(bool(matching), f"the real host sent {account}'s model input")
        for other in ("alice", "bob", "owner", "mobile"):
            if account != other:
                check(all(other.upper() + "_SKILL_DESCRIPTION" not in body for body in matching),
                      f"{account}'s input excludes {other}'s skills")
        check(any(account.upper() + "_SKILL_DESCRIPTION" in body for body in matching),
              f"{account}'s input contains its account's skill index")
    alice = [body for body in serialized if "ALICE_OPEN" in body]
    check(any(expectations["old"] in body for body in alice), "the assisted model received the working-computer plan path")
    check(all(expectations["owner_plan"] not in body for body in alice), "the assisted model never received the owner's plan path")
    check(any("ALICE_UI_CANARY" in body for body in alice if "ALICE_READ_AFTER_UI" in body), "a hub-edited plan reached the real model input")
    check(any(expectations["new"] in body for body in alice if "ALICE_NEW_PLACE" in body), "the next turn received its replacement working path")
    outputs = [item.get("output", "") for request in requests for item in request["body"].get("input", [])
               if isinstance(item, dict) and item.get("type") == "function_call_output"]
    outputs = json.dumps(outputs, ensure_ascii=False)
    check("ALICE_SKILL_EXECUTED" in outputs and "ALICE_REFERENCE" in outputs,
          "a real model tool call read auxiliary files and executed the skill script on the working computer")
    released = expectations.get("release_colleague")
    if released:
        colleague = released["colleague"]
        asked = [body for body in serialized if "RELEASE_COLLEAGUE" in body]
        check(bool(asked) and all("THE GOAL" not in body for body in asked),
              "in a release, the colleague's model input carries no goal")
        check(any(f"=== from colleague {colleague} ===" in body and "RELEASE_TOLD" in body for body in serialized),
              "what the colleague told with message_colleague reached the model of the conversation that asked it")
        check(any(f"=== colleague {colleague} (turn completed" in body for body in serialized),
              "the end of the colleague's turn reached the model of the conversation that asked it")
    colleagues = [body for body in serialized if "COLLEAGUE_CASE" in body]
    check(bool(colleagues), "a real delegated conversation reached the model")
    check(any("YOUR PLAN" in body and "the conversation that asked you" in body for body in colleagues),
          "the colleague's model input tells it of a plan of its own, which its requester reads")
    check(all("OFFLINE_EDIT" not in body for body in colleagues),
          "the colleague's context carries its own plan, not its requester's")
    check(all("BOB_SKILL_DESCRIPTION" not in body and "OWNER_SKILL_DESCRIPTION" not in body for body in colleagues),
          "the delegated conversation retained its account isolation")
    memory = [body for body in serialized if "ALICE_HISTORY_CASE" in body]
    check(bool(memory) and "HISTORY" in memory[0] and "on alice-two:" in memory[0] and "placement-contract: Placement fixture" in memory[0],
          "the assisted model received its current history catalog")
    check("ALICE_OBSERVATION_CANARY" in outputs and "ALICE_CONTRACT_CANARY" in outputs,
          "a real model tool read both history documents on the working computer")
    described = expectations.get("described")
    if described:
        asked = [body for body in serialized if "ALICE_DESCRIBE" in body]
        told = json.dumps(described["told"], ensure_ascii=False)[1:-1]
        host = json.dumps(described["host"], ensure_ascii=False)[1:-1]
        check(bool(asked) and any(told in body for body in asked) and all(host not in body for body in serialized),
              "the assisted model was told its project's description on a computer it works on, never on its host")
    from model_mock import last_user_text
    after_compact = [last_user_text(request["body"].get("input", [])) for request in requests
                     if "HISTORY_AFTER_COMPACT" in (last_user_text(request["body"].get("input", [])) or "")]
    check(bool(after_compact) and any("HISTORY" in text and "concurrent-history: Concurrent history fixture" in text for text in after_compact),
          "the first user input after actual host compaction carries the current history catalog again")
    print(f"MODEL INPUT: {checked} checks passed", flush=True)


def inside(args):
    base = args.root
    subprocess.run(["mount", "--make-rprivate", "/"], check=True)
    subprocess.run(["ip", "link", "set", "lo", "up"], check=True)
    for name in ("bin", "user", "codex", "claude"):
        (base / name).mkdir(parents=True, exist_ok=True)
    for name, source in (("codex", args.codex), ("fastctx", args.kernel)):
        (base / "bin" / name).symlink_to(source)
    path = f"{base}/bin:/usr/bin:/bin"
    if shutil.which("claude", path=path):
        raise RuntimeError("the drill PATH must not contain Claude")
    # Claude Code only where the drill asks for it, at a stand-in of its own: the nodes' default login
    # (`claude`) asks it, and its sessions run as root here as a sandbox's do.
    messages = None
    if args.claude and args.mcp:
        from messages_mock import serve
        messages = serve()
        settings = {"env": {"ANTHROPIC_BASE_URL": f"http://127.0.0.1:{messages.server_address[1]}",
                            "ANTHROPIC_API_KEY": "sk-lab-not-a-key", "ANTHROPIC_AUTH_TOKEN": "sk-lab-not-a-token",
                            "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": "1", "DISABLE_AUTOUPDATER": "1",
                            "DISABLE_TELEMETRY": "1", "DISABLE_ERROR_REPORTING": "1", "IS_SANDBOX": "1"},
                    "skipDangerousModePermissionPrompt": True, "permissions": {"defaultMode": "bypassPermissions"}}
        (base / "claude/settings.json").write_text(json.dumps(settings))
        (base / "claude/.claude.json").write_text(json.dumps({
            "hasCompletedOnboarding": True, "numStartups": 3,
            "oauthAccount": {"accountUuid": "lab", "emailAddress": "lab@example.invalid",
                             "organizationUuid": "lab", "organizationName": "Lab"},
            "customApiKeyResponses": {"approved": ["sk-lab-not-a-key"], "rejected": []}}))
        (base / "bin" / "claude").symlink_to(args.claude)
    passwd = Path("/etc/passwd").read_text().splitlines()
    for index, line in enumerate(passwd):
        fields = line.split(":")
        if fields[2] == "0":
            fields[5] = str(base / "user")
            passwd[index] = ":".join(fields)
    mount_file(base, "passwd", "/etc/passwd", "\n".join(passwd) + "\n")
    mount_file(base, "environment", "/etc/environment", f"PATH={path}\nLANG=C.UTF-8\n")
    # What the zoo's variable fixture takes from the machine's environment.
    zoo_env = ("export ZOO_ORIGIN=http://127.0.0.1:39100 ZOO_QUERY=sentinel=zoo-url ZOO_API_KEY=zoo-env-key\n"
               if args.mcp else "")
    mount_file(base, "profile", "/etc/profile", f"export PATH={path}\n{zoo_env}")
    if args.hub_move:
        hub_move(args, base, path)
        return
    mock = Mock()
    goal = GoalMock()
    (base / "codex/config.toml").write_text(
        f'model="mock-model"\nmodel_provider="mock"\n[model_providers.mock]\nname="mock"\n'
        f'base_url="{mock.base_url}"\nwire_api="responses"\nrequires_openai_auth=false\n'
        'request_max_retries=0\nstream_max_retries=0\n')
    passed = False
    try:
        environment = {"PATH": path, "HOME": str(base / "user"), "LANG": "C.UTF-8", "TMPDIR": str(base),
                       "FASTCTX_HOME": str(base / "driver-world"), "FASTCTX_PREVIEW": "1"}
        if args.earlier:
            environment["FASTCTX_DRILL_EARLIER"] = str(args.earlier)
        # A development kernel run strictly stops at the first rule of its threads broken; one
        # tracing them tells the first at each place and runs on.
        for name in ("FASTCTX_STRICT_ROLES", "FASTCTX_TRACE_ROLES", "FASTCTX_DRILL_SUCCESSION", "FASTCTX_DRILL_BASELINE",
                     "FASTCTX_DRILL_EARLIER_HUB", "FASTCTX_LAB_OFTEN_AT", "FASTCTX_DRILL_MIXED", "FASTCTX_DRILL_TRAFFIC"):
            if os.environ.get(name):
                environment[name] = os.environ[name]
        if args.succession and args.rate:
            environment["FASTCTX_DRILL_LO_QUEUE"] = str(shape(args.rate))
        if args.risk_seal:
            environment["FASTCTX_LAB_SEAL_FROM"] = str(base / "lab-seal")
        if args.mcp:
            # The zoo of fake MCP servers, on this network's loopback; its
            # authorization servers consent at once, as the drill's browser.
            manifest = base / "zoo-manifest.json"
            zoo = subprocess.Popen(["/usr/bin/python3", "-u", str(Path(args.mcp_zoo) / "zoo.py"), "serve", "--auto-consent",
                                    "--manifest", str(manifest), "--log", str(base / "zoo-wire.jsonl")],
                                   cwd=args.mcp_zoo, stdout=open(base / "zoo.log", "w"), stderr=subprocess.STDOUT)
            for _ in range(200):
                if manifest.exists():
                    break
                time.sleep(0.1)
            environment["FASTCTX_DRILL_MCP_MANIFEST"] = str(manifest)
            if messages is not None:
                environment["FASTCTX_DRILL_CLAUDE_HOME"] = str(base / "claude")
                environment["IS_SANDBOX"] = "1"
        alone = (["--scale"] if args.scale else ["--succession"] if args.succession else ["--risk"] if args.risk
                 else ["--risk-seal"] if args.risk_seal else ["--rename"] if args.rename
                 else ["--traffic"] if args.traffic else ["--pace"] if args.pace else ["--mcp"] if args.mcp
                 else ["--intake"] if args.intake else ["--voice"] if args.voice else ["--matrix"] if args.matrix
                 else ["--skill-folders"] if args.skill_folders else [])
        subprocess.run([str(args.drill), str(base), str(args.kernel), goal.endpoint] + alone, check=True,
                       timeout=3300 if args.succession or args.traffic else 1800 if alone else 900, env=environment)
        if args.risk:
            verify_risk(mock.requests, json.loads((base / "risk-expectations.json").read_text()))
        if alone:
            passed = True
            return
        expectations = json.loads((base / "expectations.json").read_text())
        if (base / "described.json").exists():
            expectations["described"] = json.loads((base / "described.json").read_text())
        verify(mock.requests, expectations)
        if goal.errors:
            raise AssertionError(goal.errors)
        if not goal.world_facts_read:
            raise AssertionError("the goal sentinel did not read the copied full evidence")
        print("PASS the goal model read full working-computer evidence through its read-only looks",flush=True)
        passed = True
    finally:
        if not passed:
            # What each node said of its copies, so a failure on a runner explains itself.
            for log in sorted(base.glob("**/world/node.log")):
                said = [line for line in log.read_text(errors="replace").splitlines()
                        if any(word in line for word in ("plan copy", "skill", "goal", "sentinel", "working-copy", "whole access", "cleared for", "ledger", "assets with"))]
                if said:
                    print("NODE LOG", log.relative_to(base), *said[-15:], sep="\n  ", flush=True)
        (base / "requests.json").write_text(json.dumps(mock.requests, ensure_ascii=False, indent=2))
        (base / "goal-requests.json").write_text(json.dumps(goal.requests,ensure_ascii=False,indent=2))
        (base / "goal-errors.json").write_text(json.dumps(goal.errors))
        if goal.errors:
            print("GOAL MODEL ERRORS", json.dumps(goal.errors, ensure_ascii=False), flush=True)
        goal.close()
        mock.close()
        if messages is not None:
            messages.shutdown()
        print("ARTIFACTS", base, flush=True)


def shape(rate):
    """Every connection on loopback held to `rate`: packets as long as a real link's, queued as a
    provider's shaper queues them. How many bytes its queue holds, as tc reckons it from the rate,
    the latency and the burst: what a drill's blackout puts back under it (`succession.rs`)."""
    subprocess.run(["ip", "link", "set", "lo", "mtu", "1500"], check=False)
    # Handle 1: is where a drill's blackout of loopback goes under the rate (`succession.rs`, `flap`).
    shaped = subprocess.run(["tc", "qdisc", "add", "dev", "lo", "root", "handle", "1:", "tbf", "rate", rate,
                             "burst", "32kb", "latency", "400ms"], capture_output=True, text=True)
    if shaped.returncode != 0:
        raise RuntimeError("the rate " + rate + " was not held: " + shaped.stderr.strip())
    print("RATE", rate, "held", flush=True)
    number, unit = re.fullmatch(r"(\d+(?:\.\d+)?)\s*(bit|kbit|mbit|gbit)", rate.lower()).groups()
    bits = float(number) * {"bit": 1, "kbit": 1e3, "mbit": 1e6, "gbit": 1e9}[unit]
    return int(bits / 8 * 0.4 + 32 * 1024)


def hub_move(args, base, path):
    """The hub moved, with no model: every connection on loopback held to the rate asked, as the
    hub's own link holds a move's records and every machine's sessions together."""
    if args.hub_move_rate:
        shape(args.hub_move_rate)
    environment = {"PATH": path, "HOME": str(base / "user"), "LANG": "C.UTF-8", "TMPDIR": str(base),
                   "FASTCTX_HOME": str(base / "driver-world"), "FASTCTX_PREVIEW": "1"}
    for name in ("FASTCTX_STRICT_ROLES", "FASTCTX_TRACE_ROLES", "FASTCTX_DRILL_HUB_MOVE_MB", "FASTCTX_DRILL_HUB_MOVE_BIND"):
        if os.environ.get(name):
            environment[name] = os.environ[name]
    try:
        subprocess.run([str(args.drill), str(base), str(args.kernel), "-", "--hub-move"], check=True, timeout=3600, env=environment)
    finally:
        print("ARTIFACTS", base, flush=True)


def main():
    args = arguments()
    for name in ("kernel", "drill", "codex", "earlier", "claude"):
        if getattr(args, name) is None:
            continue
        path = getattr(args, name).resolve(strict=True)
        if not path.is_file():
            raise ValueError(f"{name} is not a file")
        setattr(args, name, path)
    if args.inside:
        inside(args)
        return
    # The drill runs root inside a user namespace, where it cannot pass a home directory closed to
    # others (a runner's own is), so it lives in the system's temporary directory.
    args.root = args.root.resolve() if args.root else Path(tempfile.mkdtemp(prefix="placement-"))
    args.root.mkdir(parents=True, exist_ok=True)
    command = ["unshare", "--net", "--mount", "--pid", "--fork", "--kill-child", "--mount-proc", sys.executable,
               str(Path(__file__).resolve()), "--inside", "--root", str(args.root)]
    for name in ("kernel", "drill", "codex", "earlier", "claude"):
        if getattr(args, name) is not None:
            command.extend(["--" + name, str(getattr(args, name))])
    if args.scale:
        command.append("--scale")
    if args.risk:
        command.append("--risk")
    if args.risk_seal:
        command.append("--risk-seal")
    if args.rename:
        command.append("--rename")
    if args.traffic:
        command.append("--traffic")
    if args.pace:
        command.append("--pace")
    if args.mcp:
        command.extend(["--mcp", "--mcp-zoo", args.mcp_zoo])
    if args.intake:
        command.append("--intake")
    if args.voice:
        command.append("--voice")
    if args.matrix:
        command.append("--matrix")
    if args.skill_folders:
        command.append("--skill-folders")
    if args.succession:
        command.append("--succession")
        if args.rate:
            command.extend(["--rate", args.rate])
    if args.hub_move:
        command.append("--hub-move")
        if args.hub_move_rate:
            command.extend(["--hub-move-rate", args.hub_move_rate])
    subprocess.run(([] if os.geteuid() == 0 else ["sudo"]) + command, check=True)


if __name__ == "__main__":
    main()
