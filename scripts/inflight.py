#!/usr/bin/env python3
"""The in-flight drill: work left under way as one release of the World ends, taken over by another
and handed back.

One node in a fresh directory, its Codex login pointed at the model mock (`model_mock.py`), as in
`concurrency.py`: no request goes to any model vendor. Each round leaves several kinds of work under
way at once, each in a conversation of its own, ends the node at once as a power cut does, puts the
other release in its place on the same World, and lets it serve; then the same again with the first
release, so each takes over what the other left. What must hold, whichever release ran before:

- words sent while a turn waits on its model reach the model once. Input still waiting
  in the host may instead return to the user's queue after the restart. Release it and
  require exactly one copy in the model request. If a legacy version takes over, verify
  the pending message when the current build returns;
- a command left running in the background: its end reaches its conversation once;
- a timer set with `fastctx timer set` fires once, into its own conversation;
- a conversation whose deletion the end of the node cut off: it is gone within the time recovery
  takes, nothing of it left (its directory, its listing, its Codex thread);
- every conversation left settled: none working, no words waiting;
- the node's log tells of no lock out of order, nothing stuck, no gate held over a wait outside
  that the code did not say it holds, and no panic.

    python scripts/inflight.py FIRST OTHER [--codex CODEX] [--rounds 2] [--root DIR] [--seed N]

FIRST and OTHER are fastctx builds of two releases, built from source as the development builds
are (a release build lets the World's processes see the machine's own Codex and Claude logins).
"""
import argparse
import json
import random
import re
import sys
import tempfile
import threading
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import concurrency  # noqa: E402
from concurrency import Lab, check, entries, say, thread_of, until  # noqa: E402
from model_mock import Mock  # noqa: E402

# A mark the drill looks for in what the model is asked, made by the command that prints it so that the
# command's own text does not carry it.
SEEN = re.compile(r"#[jt][A-Z]\d+\b")
# How long deletion's recovery may take to finish what the end of the node cut off.
RECOVERED_WITHIN = concurrency.RECOVERY_OBSERVATION


def counted(mock, thread=None):
    """For each mark of `SEEN`, the most items of one request that carry it: of the requests of the
    Codex thread `thread` alone where it is given (Codex names its thread as the request's
    `prompt_cache_key`), of every request otherwise."""
    most = {}
    with mock.lock:
        requests = list(mock.requests)
    if thread is not None:
        requests = [request for request in requests if (request.get("body") or {}).get("prompt_cache_key") == thread]
    for request in requests:
        found = {}
        for item in (request.get("body") or {}).get("input") or []:
            for mark in set(SEEN.findall(json.dumps(item, ensure_ascii=False))):
                found[mark] = found.get(mark, 0) + 1
        for mark, times in found.items():
            most[mark] = max(most.get(mark, 0), times)
    return most


def elsewhere(mock, thread, mark):
    """Whether a request of a thread other than `thread` carries `mark`: one delivered to the wrong
    conversation, or to more than one."""
    with mock.lock:
        requests = list(mock.requests)
    return any(mark in json.dumps((request.get("body") or {}).get("input") or [], ensure_ascii=False)
               for request in requests if (request.get("body") or {}).get("prompt_cache_key") != thread)


def confirm_input(lab, mock, index, mark, waiting, accepted):
    """A turn number alone is not proof. Check model input after explicit recovery."""
    if accepted and not mock.marked.get(mark, 0):
        def returned():
            read, text = lab.run("conversation", "queue", waiting, "--json")
            if read:
                return None
            candidates = [entry for entry in json.loads(text)["queue"] if mark in entry["text"]]
            if len(candidates) == 1 and candidates[0].get("returned") and not candidates[0]["sending"]:
                return candidates[0]
            return None

        if until(f"{mark} returned or reached the model", lambda: mock.marked.get(mark) or returned(), limit=45):
            candidate = returned()
            if candidate and not mock.marked.get(mark):
                retry, out = lab.run("conversation", "queue", waiting, "--send", candidate["id"])
                arrived = until(f"{mark} arrived on explicit release", lambda: mock.marked.get(mark), limit=60)
                check(f"round {index}: interrupted input could be sent explicitly", retry == 0 and arrived, out[-400:])
    times = mock.marked.get(mark, 0)
    check(f"round {index}: words sent as the node ended went in once ({'taken' if accepted else 'failed'})",
          times == 1 if accepted else times <= 1, (waiting, times))


class Round:
    """One round: work left under way in the release now in place, taken over by the other."""

    def __init__(self, lab, mock, index, rng):
        self.lab, self.mock, self.index, self.rng = lab, mock, index, rng
        self.marks = {}
        self.threads = {}
        self.words = {}
        self.deleting = None

    def open(self):
        code, out = self.lab.run("talk", "--open", "codex", "hello", timeout=240)
        found = re.search(r"=== opened (\S+) on ", out)
        if code != 0 or not found:
            raise RuntimeError(f"opening a conversation failed ({code}): {out[-600:]}")
        self.threads[found.group(1)] = thread_of(self.lab, found.group(1))
        return found.group(1)

    def leave(self):
        """Leaves each kind of work under way, and returns once all of it is."""
        index = self.index
        # A command left running: its end comes back as a notice of its own, after the node is gone.
        ending = self.open()
        mark = f"#jA{index}"
        command = self.lab.on(f"sleep 12; printf '%s\\n' '#j''A{index}'")
        code, out = self.lab.run("talk", ending, f"[[later: {command}]]", timeout=120)
        if code != 0:
            raise RuntimeError(f"leaving a command running failed ({code}): {out[-600:]}")
        self.marks[mark] = ending
        # A timer: fires after the node is gone, into its conversation. Its words reach the model
        # only as it fires.
        timing = self.open()
        mark = f"#tC{index}"
        due = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(time.time() + 25))
        code, out = self.lab.run("timer", "set", f"drill-{index}", timing, due, f"{mark} fired", timeout=60)
        if code != 0 or timing not in out:
            raise RuntimeError(f"leaving a timer failed ({code}): {out[-600:]}")
        self.marks[mark] = timing
        # Words sent while a turn waits on its model, the node ended as they go.
        waiting = self.open()
        slow = threading.Thread(target=self.lab.run, args=("talk", waiting, "[[slow: 8]]"), kwargs={"timeout": 120},
                                daemon=True)
        slow.start()
        time.sleep(2)
        words = f"more words #w{9000 + index}"
        speaking = {}

        def speak():
            speaking["result"] = self.lab.run("talk", waiting, words, timeout=120)

        talking = threading.Thread(target=speak, daemon=True)
        talking.start()
        # A conversation whose deletion the end of the node cuts off.
        doomed = self.open()
        self.deleting = (doomed, thread_of(self.lab, doomed))
        deleting = threading.Thread(target=self.lab.run, args=("data", "delete", "--yes", doomed), kwargs={"timeout": 120},
                                    daemon=True)
        time.sleep(self.rng.uniform(0.2, 0.8))
        deleting.start()
        time.sleep(self.rng.uniform(0.05, 0.4))
        return talking, speaking, f"#w{9000 + index}", waiting

    def check(self, deferred, talking, speaking, mark, waiting):
        lab, index = self.lab, self.index
        talking.join(timeout=150)
        code = speaking.get("result", (-1, ""))[0]
        # The end of the command, the timer: once each.
        for seen, conversation in self.marks.items():
            thread = self.threads[conversation]
            ok = until(f"{seen} reached {conversation}", lambda seen=seen, thread=thread: counted(self.mock, thread).get(seen),
                       limit=180)
            check(f"round {index}: {seen} reached its conversation once, and no other",
                  ok and counted(self.mock, thread).get(seen) == 1 and not elsewhere(self.mock, thread, seen),
                  (conversation, counted(self.mock, thread).get(seen), elsewhere(self.mock, thread, seen)))
        # A rollback cannot operate the newer queue. Keep the obligation
        # until a build that can inspect it takes the same World back.
        deferred.append((index, mark, waiting, code == 0))
        if lab.run("conversation", "queue", "--help")[0] == 0:
            for case in deferred:
                confirm_input(lab, self.mock, *case)
            deferred.clear()
        # The deletion cut off: finished by recovery, nothing of it left.
        doomed, thread = self.deleting
        gone = until(f"{doomed} is gone", lambda: not concurrency.left_of(lab, doomed, thread),
                     limit=RECOVERED_WITHIN, every=5)
        check(f"round {index}: a deletion cut off was finished and nothing of it is left", gone,
              (doomed, concurrency.left_of(lab, doomed, thread)))


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("first")
    parser.add_argument("other")
    parser.add_argument("--codex")
    parser.add_argument("--rounds", type=int, default=2)
    parser.add_argument("--root")
    parser.add_argument("--seed", type=int, default=int(time.time()))
    args = parser.parse_args()
    rng = random.Random(args.seed)
    say(f"seed {args.seed}")
    codex = args.codex or concurrency.shutil.which("codex")
    if not codex:
        parser.error("no codex program: give --codex")
    root = Path(tempfile.mkdtemp(prefix="fastctx-inflight-", dir=args.root))
    say(f"lab: {root}")
    mock = Mock()
    lab = Lab(Path(args.first), codex, root, mock)
    lab.alternate(args.other)
    try:
        if not lab.start_node():
            raise RuntimeError("the lab's node did not start")
        lab.verify_program()
        code, out = lab.run("apply", "--target", "codex", "--home", str(lab.codex_home), "--workbench", timeout=180)
        check("the Codex login gets the World's tools", code == 0, out[-600:])
        deferred = []
        for index in range(args.rounds * 2):
            way = "the first release, then the other" if index % 2 == 0 else "the other release, then the first"
            say(f"round {index}: {way}")
            round_ = Round(lab, mock, index, rng)
            left = round_.leave()
            # Ended at once with all of it under way, and the other release put in its place.
            lab.restart()
            round_.check(deferred, *left)
        if deferred:
            lab.restart()
            for case in deferred:
                confirm_input(lab, mock, *case)
        settled = until("every conversation settles", lambda: concurrency.settled(lab, [path.name for path in entries(lab.conversations(), missing_ok=True)]),
                        limit=180, every=2)
        check("every conversation is left settled", settled)
        bad = [line for line in lab.node_log().splitlines() if concurrency.BAD_LINES.search(line)]
        check("the node's log has no lock out of order, nothing stuck, no gate held over a wait outside, no panic",
              not bad, bad[:12])
    except Exception as error:  # noqa: BLE001 - a failed setup is a failed drill
        check("the drill completed", False, f"{type(error).__name__}: {error}")
    finally:
        try:
            lab.end_all()
        except Exception as error:  # noqa: BLE001
            check("everything of the lab ended", False, str(error))
        mock.close()
    failed = sum(1 for ok in concurrency.RESULTS if not ok)
    say(f"{len(concurrency.RESULTS) - failed} passed, {failed} failed")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
