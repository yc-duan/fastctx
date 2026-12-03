"""The concurrency and lifecycle drill (`specs/world-concurrency.md`, 怎样验证).

One node in a fresh directory, its Codex login pointed at a model mock (`model_mock.py`), so no
request goes to any model vendor. For a few minutes several conversations at once are spoken to,
run commands through the World's `run`, are deleted while they work and opened again, while the node
is ended at random moments and started again. Then the node is left to settle, and the drill checks:

- sampled plain calls answered within a few seconds outside restarts;
- after each restart, the node takes requests again within five seconds (`specs/world-foundation.md`);
- commands left running end, and their ends go into their conversations as notices;
- its log has no lock taken out of order, nothing stuck, no tasks waiting on each other in a circle,
  no task waiting on something outside the node while it holds a conversation's gate;
- every conversation settles: none is left working, no words are left on their way in;
- each confirmed deletion leaves no directory, data listing or Codex rollout file;
- no deletion intent remains after the node has had time to recover.

    python scripts/concurrency.py PROGRAM [--codex CODEX] [--minutes N] [--restarts] [--panics] [--drops EVERY]
                                  [--swap OTHER] [--faults [--clock]] [--seed N]

PROGRAM is a fastctx build; CODEX the `codex` program to run (found on PATH without it). Nothing
outside a fresh directory is used, and no `claude` is on the PATH the World sees.

With --panics, each node started has one holder of a lock panic while it holds it, at a moment of
the seed's (`FASTCTX_LAB_PANIC_AT`, `fastctx-platform/src/lab.rs`): a fault in one piece of work.
Everything above must hold all the same, and the log may tell of no panic but those. With
--restarts every node started in the run has its own. One node of the run has its fault where it
builds itself as it starts: it must end, and is started again as its service would start it.

With --drops, every EVERY-th thing told to a conversation is not handed over at once but left to
the handing over that is asked for, and every EVERY-th asking for a conversation's waiting work is
lost (`FASTCTX_LAB_DROP_AT`): 1 is all of them. Everything above must hold all the same, the work
found and asked for again by its conversation's reconciler (`fastctx-node/src/reconciler.rs`);
words left waiting so go with a conversation deleted meanwhile, and so does the end of a command
left running. Turns are then as few as the reconcilers' looks, too few to promise any number of
ends heard: instead every end of a command left running in a conversation kept must reach the
model. With 1 and no restarts the reconcilers must have found work, as nothing else hands it over.
Without --drops and without --panics, they must have found none.

With --swap, each restart puts the other of the two programs in the lab's place, OTHER first:
another release takes the World as it was left at that moment, and this one takes it back, as a
machine is brought to a newer release and returned to the one before. Everything above must hold
across both.

Every word spoken carries a mark of its own, and the model mock counts them: words a command said
were taken stand once in what their conversation asks its model, never twice, and words whose
command failed stand once or not at all.

With --faults, on Linux and as root, the node's World is on a small disk of its own, which is
slowed down and filled up for a while now and then; with --clock the system's clock is also moved
ten minutes forward and back, so only on a machine of its own. Afterwards nothing on that disk may
be found damaged or set aside.
"""
import argparse
import calendar
import datetime
import json
import os
import random
import re
import shutil
import socket
import stat
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from model_mock import Mock  # noqa: E402
from drill_processes import WindowsScope  # noqa: E402

RESULTS = []
PRINTING = threading.Lock()
# How long a plain call may take, outside the moments the node is being ended and started.
ANSWERS_WITHIN = 5.0
# How soon a node ended at once takes requests again, without waiting for its background recovery.
RESTARTED_WITHIN = 5.0
# Background deletion recovery retries every 300 s (fastctx-node/src/recovery.rs); allow its next attempt to finish.
RECOVERY_OBSERVATION = 300 + 180
# How long words said to be taken may still reach the model once every conversation is idle. Words
# waiting are kept in the node's records, which no file of a conversation shows; one whose asking was
# lost goes in at its reconciler's next look, ten seconds on and then at doubling waits
# (fastctx-node/src/reconciler/laws.rs).
WORDS_ARRIVE = 180
# A command the drill leaves running (`[[later: …]]`, model_mock.py): its end comes back as a notice.
LEFT_RUNNING = re.compile(r"echo l\d+; sleep \d")
# A command's end as the model is told it.
ENDED = re.compile(r"=== (j-\w+) on \S+ ended \(")
# What the node's log must never say.
BAD_LINES = re.compile(r"lock order:|stuck for \d+ s|in a circle|held outside:|panicked at", re.I)
# Where the panic the drill asked for is raised: the only one the log may tell of.
LAB_PANIC = re.compile(r"panicked at .*lab\.rs")
# When a line of the node's log was written.
STAMP = re.compile(r"^(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d)(\.\d+)?Z ")
# How long a node may take to write down a fault it counted (`fastctx-node/src/checks.rs`), with room.
CHECKS_GATHERED = 12


def faults_told(log):
    """The faults of tasks the node's log tells, by kind (`fastctx-platform/src/task.rs`, `lasting.rs`):
    those its process surely wrote down in its checks, and all of them. The process that serves now tells
    its own as they stand; one before it surely wrote a fault down where it wrote to the log long enough
    after it, which says it was still running then."""
    def stamp(line):
        found = STAMP.match(line)
        if not found:
            return None
        return calendar.timegm(time.strptime(found[1], "%Y-%m-%dT%H:%M:%S")) + float(found[2] or 0)
    processes = []
    for line in log.splitlines():
        at = stamp(line)
        if at is None:
            continue
        if " starting as " in line or not processes:
            processes.append([])
        processes[-1].append((at, line))
    sure, every = {"tasks": 0, "restarted": 0}, {"tasks": 0, "restarted": 0}
    for index, lines in enumerate(processes):
        serving, last = index == len(processes) - 1, lines[-1][0]
        for at, line in lines:
            if " stopped on a fault after " not in line:
                continue
            kind = "restarted" if ", and is made again" in line else "tasks"
            every[kind] += 1
            if serving or last - at >= CHECKS_GATHERED:
                sure[kind] += 1
    return sure, every


def say(line):
    with PRINTING:
        print(line, flush=True)


def check(label, ok, detail=""):
    RESULTS.append(bool(ok))
    say(("PASS " if ok else "FAIL ") + label + ("" if ok or not detail else f"\n     {str(detail)[-2000:]}"))
    return ok


class Lab:
    """A World of its own: its directory, its Codex login and the mock it asks."""

    def __init__(self, program, codex, root, mock):
        self.root = root
        self.scope = WindowsScope() if os.name == "nt" else None
        self.program = root / ("fastctx.exe" if os.name == "nt" else "fastctx")
        shutil.copy2(program, self.program)
        self.program.chmod(0o755)
        self.home = root / "world"
        self.codex_home = root / "codex"
        self.home.mkdir()
        self.codex_home.mkdir()
        (self.codex_home / "config.toml").write_text(
            f'model = "mock-model"\nmodel_provider = "mock"\n\n[model_providers.mock]\nname = "mock"\n'
            f'base_url = "{mock.base_url}"\nwire_api = "responses"\nrequires_openai_auth = false\n'
            f'request_max_retries = 0\nstream_max_retries = 0\nstream_idle_timeout_ms = 15000\n',
            encoding="utf-8")
        self.codex_dir = Path(codex).parent
        self.node = None
        # How long each restart took, from ending the node to its answering again.
        self.restart_seconds = []
        self.faults = None
        # While its disk is full, what the node is asked to keep may fail; each fill begun and ended counts.
        self.filling = threading.Event()
        self.fills = 0
        self.restarting = threading.Event()
        self.ending = threading.Event()
        self.restarter = None
        self.generation = 0
        self.lock = threading.Lock()
        # With --panics, what chooses the moment of each node's fault, and the moments chosen.
        self.panics = None
        self.armed = []
        # Whether a node's start has stopped on the drill's fault yet: once in a run.
        self.start_faulted = False
        # With --drops, every how many askings for waiting work one is lost, once the lab is set up.
        self.drops = None
        # With --swap, the two programs, the one in the lab's place first.
        self.programs = [Path(program)]
        self.swaps = 0
        # Nodes that ended by themselves and were started again, and those of them no fault of the
        # drill's explains.
        self.fell = 0
        self.unasked = []

    def env(self):
        values = {key: value for key, value in os.environ.items() if not key.upper().startswith("CLAUDE")}
        values.update(FASTCTX_HOME=str(self.home), CODEX_HOME=str(self.codex_home), FASTCTX_DRILL_OWNER=str(self.root),
                      FASTCTX_UPDATE_RELEASES="http://127.0.0.1:9/releases", PATH=self.path())
        return values

    def on(self, command):
        """`command` as a script may be: one `on` naming this node's machine."""
        name = json.loads((self.home / "world" / "machine.json").read_text(encoding="utf-8"))["name"]
        return f"on {name} <<'RUN'\n{command}\nRUN"

    def path(self):
        keep = [str(self.codex_dir)]
        for entry in os.environ.get("PATH", "").split(os.pathsep):
            if not entry or entry in keep:
                continue
            if any((Path(entry) / name).exists() for name in ("claude", "claude.exe", "claude.cmd")):
                continue
            keep.append(entry)
        return os.pathsep.join(keep)

    def run(self, *args, timeout=120):
        """What a fastctx command printed, and its exit code; a command that ran past `timeout` is -1.
        None starts while the node is being ended and started again: a command that found no node would
        start one of its own, with the user's environment and not this lab's."""
        if self.ending.is_set():
            raise RuntimeError("the drill is ending; no new command can start")
        deadline = time.monotonic() + timeout
        while self.restarting.is_set() and threading.current_thread() is not self.restarter:
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                check("a command did not time out waiting for restart", False, args)
                return -1, "timed out waiting for the node to restart"
            time.sleep(min(0.2, remaining))
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            check("a command began before its deadline", False, args)
            return -1, "command deadline expired"
        try:
            done = subprocess.run([str(self.program), *args], env=self.env(), capture_output=True,
                                  stdin=subprocess.DEVNULL, timeout=remaining)
        except subprocess.TimeoutExpired as late:
            check("a command returned within its deadline", False, (args, timeout))
            return -1, (late.stdout or b"").decode("utf-8", "replace") + (late.stderr or b"").decode("utf-8", "replace")
        return done.returncode, done.stdout.decode("utf-8", "replace") + done.stderr.decode("utf-8", "replace")

    def start_node(self):
        """Starts this lab's node; whether it is the one that took the World. One that ends on the
        drill's own fault before it answers is started again, as the service that keeps a node
        starts it again."""
        for _ in range(6):
            started = self.start_once()
            if started is not None:
                return started
            self.fell += 1
        return False

    def faulted_since(self, began):
        """Whether the node told of the drill's own fault since the moment `began`, or just before:
        a command whose work the fault fell on fails with it, and so may one cut off as the node
        ended on it. A command that fails later than that fails for another reason."""
        if not self.panics:
            return False
        for stamp in re.findall(r"^(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d)\S* panicked: panicked at .*lab\.rs",
                                self.node_log(), re.M):
            told = datetime.datetime.fromisoformat(stamp + "+00:00").timestamp()
            # The log's moment is cut to its second.
            if told + 1 >= began - 2:
                return True
        return False

    def fell_to_drill(self):
        """Whether the node last started ended on the fault the drill asked for."""
        if not self.panics:
            return False
        log = self.node_log()
        return "a lab panic at " in log[max(log.rfind(" starting as "), 0):]

    def revive(self):
        """Starts the node again after it ended by itself, as the service that keeps it does;
        whether it had ended on the drill's own fault."""
        with self.lock:
            if self.node is None or self.node.poll() is None or self.ending.is_set():
                return True
            self.restarter = threading.current_thread()
            self.restarting.set()
            self.generation += 1
            try:
                asked = self.fell_to_drill()
                self.fell += 1
                self.start_node()
                return asked
            finally:
                time.sleep(2)
                self.restarting.clear()

    def start_once(self):
        """One start of this lab's node: whether it took the World, or None when it ended on the
        drill's own fault first. No command asks it anything before some node listens, as a command
        that found none would start one of its own, with the user's environment and not this lab's."""
        if self.ending.is_set():
            raise RuntimeError("the drill is ending; no new node can start")
        listened = self.listened()
        command = [str(self.program), "node"]
        if self.faults:
            command = self.faults.command(command)
        env = self.env()
        if self.panics:
            # From its first locks to those of a minute or two of work: a moment the node does not
            # live to is no fault, and the next node has its own.
            nth = int(10 ** self.panics.uniform(1.5, 6.5))
            point = f"held:{nth}"
            self.start_faulted = self.start_faulted or "a lab panic at node-start/" in self.node_log()
            if not self.start_faulted:
                # Once in a run the fault falls where the node builds itself as it starts: that
                # node ends rather than serve half built, and is started again as any that ended.
                # A node that lost the World to one a command started never got there, and the
                # next node has it again.
                point = "node-start"
            self.armed.append(point)
            env.update(FASTCTX_LAB_PANIC_AT=point, FASTCTX_LAB_PANIC_IN="node")
        if self.drops:
            # What would be handed over at once waits for the handing over asked for, and that
            # asking is lost: only the conversation's owner finds it.
            env.update(FASTCTX_LAB_DROP_AT=f"direct:{self.drops},ask:{self.drops}")
        with open(self.root / "node.out", "ab") as log:
            self.node = subprocess.Popen(command, env=env, stdout=log,
                                         stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL)
        until("a node listens", lambda: self.listened() > listened or self.answering() or self.node.poll() is not None,
              limit=60)
        if self.node.poll() is not None:
            return None if self.fell_to_drill() else False
        until("the node answers", lambda: self.node.poll() is not None or self.run("w", timeout=20)[0] == 0, limit=60)
        if self.node.poll() is not None:
            return None if self.fell_to_drill() else False
        return True

    def answering(self):
        """Whether a node of this lab takes connections now: a node that began to listen while its
        disk was full could not log so."""
        path = self.home / "world" / "node.sock"
        if os.name == "nt" or not path.exists():
            return False
        with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as probe:
            probe.settimeout(1)
            try:
                probe.connect(str(path))
            except OSError:
                return False
        return True

    def listened(self):
        """How many times a node of this lab began to listen."""
        try:
            return self.node_log().count("listening at ")
        except FileNotFoundError:
            return 0

    def node_pids(self):
        """Every node of this lab: the one started here, or one a command started from the World's own
        copy of the program."""
        return [pid for pid, command in self.processes() if re.search(r"\snode(\s|$)", command)]

    def node_commands(self):
        """Every node of this lab, with its command line."""
        return [(pid, command) for pid, command in self.processes() if re.search(r"\snode(\s|$)", command)]

    def processes(self):
        """Every process whose command line names this lab's directory: its nodes, the app-servers and
        commands they started."""
        root = str(self.root).lower()
        found = []
        if os.name == "nt":
            listed = subprocess.run(["powershell", "-NoProfile", "-Command",
                                     "$ErrorActionPreference = 'Stop'; "
                                     "Get-CimInstance Win32_Process | Where-Object { $_.CommandLine } | "
                                     "ForEach-Object { \"$($_.ProcessId)`t$($_.CommandLine)\" }"],
                                    capture_output=True, text=True, timeout=60, encoding="utf-8", errors="replace")
            if listed.returncode != 0:
                raise RuntimeError(f"listing this lab's processes failed ({listed.returncode}): "
                                   f"{listed.stdout[-1000:]}{listed.stderr[-1000:]}")
            owned = self.scope.pids()
            for line in listed.stdout.splitlines():
                pid, _, command = line.partition("\t")
                if pid.strip().isdigit() and (root in command.lower() or int(pid) in owned):
                    found.append((int(pid), command))
                    owned.discard(int(pid))
            found.extend((pid, "owned by the drill's job") for pid in owned)
        else:
            for entry in Path("/proc").iterdir():
                if not entry.name.isdigit():
                    continue
                try:
                    command = (entry / "cmdline").read_bytes().replace(b"\0", b" ").decode(errors="replace")
                except (FileNotFoundError, ProcessLookupError):
                    continue
                owned = root in command.lower()
                if not owned:
                    try:
                        if entry.stat().st_uid != os.geteuid():
                            continue
                        environment = (entry / "environ").read_bytes().split(b"\0")
                        owned = f"FASTCTX_DRILL_OWNER={self.root}".encode() in environment
                    # One of this user's processes may still keep its environment from it, as one
                    # with capabilities of its own does; nothing the lab started is such.
                    except (FileNotFoundError, ProcessLookupError, PermissionError):
                        continue
                if owned:
                    found.append((int(entry.name), command))
        return [(pid, command) for pid, command in found if pid != os.getpid()]

    def end_all(self):
        """Ends everything of this lab still running."""
        self.ending.set()
        deadline = time.monotonic() + 30
        while processes := self.processes():
            if time.monotonic() >= deadline:
                raise RuntimeError(f"owned processes survived cleanup: {processes}")
            for pid, _ in processes:
                self.kill(pid)
            if self.node and self.node.poll() is not None:
                self.node.wait(timeout=1)
            time.sleep(0.2)
        if self.scope:
            self.scope.close()

    def kill(self, pid):
        if os.name == "nt":
            ended = subprocess.run(["taskkill", "/F", "/PID", str(pid)], capture_output=True, timeout=30)
            if ended.returncode != 0 and any(found == pid for found, _ in self.processes()):
                raise RuntimeError(f"ending this lab's process {pid} failed ({ended.returncode}): "
                                   f"{ended.stdout!r} {ended.stderr!r}")
        else:
            try:
                os.kill(pid, 9)
            except ProcessLookupError:
                pass

    def swap(self):
        """Puts the other program in the lab's place. The one there is moved aside first: a
        command of it still running keeps its file."""
        if len(self.programs) < 2:
            return
        self.swaps += 1
        self.programs.reverse()
        incoming = self.root / f"fastctx.incoming{self.program.suffix}"
        shutil.copy2(self.programs[0], incoming)
        incoming.chmod(0o755)
        os.replace(self.program, self.root / f"fastctx.aside-{self.swaps}{self.program.suffix}")
        os.replace(incoming, self.program)

    def end_node(self):
        """Ends the node at once, as a power cut or a crash would."""
        for pid in self.node_pids():
            self.kill(pid)
        if self.node:
            self.node.wait(timeout=30)

    def restart(self):
        """Ends the node and starts this lab's again at once. A command still running when the node went
        may start one of its own as this one comes up, with the user's environment: one that lost the
        World to this lab's ends by itself; one that took it is ended, and this lab's started again,
        until the node is this lab's."""
        with self.lock:
            self.restarter = threading.current_thread()
            self.restarting.set()
            self.generation += 1
            try:
                deadline = time.monotonic() + 120
                swapped = False
                while True:
                    self.end_node()
                    if not swapped:
                        self.swap()
                        swapped = True
                    began = time.monotonic()
                    started = self.start_node()
                    took = time.monotonic() - began
                    if started and self.settled():
                        self.restart_seconds.append(took)
                        break
                    if time.monotonic() >= deadline:
                        raise RuntimeError("a node started by a command kept taking this lab's World")
            finally:
                time.sleep(2)
                self.restarting.clear()

    def settled(self):
        """Whether this lab's node serves alone, once a node a command started has had time to end."""
        give_up = time.monotonic() + 10
        while self.foreign_nodes():
            if time.monotonic() >= give_up or self.node.poll() is not None:
                return False
            time.sleep(0.5)
        return self.node.poll() is None

    def foreign_nodes(self):
        """Nodes of this lab's program a command started (`fastctx node --dir`), not this lab."""
        return [pid for pid, command in self.node_commands() if "--dir" in command]

    def conversations(self):
        return self.home / "world" / "conversations"

    def node_log(self):
        path = self.home / "world" / "node.log"
        return path.read_text(encoding="utf-8", errors="replace")


class Faults:
    """What the node is put through on Linux, as root: its World on a small disk of its own, slowed
    down and filled up for a while, and the system's clock moved forward and back. The node runs in
    a slice of its own, which keeps the disk's limits across its restarts."""

    SLOW_IOPS = 25

    def __init__(self, lab, clock):
        self.lab = lab
        self.clock = clock
        self.image = lab.root / "disk.img"
        self.device = None
        self.mounted = False
        self.slice = f"fastctx-drill-{os.getpid()}.slice"
        self.moved = 0
        self.ntp = False
        self.done = []

    def prepare(self):
        # Sparse, and roomy enough for a development build, which the node stages in its World.
        subprocess.run(["truncate", "-s", "4G", str(self.image)], check=True)
        subprocess.run(["mkfs.ext4", "-q", "-F", str(self.image)], check=True)
        self.device = subprocess.check_output(["losetup", "--find", "--show", str(self.image)], text=True).strip()
        subprocess.run(["mount", self.device, str(self.lab.home)], check=True)
        self.mounted = True
        if self.clock:
            # The system's time service would put a moved clock back.
            self.ntp = subprocess.run(["timedatectl", "set-ntp", "false"], capture_output=True).returncode == 0

    def command(self, command):
        return ["systemd-run", "--scope", "--quiet", f"--slice={self.slice}", "--", *command]

    def limit(self, iops):
        value = f"{self.device} {iops}" if iops else ""
        subprocess.run(["systemctl", "set-property", "--runtime", self.slice,
                        f"IOReadIOPSMax={value}", f"IOWriteIOPSMax={value}"], check=True, capture_output=True)

    def slow(self, seconds):
        self.limit(self.SLOW_IOPS)
        try:
            time.sleep(seconds)
        finally:
            self.limit(None)
        self.done.append("slow")

    def full(self, seconds):
        filler = self.lab.home / "filler"
        self.lab.fills += 1
        self.lab.filling.set()
        space = os.statvfs(self.lab.home)
        subprocess.run(["fallocate", "-l", str(max(space.f_bavail * space.f_frsize - 4096, 4096)), str(filler)],
                       capture_output=True)
        try:
            time.sleep(seconds)
        finally:
            filler.unlink(missing_ok=True)
            self.lab.fills += 1
            self.lab.filling.clear()
        self.done.append("full")

    def jump(self, by):
        subprocess.run(["date", "-s", f"@{int(time.time()) + by}"], check=True, capture_output=True)
        self.moved += by
        self.done.append("clock forward" if by > 0 else "clock back")

    def damaged(self):
        """Stores the node found damaged or set aside, on its disk."""
        return [str(path) for path in self.lab.home.rglob("*") if path.name.endswith((".damaged", ".unavailable"))]

    def end(self):
        if self.moved:
            subprocess.run(["date", "-s", f"@{int(time.time()) - self.moved}"], capture_output=True)
            self.moved = 0
        if self.ntp:
            subprocess.run(["timedatectl", "set-ntp", "true"], capture_output=True)
        if self.mounted:
            subprocess.run(["umount", "-l", str(self.lab.home)], capture_output=True)
            self.mounted = False
        if self.device:
            subprocess.run(["losetup", "-d", self.device], capture_output=True)
            self.device = None


def until(label, probe, limit=90, every=0.5):
    deadline = time.monotonic() + limit
    last = "no probe completed"
    while time.monotonic() < deadline:
        try:
            if probe():
                if time.monotonic() <= deadline:
                    return True
                last = "true only after the deadline"
            else:
                last = "not yet true"
        except Exception as error:  # noqa: BLE001 - observation may recover on the next probe
            last = f"{type(error).__name__}: {error}"
        time.sleep(min(every, max(0, deadline - time.monotonic())))
    raise RuntimeError(f"{label} did not happen within {limit} s; last probe: {last}")


class Drill:
    def __init__(self, lab, rng):
        # Each word spoken by its mark: whether its command said it was taken, and its conversation.
        self.marks = 0
        self.spoken = {}
        self.lab = lab
        self.rng = rng
        self.talks = []
        self.deleted = []
        # Capture each thread before deletion can remove its identity record.
        self.threads = {}
        self.speakers = []
        self.background_failures = []
        self.deleted_while_busy = 0
        self.plain_calls = 0
        self.slow_calls = []
        self.outcomes = []
        # Conversations a deletion could not delete within its two minutes, and why it last heard.
        self.undeleted = []
        self.lock = threading.Lock()
        self.stop = threading.Event()

    def note(self, what):
        with self.lock:
            self.outcomes.append(what)

    def guarded(self, label, action, *args):
        try:
            action(*args)
        except Exception as error:  # noqa: BLE001 - thread failures must reach the verdict
            with self.lock:
                self.background_failures.append((label, f"{type(error).__name__}: {error}"))
            self.stop.set()

    def injected(self, generation, restarting, fills, began):
        """Whether a restart, a full disk or the drill's own fault came while a call that began at
        `began` went on."""
        return (restarting or generation != self.lab.generation or self.lab.restarting.is_set()
                or fills != self.lab.fills or self.lab.filling.is_set() or self.lab.faulted_since(began))

    def open(self):
        generation, fills, began = self.lab.generation, self.lab.fills, time.time()
        restarting = self.lab.restarting.is_set() or self.lab.filling.is_set()
        code, out = self.lab.run("talk", "--open", "codex", "hello", timeout=240)
        found = re.search(r"=== opened (\S+) on ", out)
        if code != 0 or not found:
            self.note(("open failed", code, out[-400:]))
            if not self.injected(generation, restarting, fills, began):
                raise RuntimeError(f"open failed without an injected restart or full disk ({code}): {out[-1000:]}")
            return None
        talk = found.group(1)
        thread = thread_of(self.lab, talk)
        if not thread_files(self.lab, thread):
            raise RuntimeError(f"{talk}: no Codex record observed for thread {thread}")
        with self.lock:
            self.talks.append(talk)
            self.threads[talk] = thread
        self.note(("opened", talk))
        return talk

    def speak(self, talk, words, timeout=240, deleting=False):
        started = time.monotonic()
        generation, fills, began = self.lab.generation, self.lab.fills, time.time()
        restarting = self.lab.restarting.is_set() or self.lab.filling.is_set()
        with self.lock:
            self.marks += 1
            mark = f"#w{self.marks}"
        code, out = self.lab.run("talk", talk, f"{words} {mark}", timeout=timeout)
        with self.lock:
            # Words said to a conversation as it is deleted may go with it, taken or not.
            self.spoken[mark] = (code == 0 and not deleting, talk)
        took = time.monotonic() - started
        self.note(("said", talk, words[:30], code, round(took, 1), out.strip()[-160:] if code else ""))
        if code != 0 and not deleting and not self.injected(generation, restarting, fills, began):
            raise RuntimeError(f"speak failed without an injected restart, full disk or deletion ({code}): {out[-1000:]}")
        return code, out

    def delete(self, talk, timeout=180):
        thread = self.threads[talk]
        deadline = time.monotonic() + timeout
        # A failed command may have left an intent that recovery has since completed.
        if not present(self.lab.conversations() / talk) and not left_of(self.lab, talk, thread, timeout=timeout):
            code, out = 0, f"{talk}: deleted by recovery"
            gone = True
        else:
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                return False, "deletion deadline expired while checking recovery"
            code, out = self.lab.run("data", "delete", "--yes", talk, timeout=remaining)
            gone = code == 0 and any(line.startswith(f"{talk}: deleted, ") for line in out.splitlines())
        self.note(("delete", talk, code, out.strip()[-200:]))
        if gone:
            with self.lock:
                if talk in self.talks:
                    self.talks.remove(talk)
                self.deleted.append(talk)
        return gone, out

    def delete_working(self, talk):
        """Deletes a conversation that may be working, stopping what it runs, within two minutes."""
        deadline = time.monotonic() + 120
        state = record(self.lab.conversations() / talk / "now")
        if state.get("activity") == "busy" or state.get("turn"):
            with self.lock:
                self.deleted_while_busy += 1
        last = "no deletion tried"
        while (remaining := deadline - time.monotonic()) > 0:
            gone, out = self.delete(talk, timeout=remaining)
            if gone and time.monotonic() <= deadline:
                return True
            last = out
            for job in sorted(set(re.findall(r"\bfastctx stop (j-[0-9a-z]{6})\b", out))):
                remaining = deadline - time.monotonic()
                if remaining <= 0:
                    break
                code, stopped = self.lab.run("stop", job, timeout=min(60, remaining))
                self.note(("stop", job, code, stopped.strip()[-120:]))
            time.sleep(min(self.rng.uniform(0.2, 1.5), max(0, deadline - time.monotonic())))
        state = self.state_of(talk)
        with self.lock:
            self.undeleted.append((talk, state, last[-2000:]))
        return False

    def state_of(self, talk):
        """What the node keeps of a conversation's state now, for a failure to show."""
        now = self.lab.conversations() / talk / "now"
        try:
            return now.read_text(encoding="utf-8")[:300]
        except OSError as error:
            return str(error)

    def worker(self, index):
        talk = self.open()
        while not self.stop.is_set():
            if talk is None:
                talk = self.open()
                if talk is None:
                    time.sleep(2)
                    continue
            roll = self.rng.random()
            if roll < 0.3:
                self.speak(talk, "hello again")
            elif roll < 0.5:
                pause = self.rng.choice(["0.2", "1", "2"])
                self.speak(talk, "[[run: " + self.lab.on(f"echo w{index}; sleep {pause}") + "]]")
            elif roll < 0.6:
                # Left running: its end comes back through the conversation's
                # inbox while others' commands start (`world-concurrency.md`,
                # 记录的锁).
                pause = self.rng.choice(["2", "4"])
                self.speak(talk, "[[later: " + self.lab.on(f"echo l{index}; sleep {pause}") + "]]")
            elif roll < 0.7:
                self.speak(talk, "[[run: " + self.lab.on("sleep 25") + "]]", timeout=300)
            elif roll < 0.78:
                self.speak(talk, f"[[slow: {self.rng.choice(['1', '3'])}]]")
            elif roll < 0.83:
                self.speak(talk, "[[hang]]", timeout=120)
            else:
                # Deleted while it works: refused while a turn or a command
                # of it runs, as a user would, its command is stopped and the
                # deletion asked again until it goes.
                words = self.rng.choice(["[[run: " + self.lab.on("sleep 8") + "]]", "[[slow: 3]]", "hello"])
                speaking = threading.Thread(target=self.guarded, args=(f"speaking to {talk}", self.speak, talk, words, 240, True),
                                            daemon=True)
                with self.lock:
                    self.speakers.append(speaking)
                speaking.start()
                time.sleep(self.rng.uniform(0.2, 4))
                if self.delete_working(talk):
                    talk = None
                speaking.join(timeout=300)
            time.sleep(self.rng.uniform(0.1, 1.5))

    def probe(self):
        while not self.stop.is_set():
            if self.lab.restarting.is_set():
                time.sleep(0.5)
                continue
            generation, began = self.lab.generation, time.time()
            started = time.monotonic()
            code, out = self.lab.run("w", timeout=60)
            took = time.monotonic() - started
            if (not self.lab.restarting.is_set() and self.lab.generation == generation
                    and not self.lab.faulted_since(began)):
                with self.lock:
                    self.plain_calls += 1
                    if code != 0 or took > ANSWERS_WITHIN:
                        self.slow_calls.append((round(took, 1), code, out[-400:]))
            time.sleep(2)

    def keeper(self):
        """Starts the node again when it ends by itself, as its service would. A node may end on a
        fault rather than go on half alive; ended by anything but the drill's own fault, it failed."""
        while not self.stop.wait(0.5):
            if self.lab.restarting.is_set() or self.lab.node is None or self.lab.node.poll() is None:
                continue
            tail = self.lab.node_log().splitlines()[-6:]
            if not self.lab.revive():
                self.lab.unasked.append(tail)
            self.note(("started again after it ended by itself",))

    def chaos(self):
        while not self.stop.wait(self.rng.uniform(40, 80)):
            say("  ending the node and starting it again")
            self.lab.restart()
            self.note(("restarted",))

    def faulted(self, faults):
        # Every kind in turn, in an order of the seed's, so that a short run has each.
        kinds = ["slow", "full"] + (["forward", "back"] if faults.clock else [])
        self.rng.shuffle(kinds)
        turn = 0
        while not self.stop.wait(self.rng.uniform(15, 35)):
            kind = kinds[turn % len(kinds)]
            turn += 1
            say(f"  fault: {kind}")
            if kind == "slow":
                faults.slow(20)
            elif kind == "full":
                faults.full(20)
            else:
                faults.jump(600 if kind == "forward" else -600)
            self.note(("fault", kind))


def present(path):
    """Whether a path exists; an unreadable path is not evidence of absence."""
    try:
        path.lstat()
    except FileNotFoundError:
        return False
    return True


def record(path):
    """A record the node keeps, as JSON. On Windows a file being replaced at
    that moment refuses to open for a few milliseconds, so it is read again."""
    for attempt in range(50):
        try:
            return json.loads(path.read_text(encoding="utf-8"))
        except PermissionError:
            if attempt == 49:
                raise
            time.sleep(0.05)


def entries(directory, missing_ok=False):
    try:
        return list(directory.iterdir())
    except FileNotFoundError:
        if missing_ok:
            return []
        raise


def settled(lab, talks):
    """Whether every conversation kept here is idle. Words still waiting to be handed over are kept in the
    node's records, not in a conversation's files: they are seen only as they reach the model."""
    # An open command can fail after creating its conversation.
    found = {directory.name for directory in entries(lab.conversations())}
    for talk in sorted(set(talks) | found):
        directory = lab.conversations() / talk
        # An opening the node did not live to record is no conversation (`world-concurrency.md`,
        # Codex 对话出生): nothing of it is listed, working or waiting.
        if talk not in talks and not (directory / "about").exists():
            continue
        state = record(directory / "now")
        if (not isinstance(state, dict) or state.get("activity") not in ("busy", "idle", "asleep")
                or "turn" not in state or (state["turn"] is not None and not isinstance(state["turn"], str))):
            raise ValueError(f"{talk}: invalid activity record: {state!r}")
        if state["activity"] == "busy" or state.get("turn"):
            return False
    return True


def history_marks(lab, thread):
    """The marks of the words Codex's own record of the thread holds as the user's. Words taken into a
    turn whose request to the model failed go into the record as the turn ends, and no request carries
    them until the conversation's next turn."""
    try:
        paths = thread_files(lab, thread)
    except (OSError, ValueError):
        return set()
    held = set()
    for path in paths:
        for line in path.read_text(encoding="utf-8", errors="replace").splitlines():
            if "#w" not in line:
                continue
            try:
                row = json.loads(line)
            except ValueError:
                continue
            payload = row.get("payload") if isinstance(row.get("payload"), dict) else {}
            if row.get("type") == "response_item" and payload.get("type") == "message" and payload.get("role") == "user":
                held.update(re.findall(r"#w\d+", json.dumps(payload, ensure_ascii=False)))
    return held


def thread_of(lab, talk):
    """The recorded Codex thread, before anything of the conversation can be deleted."""
    about = record(lab.conversations() / talk / "about")
    if not isinstance(about, dict) or not isinstance(about.get("session"), str) or not about["session"]:
        raise ValueError(f"{talk}: no Codex thread in its identity record")
    if about.get("home") is not None and Path(about["home"]).resolve() != lab.codex_home.resolve():
        raise ValueError(f"{talk}: Codex home differs from this lab's: {about['home']}")
    return about["session"]


def thread_files(lab, thread):
    """Find a thread's rollouts in both Codex stores, surfacing every scan error."""
    if not thread:
        raise ValueError("cannot check a Codex thread whose identity was not captured")
    pending = [path for path in entries(lab.codex_home) if path.name in ("sessions", "archived_sessions")]
    found = []
    while pending:
        for path in entries(pending.pop(), missing_ok=True):
            try:
                metadata = path.lstat()
            except FileNotFoundError:
                # Another worker can finish deleting an unrelated thread during this scan.
                continue
            if stat.S_ISDIR(metadata.st_mode):
                pending.append(path)
            elif thread in path.name:
                found.append(path)
    return found


def listed(lab, timeout=120):
    code, out = lab.run("data", "list", "--json", timeout=timeout)
    if code != 0:
        raise RuntimeError(f"data list failed ({code}): {out[-2000:]}")
    space = json.loads(out)
    if not isinstance(space, dict) or not isinstance(space.get("conversations"), list):
        raise ValueError(f"data list has no conversation list: {out[-2000:]}")
    names = []
    for conversation in space["conversations"]:
        if not isinstance(conversation, dict) or not isinstance(conversation.get("name"), str):
            raise ValueError(f"data list has an invalid conversation: {conversation!r}")
        names.append(conversation["name"])
    return names


def left_of(lab, talk, thread, timeout=120):
    """What is still here of a deleted conversation: its directory, its listing, its Codex rollouts."""
    left = []
    if present(lab.conversations() / talk):
        left.append("its directory")
    if talk in listed(lab, timeout=timeout):
        left.append("its listing")
    files = thread_files(lab, thread)
    if files:
        left.append(f"its Codex thread {thread}: {files[:5]}")
    return left


def halfway(lab):
    """The conversations whose deletion was begun and is not done: their intent is still kept."""
    return sorted(directory.name for directory in entries(lab.conversations())
                  if present(directory / "deleting") or present(directory / "host-deleted"))


# A node ended between writing a command's record and starting its
# supervisor holds that command, and its conversation's deletion, until the
# machine restarts (history `conversation-deletion`): known for one such
# command in a run, a failure for two.
HALF_STARTED = "its supervisor was gone when the node started"


def half_started(lab, undeleted):
    """The deletions whose last refusal says nothing but one reason, a command a node ended as it
    started it, and the line closing every refusal, with the commands that were."""
    known, commands = [], set()
    for entry in undeleted:
        name = entry[0]
        lines = [line.rstrip("\r") for line in str(entry[-1]).splitlines() if line.strip()]
        lines = [line for line in lines if line != "fastctx: not everything named was deleted"]
        found = re.fullmatch(rf"{re.escape(name)}: not deleted: (j-\w+), a command it started, still runs here; "
                             r"stop it first \(fastctx stop \1\)", lines[0]) if len(lines) == 1 else None
        if not found:
            continue
        record = lab.home / "world" / "conversations" / name / "jobs" / f"{found.group(1)}.json"
        try:
            job = json.loads(record.read_text(encoding="utf-8"))
        except (OSError, ValueError):
            continue
        how = (job.get("end") or {}).get("how") or {}
        if job.get("supervisor") is None and job.get("pid") is None and how.get("reason") == HALF_STARTED:
            known.append(entry)
            commands.add((name, found.group(1)))
    return known, commands


def left_running(lab, deleted):
    """The commands the drill left running that ended, in the conversations kept: (conversation, job)."""
    ended = []
    for path in sorted(lab.conversations().glob("*/jobs/*.json")):
        talk = path.parent.parent.name
        if talk in deleted:
            continue
        try:
            job = json.loads(path.read_text(encoding="utf-8"))
        except (OSError, ValueError):
            continue
        if job.get("end") and LEFT_RUNNING.match(job.get("script") or ""):
            ended.append((talk, job.get("id")))
    return ended


def told_ends(requests):
    """The commands whose ends a request to the model told."""
    return {job for request in list(requests) for job in ENDED.findall(json.dumps(request))}


def history_ends(lab, thread):
    """The commands whose ends Codex's own record of the thread holds, as a notice or with a tool's
    answer: one taken into a turn whose request to the model failed is read at the next turn."""
    try:
        paths = thread_files(lab, thread)
    except (OSError, ValueError):
        return set()
    held = set()
    for path in paths:
        for line in path.read_text(encoding="utf-8", errors="replace").splitlines():
            if "ended (" not in line:
                continue
            try:
                row = json.loads(line)
            except ValueError:
                continue
            if row.get("type") == "response_item":
                held.update(ENDED.findall(json.dumps(row.get("payload"), ensure_ascii=False)))
    return held


def unheard_ends(lab, deleted, threads, requests):
    """Of those, the ones whose end neither a request to the model nor the conversation's own record
    holds."""
    told = told_ends(requests)
    unheard = [(talk, job) for talk, job in left_running(lab, deleted) if job not in told]
    held = {talk: history_ends(lab, threads[talk]) for talk in {talk for talk, _ in unheard} if talk in threads}
    return [(talk, job) for talk, job in unheard if job not in held.get(talk, set())]


def check_empty(label, probe):
    try:
        left = probe()
    except Exception as error:  # noqa: BLE001 - an observation failure is a failed check
        return check(label, False, f"{type(error).__name__}: {error}")
    return check(label, not left, left)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("program")
    parser.add_argument("--codex", default=shutil.which("codex"))
    parser.add_argument("--minutes", type=float, default=4)
    parser.add_argument("--workers", type=int, default=4)
    parser.add_argument("--restarts", action="store_true")
    parser.add_argument("--panics", action="store_true", help="a holder of a lock panics once in each node started")
    parser.add_argument("--drops", type=int, metavar="EVERY",
                        help="every EVERY-th asking for a conversation's waiting work is lost")
    parser.add_argument("--swap", metavar="OTHER", help="another release's program, put in place at every other restart")
    parser.add_argument("--faults", action="store_true", help="on Linux as root, a slow and a full disk now and then")
    parser.add_argument("--clock", action="store_true", help="with --faults, the system's clock moved both ways too")
    parser.add_argument("--earlier-ways", metavar="JSON",
                        help="the lab's earlier-ways.json: the pieces its node does the earlier way")
    parser.add_argument("--seed", type=int, default=int(time.time()))
    parser.add_argument("--root", help="where the lab's directory goes; the system's temporary directory without it")
    args = parser.parse_args()
    if not args.codex:
        sys.exit("no codex program: give --codex")
    if args.faults and (os.name == "nt" or os.geteuid() != 0):
        sys.exit("--faults needs Linux and root")
    # Another program takes the World only as a node is started again.
    args.restarts = args.restarts or bool(args.swap)
    if args.panics and not args.restarts:
        # The panics are armed in the nodes the run starts again, once the lab is set up.
        sys.exit("--panics needs --restarts: each node started again has its own")
    say(f"seed {args.seed}")
    rng = random.Random(args.seed)
    root = Path(tempfile.mkdtemp(prefix="fastctx-concurrency-", dir=args.root))
    mock = lab = drill = faults = None
    threads = []
    try:
        mock = Mock()
        lab = Lab(args.program, args.codex, root, mock)
        if args.earlier_ways:
            # Read by the node as it starts: the pieces it does the earlier way.
            (lab.home / "world").mkdir(parents=True, exist_ok=True)
            (lab.home / "world" / "earlier-ways.json").write_text(
                json.dumps(json.loads(args.earlier_ways)), encoding="utf-8")
            say(f"  earlier ways: {args.earlier_ways}")
        if args.swap:
            lab.programs.append(Path(args.swap))
        if args.faults:
            faults = Faults(lab, args.clock)
            faults.prepare()
            lab.faults = faults
        if not lab.start_node():
            raise RuntimeError("this lab's node did not take its World")
        code, out = lab.run("apply", "--target", "codex", "--home", str(lab.codex_home), "--workbench", timeout=180)
        if not check("the Codex login gets the World's tools", code == 0, out):
            return 1
        if args.panics:
            # From the next node started: nothing keeps this one while the lab is set up.
            lab.panics = random.Random(args.seed + 1)
        if args.drops:
            # The node that set the lab up loses nothing; the one started now does.
            lab.drops = args.drops
            lab.restart()
        drill = Drill(lab, rng)
        threads = [threading.Thread(target=drill.guarded, args=(f"worker {index}", drill.worker, index), daemon=True)
                   for index in range(args.workers)]
        threads.append(threading.Thread(target=drill.guarded, args=("plain-call probe", drill.probe), daemon=True))
        if args.restarts:
            threads.append(threading.Thread(target=drill.guarded, args=("node restarter", drill.chaos), daemon=True))
        if args.panics:
            threads.append(threading.Thread(target=drill.guarded, args=("node keeper", drill.keeper), daemon=True))
        if faults:
            threads.append(threading.Thread(target=drill.guarded, args=("fault injector", drill.faulted, faults),
                                            daemon=True))
        for thread in threads:
            thread.start()
        drill.stop.wait(args.minutes * 60)
        drill.stop.set()
        for thread in threads:
            thread.join(timeout=360)
        if not check("every worker came back", all(not thread.is_alive() for thread in threads)):
            return 1
        for thread in drill.speakers:
            thread.join(timeout=300)
        if not check("every concurrent speaker came back", all(not thread.is_alive() for thread in drill.speakers)):
            return 1
        check("no background thread failed", not drill.background_failures, drill.background_failures)
        say(f"  {len(drill.outcomes)} things done, {len(drill.deleted)} conversations deleted, {len(mock.requests)} model requests")
        opened = sum(1 for outcome in drill.outcomes if outcome[0] == "opened")
        failures = [outcome for outcome in drill.outcomes if outcome[0] == "open failed"]
        check("conversations opened and were spoken to", opened > 0 and len(mock.requests) > 0, failures[:3])
        if not args.drops:
            ends = sum(1 for request in mock.requests if ENDED.search(json.dumps(request)))
            check("commands left running ended and their ends went in as notices", ends > 0, f"{ends} ends heard")
        check("deletion was actually attempted while a conversation was working", drill.deleted_while_busy > 0)
        known, commands = half_started(lab, drill.undeleted)
        for name, command in sorted(commands):
            say(f"KNOWN {name} is not deleted: a node ended as it started its command {command}")
        undeleted = [entry for entry in drill.undeleted if entry not in known] + (known if len(commands) > 1 else [])
        check("every deletion went through within two minutes of stopping what its conversation ran",
              bool(drill.deleted) and not undeleted, undeleted[:5] or "no deletion completed")
        if args.restarts:
            check("the node was restarted", any(outcome[0] == "restarted" for outcome in drill.outcomes))
            say(f"  restarts answered again after {', '.join(f'{seconds:.1f}' for seconds in lab.restart_seconds)} s")
            check(f"the node took requests again within {RESTARTED_WITHIN:.0f} s of each restart",
                  bool(lab.restart_seconds) and max(lab.restart_seconds) <= RESTARTED_WITHIN,
                  [round(seconds, 1) for seconds in lab.restart_seconds])
        if faults:
            wanted = {"slow", "full"} | ({"clock forward", "clock back"} if args.clock else set())
            check("the node was put through every fault asked for", wanted <= set(faults.done), faults.done)
            check_empty("no store on the node's disk was found damaged or set aside", faults.damaged)
        unsaid = [outcome for outcome in drill.outcomes if outcome[0] == "said" and outcome[3] != 0]
        reasons = {}
        for outcome in unsaid:
            reason = re.sub(r"[0-9a-f]{4,}", "…", outcome[5].splitlines()[-1] if outcome[5] else "")
            reasons[reason] = reasons.get(reason, 0) + 1
        said = sum(1 for outcome in drill.outcomes if outcome[0] == "said")
        say(f"  {said} words said, {len(unsaid)} not: " + "; ".join(f"{count}x {reason}" for reason, count in sorted(reasons.items(), key=lambda item: -item[1])[:6]))
        deletes = [outcome for outcome in drill.outcomes if outcome[0] == "delete"]
        say(f"  {len(deletes)} deletions tried, {len(drill.deleted)} done")
        for outcome in deletes[:6]:
            say(f"    {outcome}")
        check("sampled plain calls answered within a few seconds outside restarts",
              drill.plain_calls > 0 and not drill.slow_calls, drill.slow_calls[:20] or "no plain call observed")
        def unarrived():
            """Words said to be taken that no request to the model has carried yet."""
            carried = dict(mock.marked)
            lost = sorted((mark, talk) for mark, (taken, talk) in drill.spoken.items() if taken and carried.get(mark, 0) == 0)
            if args.drops:
                # Words left waiting for their conversation's owner go with a conversation deleted meanwhile.
                lost = [(mark, talk) for mark, talk in lost if talk not in drill.deleted]
            return lost

        def unaccounted():
            """Of those, the words their conversation's own record does not hold either."""
            held = {}
            for _, talk in unarrived():
                if talk in drill.threads and talk not in held:
                    held[talk] = history_marks(lab, drill.threads[talk])
            return [(mark, talk) for mark, talk in unarrived() if mark not in held.get(talk, set())]
        try:
            until("every conversation settles", lambda: settled(lab, list(drill.talks)), limit=180, every=2)
            late = unaccounted()
            if late:
                idle = time.monotonic()
                try:
                    until("every word said to be taken reaches the model", lambda: not unaccounted(), limit=WORDS_ARRIVE, every=1)
                except RuntimeError:
                    pass
                still = unaccounted()
                say(f"  {len(late)} words said to be taken were still to reach the model once every conversation was "
                    f"idle; {len(late) - len(still)} did within {time.monotonic() - idle:.0f} s: {late[:8]}")
                until("every conversation settles once their turns end", lambda: settled(lab, list(drill.talks)), limit=180, every=2)
            check("every conversation settled: none working", True)
        except RuntimeError as error:
            check("every conversation settled: none working", False, error)
        if args.drops:
            # With every asking lost, the end of a command left running goes in at its conversation's
            # reconciler's look, ten seconds on or later, and turns are as few as those looks: one
            # deleted meanwhile takes the end along, as it takes the words waiting with it. Every end
            # in a conversation kept reaches the model.
            try:
                until("every end of a command left running reaches the model",
                      lambda: not unheard_ends(lab, drill.deleted, drill.threads, mock.requests), limit=WORDS_ARRIVE,
                      every=1)
                until("every conversation settles once their turns end", lambda: settled(lab, list(drill.talks)),
                      limit=180, every=2)
            except RuntimeError:
                pass
            ended, told = left_running(lab, drill.deleted), told_ends(mock.requests)
            unheard = unheard_ends(lab, drill.deleted, drill.threads, mock.requests)
            recorded = sum(1 for _, job in ended if job not in told) - len(unheard)
            check(f"commands left running ended and their ends went in as notices ({len(ended)} ended in "
                  f"conversations kept, {recorded} of them only in their record after a turn that failed; "
                  f"{len(told)} ends told the model in all)", not unheard, unheard[:20])
        try:
            until("no deletion is left halfway", lambda: not halfway(lab), limit=RECOVERY_OBSERVATION, every=2)
            check("deletions a stopped node began were finished: no deletion is left halfway", True)
        except RuntimeError as error:
            check("deletions a stopped node began were finished: no deletion is left halfway", False, error)
        for talk in list(drill.deleted):
            check_empty(f"{talk}, deleted, left no directory, listing or Codex rollout",
                        lambda: left_of(lab, talk, drill.threads[talk]))
        carried = dict(mock.marked)
        twice = sorted(mark for mark, times in carried.items() if times > 1)
        lost = unaccounted()
        unanswered = [item for item in unarrived() if item not in lost]
        if unanswered:
            # Taken into a turn whose request to the model failed: in the conversation's history, read by
            # the model at the conversation's next turn (history note `session-delivery`).
            say(f"  {len(unanswered)} words taken into a turn that failed are in their conversation's history, "
                f"not yet answered: {unanswered[:8]}")
        check(f"words said to be taken reached their conversation's model, and none twice ({len(drill.spoken)} spoken, "
              f"{sum(taken for taken, _ in drill.spoken.values())} taken)", not twice and not lost,
              f"twice: {twice[:20]}; taken and never asked of the model: {lost[:20]}")
        if args.swap:
            say(f"  the other program was put in place {lab.swaps} times")
        # What the conversations' reconcilers counted: their looks, and the work they found waiting with
        # nothing set to do it. A release before them keeps no such count, and one before their name changed keeps it as owner-checks.json.
        counted = {}
        for name in ("reconciler-checks.json", "owner-checks.json"):
            try:
                counted = record(lab.home / "world" / name)
                break
            except FileNotFoundError:
                continue
        found = counted.get("found", {})
        say(f"  reconcilers looked {counted.get('looks', 0)} times and found {found or 'nothing'}"
            + (f"; the latest: {counted.get('latest', [])[-5:]}" if found else ""))
        ways = json.loads(args.earlier_ways) if args.earlier_ways else {}
        owners = "off" not in (ways.get("reconcilers"), ways.get("owners"))
        if not owners:
            say("  the lab asked for no reconcilers: nothing they would count is held to")
        elif args.drops == 1 and not args.restarts:
            # With every asking lost and no node started anew, which asks for everything once more,
            # nothing but the reconcilers hands over what waits.
            check("work whose asking was lost was found and asked for again", bool(found), counted)
        elif not args.drops and not args.panics:
            check("the reconcilers found no work left with nothing set to do it", not found, counted)
        check_empty("the node's log has no lock out of order, nothing stuck, no circle, no panic but the drill's",
                    lambda: [line for line in lab.node_log().splitlines()
                             if BAD_LINES.search(line) and not (args.panics and LAB_PANIC.search(line))])
        if args.panics:
            check("the node ended by itself only on the drill's own fault", not lab.unasked, lab.unasked)
            say(f"  nodes that ended by themselves and were started again: {lab.fell}")
            # What a node writes to its log, and one before it to its standard error.
            out = lab.root / "node.out"
            log = lab.node_log() + (out.read_text(encoding="utf-8", errors="replace") if out.exists() else "")
            # The panic's own line, without the lines that tell of the task it stopped.
            met = re.findall(r"^a lab panic at (?:held/)?(\S+)$", lab.node_log(), re.M)
            # Told by the node as it ends, and followed by a node starting: whichever way the drill
            # came to start it, as one a command started took the World meanwhile.
            ended = log.find("the process ends for its keeper to start it anew: a lab panic at node-start/")
            check("a node whose start stopped on a fault ended, and was started again",
                  ended >= 0 and " starting as " in log[ended:], (met, lab.fell))
            say(f"  holders that panicked: {len(met)} of {len(lab.armed)} nodes started ({', '.join(met) or 'none'}); "
                f"moments chosen: {lab.armed}")
            # A task that had served a while and stopped for good, and one made again after its fault
            # (`fastctx-platform/src/task.rs`, `lasting.rs`): where each was started.
            lost = re.findall(r"a task started at (\S+) stopped on a fault after \d+ s; what it served", log)
            again = re.findall(r"a task started at (\S+) stopped on a fault after \d+ s, and is made again", log)
            say(f"  tasks lost to a fault after serving a while: {len(lost)} ({', '.join(sorted(set(lost))) or 'none'})")
            say(f"  tasks made again after a fault: {len(again)} ({', '.join(sorted(set(again))) or 'none'})")
        # What the node counted of its faults across every process the lab started (`fastctx doctor
        # checks`), against what its log tells of each. A release before keeps no such count.
        if not args.swap:
            code, out = lab.run("doctor", "checks", "--json", timeout=60)
            told = None
            if code == 0 and out.strip():
                try:
                    told = json.loads(out.strip().splitlines()[-1])
                except ValueError:
                    told = None
            check("the node tells its checks", told is not None, out[-400:])
            if told:
                sure, every = faults_told(lab.node_log())
                if args.clock:
                    # With the clock moved, the log's times cannot tell what came just before an end.
                    sure = {kind: 0 for kind in sure}
                counted_faults = told.get("faults", {})
                for kind in ("tasks", "restarted"):
                    check(f"the checks count the {kind} faults the log tells: {counted_faults.get(kind, 0)} "
                          f"(between {sure[kind]} and {every[kind]})",
                          sure[kind] <= counted_faults.get(kind, 0) <= every[kind], (sure, every, counted_faults))
                check("the checks tell no gate held over a wait outside", not told.get("held_outside"),
                      told.get("held_outside"))
                say(f"  checks: faults {counted_faults}; held through by design {told.get('held_through', {})}; "
                    f"owners {told.get('owners', {}).get('looks', 0)} looks, found {told.get('owners', {}).get('found', {})}")
    except Exception as error:  # noqa: BLE001 - keep the lab and a failed verdict on setup or inspection errors
        check("the drill completed", False, f"{type(error).__name__}: {error}")
    finally:
        if drill:
            drill.stop.set()
        try:
            if lab:
                lab.end_all()
            deadline = time.monotonic() + 30
            for thread in threads + (drill.speakers if drill else []):
                thread.join(timeout=max(0, deadline - time.monotonic()))
                if thread.is_alive():
                    check("every drill thread ended during cleanup", False, thread.name)
        except Exception as error:  # noqa: BLE001 - cleanup failure must not erase the verdict
            check("the lab's processes could be ended", False, error)
        finally:
            if mock:
                try:
                    mock.close()
                except Exception as error:  # noqa: BLE001 - mock cleanup is part of the verdict
                    check("the model mock ended", False, error)
        if lab and not all(RESULTS):
            say("--- node.log (last 80 lines) ---")
            try:
                say("\n".join(lab.node_log().splitlines()[-80:]))
            except OSError as error:
                say(f"could not read node.log: {error}")
        if faults:
            # The node's World stays in the disk image, kept with the lab.
            faults.end()
        say(f"lab: {root}")
    return 0 if all(RESULTS) else 1


if __name__ == "__main__":
    sys.exit(main())
