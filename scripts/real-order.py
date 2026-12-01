"""Holds a node's record of what it truly did (`FASTCTX_LAB_REAL_ORDER`) to what must come before what.

    python scripts/real-order.py RECORD.jsonl [--json] [--show LAW]

The record is written by the node's lowest layers as things happen — the rows each commit changed,
each `now` published, what went to a Codex app-server and what came from it, what was asked on a
local connection and what was answered, each event shown — and owes nothing to the code that decides
when to do them. Each law here is about that order alone, whatever coordinates a conversation:

  sent-after-kept      words go to the host only once their hand-over, with every one of them marked as
                       being sent, is on the disk
  sent-once            nothing is sent to the host twice under one name
  answered-after-kept  whoever told words is answered that they landed only once they are kept on the disk
  turn-answered        answered that words began or joined a turn, that turn is the one the host gave
                       for them, the records say so, and `now` says the conversation works in it
  report-kept          a host's report is let go only once what it told of a turn is in the records
  idle-after-end       `now` says the conversation rests after a turn only once the turn's end is on the disk
  now-turn-known       `now` says a turn runs only once its host named that turn
  done-after-now       a turn's end is marked done only once `now` no longer says the turn runs
  shown-after-kept     an end is shown only once it is on the disk and `now` says so; words are shown as
                       heard only once their receipt is kept
  stop-after-asked     the host is asked to stop a turn only once who asked is in the records
  control-after-running  a control goes to the host only once the conversation's control is kept as running
                       on the disk, one at a time
  withdrawn-never-sent   a control that ended withdrawn never went to the host
  held-before-failed   a control the user asked for that was done and failed, or whose fate is unknown, ends
                       only once the composer let its place go and held the user's words after it; one that
                       failed without being done holds none

For each law: how many times its subject happened (`began`), how many of those the law speaks of
(`hit`), how many could be judged from the record (`judged`), how many were compared (`compared`), how
many were not and why (`left`), and how many broke it (`broke`). A law that judged nothing proved
nothing. Exit code 1 where any broke.

A node that ran without the record (one a command started by itself while the lab's was down) leaves a
hole: the places the records of a conversation are numbered by show it, and what would have to be
judged across it is left, and counted as left.
"""
import bisect
import collections
import json
import sys


class Law:
    def __init__(self, name):
        self.name, self.began, self.hit, self.judged, self.compared = name, 0, 0, 0, 0
        self.left, self.broke = collections.Counter(), []

    def numbers(self):
        return {"began": self.began, "hit": self.hit, "judged": self.judged, "compared": self.compared,
                "left": dict(self.left), "broke": len(self.broke)}


def load(path):
    rows = []
    with open(path, encoding="utf-8") as record:
        for at, line in enumerate(record):
            line = line.strip()
            if not line:
                continue
            try:
                row = json.loads(line)
            except ValueError:
                # The last line of a process ended at once may be cut.
                continue
            row["at"] = at
            rows.append(row)
    return rows


def text(value):
    """A column as text: told whole, or cut to what a checker looks for."""
    return value if isinstance(value, str) else ""


def field(value, name):
    """What a column says under `name`: of one told whole, by reading it; of one cut, what was kept."""
    if isinstance(value, dict):
        return value.get(name)
    if isinstance(value, str) and value.startswith("{"):
        try:
            found = json.loads(value)
        except ValueError:
            return None
        return found.get(name) if isinstance(found, dict) else None
    return None


class Record:
    """What happened, indexed by what the laws ask of it."""

    def __init__(self, rows):
        self.rows = rows
        self.durable = collections.defaultdict(list)       # database -> where its durable commits are
        self.pending = collections.defaultdict(list)       # (conversation, input) -> [(at, database, state)]
        self.marks = {}                                    # input -> marks of its words
        self.receipts = {}                                 # (conversation, input) -> where first kept
        self.heads = collections.defaultdict(list)         # hand-over -> [(at, database, turn)]
        self.members = collections.defaultdict(list)       # hand-over -> inputs
        self.joined = {}                                   # hand-over -> (at, turn)
        self.ends = {}                                     # (conversation, turn) -> (at, database)
        self.done = {}                                     # (conversation, turn) -> at
        self.started = {}                                  # (conversation, turn) -> at
        self.stops = {}                                    # turn -> at
        self.reports = {}                                  # report key -> (at, event, turn)
        self.let_go = []                                   # (at, report key)
        self.nows = collections.defaultdict(list)          # conversation -> [(at, now)]
        self.sent, self.told, self.shown = [], [], []
        self.asked, self.answered = {}, []
        self.boots = {}                                    # boot -> where its record begins
        self.places = {}                                   # conversation -> (its last record's place, boot)
        self.holes = collections.defaultdict(list)         # conversation -> where a boot began after unrecorded work
        self.torn = []                                     # holes within one boot: the record itself is not whole
        self.named = {}                                    # turn -> where its host first named it
        self.control_rows = collections.defaultdict(list)  # (conversation, control) -> [(at, database, state)]
        self.control_ends = {}                             # (conversation, control) -> (at, database, state, automatic)
        self.composers = collections.defaultdict(list)     # conversation -> [(at, queue, held)]
        for row in rows:
            getattr(self, "take_" + row["k"].replace("-", "_"), lambda row: None)(row)

    def take_boot(self, row):
        self.boots[row["boot"]] = row["at"]

    def placed(self, row, conversation, place, inserted):
        """The records of a conversation are numbered one after another as they are made: a number that
        skips, or one never seen made, was made by a node that kept no record. Since this run of the
        node last made one on the record, that is a tear in the record itself; before, a hole between
        two runs."""
        if not isinstance(place, int):
            return
        boot = row["boot"]
        last = self.places.get(conversation)
        if last is None:
            if inserted:
                self.places[conversation] = (place, boot)
            return
        most, made_in = last
        if place > most + 1 if inserted else place > most:
            if made_in == boot:
                self.torn.append((row["at"], conversation, most, place))
            else:
                began = self.boots.get(boot, row["at"])
                if began not in self.holes[conversation]:
                    self.holes[conversation].append(began)
        if inserted:
            self.places[conversation] = (max(most, place), boot)
        elif place > most:
            self.places[conversation] = (place, made_in)

    def hole(self, conversation, since, until):
        """Whether a node that kept no record worked on `conversation` between two places of the record."""
        return any(since < began <= until for began in self.holes.get(conversation, ()))

    def take_commit(self, row):
        at, database = row["at"], row["db"]
        if row.get("durable"):
            self.durable[database].append(at)
        for change in row.get("rows", []):
            table, action, columns = change["t"], change["a"], change["c"]
            if table == "conversation_records" and len(columns) >= 5:
                place, conversation, family, identity, body = columns[:5]
                self.placed(row, conversation, place, action == "insert")
                if family == "pending-inputs" and action != "delete":
                    self.pending[(conversation, identity)].append((at, database, field(body, "state")))
                    marks = body.get("marks") if isinstance(body, dict) else None
                    if marks is None and isinstance(body, str):
                        marks = sorted(set(part for part in body.replace('"', " ").split() if part.startswith("#w")))
                    self.marks.setdefault(identity, set()).update(marks or [])
                elif family == "delivery-receipts" and action == "insert":
                    self.receipts.setdefault((conversation, identity), at)
                elif family == "terminal-heads" and action == "insert":
                    self.ends.setdefault((conversation, identity), (at, database))
                elif family == "controls" and action != "delete":
                    self.control_rows[(conversation, identity)].append((at, database, str(field(body, "state") or "").lower()))
                elif family == "control-results" and action == "insert":
                    self.control_ends.setdefault((conversation, identity), (
                        at, database, str(field(body, "state") or "").lower(), bool(field(body, "automatic"))))
                elif family == "joined-handovers" and action != "delete":
                    self.joined[identity] = (at, text(body).strip('"'))
                elif "turn-stops" in family and action != "delete":
                    turn = field(body, "turn")
                    if turn:
                        self.stops.setdefault(turn, at)
                elif family.startswith("host-reports/"):
                    if action == "insert":
                        event = field(body, "event")
                        turn = field(body, "turn")
                        if isinstance(body, str) and "Happened" in body:
                            try:
                                inner = json.loads(body)["Happened"]["event"]
                                event, turn = inner.get("event"), inner.get("turn")
                            except (ValueError, KeyError, TypeError):
                                pass
                        self.reports[(conversation, identity)] = (at, event, turn)
                    elif action == "delete":
                        self.let_go.append((at, (conversation, identity)))
            elif table == "composers" and len(columns) >= 3 and action != "delete":
                queue, held = composer_of(columns[2])
                if queue is not None:
                    self.composers[columns[0]].append((at, queue, held))
            elif table == "handover_heads" and len(columns) >= 6 and action != "delete":
                self.heads[columns[1]].append((at, database, columns[5]))
            elif table == "handover_inputs" and len(columns) >= 5 and action == "insert":
                self.members[columns[1]].append((columns[0], columns[4]))
            elif table == "terminal_work" and len(columns) >= 2:
                if action == "delete":
                    self.done.setdefault((columns[0], columns[1]), at)
            elif table == "session_events" and len(columns) >= 4 and action == "insert":
                body = columns[3]
                if field(body, "event") == "turn_started" and field(body, "turn"):
                    self.started.setdefault((columns[0], field(body, "turn")), at)

    def take_now(self, row):
        self.nows[row["conversation"]].append((row["at"], row.get("now") or {}))

    def take_host_sent(self, row):
        self.sent.append(row)

    def take_host_told(self, row):
        self.told.append(row)
        if row.get("turn"):
            self.named.setdefault(row["turn"], row["at"])

    def take_shown(self, row):
        self.shown.append(row)

    def take_asked(self, row):
        self.asked[(row["boot"], row["conn"], row["id"])] = row

    def take_answered(self, row):
        self.answered.append(row)

    def on_disk_before(self, database, since, before):
        """Whether what was committed at `since` was on the disk before `before`: by a durable commit of
        its database at or after it."""
        found = self.durable[database]
        index = bisect.bisect_left(found, since)
        return index < len(found) and found[index] < before

    def now_before(self, conversation, before):
        """The last `now` of `conversation` published before `before`."""
        last = None
        for at, now in self.nows.get(conversation, []):
            if at >= before:
                break
            last = now
        return last


def composer_of(value):
    """What a composer's state as kept says: the ids of its queue in order, a command's with a leading `!`, and
    whether the release of its words is held. A short state is told whole, a long one as its storage cut it."""
    if isinstance(value, dict):
        return value.get("queue"), bool(value.get("held"))
    if isinstance(value, str) and value.startswith("{"):
        try:
            state = json.loads(value)
        except ValueError:
            return None, None
        if not isinstance(state, dict) or "queue" not in state:
            return None, None
        queue = [("!" if entry.get("command") else "") + str(entry.get("id", "")) for entry in state.get("queue") or []
                 if isinstance(entry, dict)]
        return queue, state.get("held") is not None
    return None, None


# What a Codex app-server is asked for a control the user or the World asked for: never anything else.
CONTROL_METHODS = ("thread/compact/start", "review/start", "thread/rollback", "thread/fork")


def handover_of(client):
    """The hand-over a name the World sends words under stands for, and which sending of it."""
    if not isinstance(client, str) or not client.startswith("fastctx:"):
        return None
    return client[len("fastctx:"):].split(":")[0]


def check(record):
    laws = {name: Law(name) for name in (
        "sent-after-kept", "sent-once", "answered-after-kept", "turn-answered", "report-kept",
        "idle-after-end", "now-turn-known", "done-after-now", "shown-after-kept", "stop-after-asked",
        "control-after-running", "withdrawn-never-sent", "held-before-failed")}

    # ---- What goes to the host -------------------------------------------------
    law, once = laws["sent-after-kept"], laws["sent-once"]
    names = collections.Counter()
    answers = {(row["boot"], row["id"]): row for row in record.told if row.get("id") is not None and not row.get("method")}
    turn_of_send = {}
    for send in record.sent:
        method = send.get("method")
        if method not in ("turn/start", "turn/steer"):
            continue
        law.began += 1
        once.began += 1
        handover = handover_of(send.get("client"))
        if handover is None:
            law.left["sent under no name of the World's"] += 1
            once.left["sent under no name of the World's"] += 1
            continue
        law.hit += 1
        once.hit += 1
        once.judged += 1
        once.compared += 1
        names[send["client"]] += 1
        if names[send["client"]] == 2:
            once.broke.append(f"{send['client']} was sent twice (second at {send['at']})")
        answer = answers.get((send["boot"], send.get("id")))
        if answer is not None and answer.get("turn"):
            turn_of_send[send["client"]] = (answer["at"], answer["turn"])
        published = [entry for entry in record.heads.get(handover, []) if entry[0] < send["at"]]
        members = record.members.get(handover, [])
        if not published or not members:
            law.judged += 1
            law.compared += 1
            law.broke.append(f"{send['client']} was sent at {send['at']} with no hand-over of it in the records before")
            continue
        law.judged += 1
        law.compared += 1
        first, database, _ = published[0]
        if not record.on_disk_before(database, first, send["at"]):
            law.broke.append(f"{send['client']} was sent at {send['at']} before its hand-over (kept at {first}) was on the disk")
            continue
        for conversation, input_id in members:
            sending = [entry for entry in record.pending.get((conversation, input_id), [])
                       if entry[2] == "sending" and entry[0] < send["at"]]
            if not sending or not record.on_disk_before(sending[-1][1], sending[-1][0], send["at"]):
                law.broke.append(f"{send['client']} was sent at {send['at']} before {input_id} was kept as being sent")
                break

    # ---- What whoever told words is answered -----------------------------------
    law, turned = laws["answered-after-kept"], laws["turn-answered"]
    for answer in record.answered:
        if answer.get("call") != "talk":
            continue
        law.began += 1
        turned.began += 1
        if not answer.get("ok"):
            law.left["answered with a failure"] += 1
            turned.left["answered with a failure"] += 1
            continue
        try:
            landed = json.loads(answer["reply"]).get("landed") or {}
        except ValueError:
            law.left["an answer too long to read"] += 1
            turned.left["an answer too long to read"] += 1
            continue
        kind = landed.get("kind")
        if kind not in ("new_turn", "joined_turn", "waiting"):
            law.left[f"landed as {kind}"] += 1
            turned.left[f"landed as {kind}"] += 1
            continue
        law.hit += 1
        asked = record.asked.get((answer["boot"], answer["conn"], answer["id"]))
        marks = set(asked.get("marks") or []) if asked else set()
        if not marks:
            law.left["words without a drill's mark"] += 1
            turned.left["words without a drill's mark"] += 1
            continue
        kept = [(key, entries) for key, entries in record.pending.items() if marks <= record.marks.get(key[1], set())]
        law.judged += 1
        law.compared += 1
        on_disk = any(entries[0][0] < answer["at"] and record.on_disk_before(entries[0][1], entries[0][0], answer["at"])
                      for _, entries in kept)
        if not on_disk:
            law.broke.append(f"words {sorted(marks)} were answered as {kind} at {answer['at']} before they were kept on the disk")
        if kind == "waiting":
            turned.left["answered as waiting"] += 1
            continue
        turned.hit += 1
        turn = landed.get("turn")
        inputs = {key[1] for key, _ in kept}
        handovers = [handover for handover, members in record.members.items() if inputs & {member for _, member in members}]
        given = [turn_of_send[client] for client in turn_of_send if handover_of(client) in handovers]
        if not given:
            turned.left["no answer of the host to their sending in the record"] += 1
            continue
        turned.judged += 1
        turned.compared += 1
        if not any(at < answer["at"] and host_turn == turn for at, host_turn in given):
            turned.broke.append(f"words {sorted(marks)} were answered as {kind} {turn} at {answer['at']}; the host gave {given}")
            continue
        if kind == "new_turn":
            accepted = any(at < answer["at"] and head_turn == turn
                           for handover in handovers for at, _, head_turn in record.heads.get(handover, []))
            if not accepted:
                turned.broke.append(f"words {sorted(marks)} were answered as begun {turn} at {answer['at']} before the records said so")
                continue
            conversation = next(iter(kept))[0][0]
            now = record.now_before(conversation, answer["at"])
            # The turn may have ended already as its words are answered.
            ended = record.ends.get((conversation, turn), (None,))[0]
            if (now is None or now.get("turn") != turn) and not (ended is not None and ended < answer["at"]):
                turned.broke.append(
                    f"words {sorted(marks)} were answered as begun {turn} at {answer['at']} while now said {now and now.get('turn')}")

    # ---- What a host reported --------------------------------------------------
    law = laws["report-kept"]
    for at, key in record.let_go:
        law.began += 1
        kept = record.reports.get(key)
        if kept is None:
            law.left["a report kept before the record began"] += 1
            continue
        _, event, turn = kept
        if event not in ("turn_started", "turn_ended") or not turn:
            law.left["tells of no turn's start or end"] += 1
            continue
        law.hit += 1
        law.judged += 1
        law.compared += 1
        conversation = key[0]
        end = record.ends.get((conversation, turn), (None,))[0]
        start = record.started.get((conversation, turn))
        if event == "turn_ended" and not (end is not None and end <= at):
            law.broke.append(f"the report that {turn} ended was let go at {at} with no end of it in the records")
        if event == "turn_started" and not ((start is not None and start <= at) or (end is not None and end <= at)):
            law.broke.append(f"the report that {turn} began was let go at {at} with nothing of it in the records")

    # ---- What `now` says, and when a turn's end is done with -------------------
    law, known = laws["idle-after-end"], laws["now-turn-known"]
    for conversation, nows in record.nows.items():
        before, before_at = None, -1
        for at, now in nows:
            running = before.get("turn") if before else None
            turn = now.get("turn")
            # Words answered by its host may begin the next turn before the report of the last one's
            # end is taken: `now` then goes on to the turn its host named, and says nothing of rest.
            if turn and turn != running:
                known.began += 1
                known.hit += 1
                if record.hole(conversation, before_at, at):
                    known.left["a node that kept no record worked in between"] += 1
                else:
                    known.judged += 1
                    known.compared += 1
                    named = record.named.get(turn)
                    if named is None or named > at:
                        known.broke.append(f"now of {conversation} said {turn} ran at {at} before its host named it")
            if running and turn is None:
                law.began += 1
                law.hit += 1
                end = record.ends.get((conversation, running))
                if end is None and record.hole(conversation, before_at, at):
                    law.left["a node that kept no record worked in between"] += 1
                else:
                    law.judged += 1
                    law.compared += 1
                    if end is None or not (end[0] < at and record.on_disk_before(end[1], end[0], at)):
                        law.broke.append(f"now of {conversation} left {running} at {at} before the turn's end was on the disk")
            before, before_at = now, at
    law = laws["done-after-now"]
    for (conversation, turn), at in record.done.items():
        law.began += 1
        law.hit += 1
        now = record.now_before(conversation, at)
        if now is None:
            law.left["no now published before in the record"] += 1
            continue
        law.judged += 1
        law.compared += 1
        if now.get("turn") == turn or turn in (now.get("owed") or {}):
            law.broke.append(f"the end of {turn} was marked done at {at} while now still said it ran or was owed")

    # ---- What is shown ----------------------------------------------------------
    law = laws["shown-after-kept"]
    for shown in record.shown:
        event = shown.get("event")
        if not isinstance(event, dict):
            continue
        kind, conversation, at = event.get("event"), shown["conversation"], shown["at"]
        if kind == "turn_ended":
            law.began += 1
            law.hit += 1
            turn = event.get("turn")
            end = record.ends.get((conversation, turn))
            if end is None and record.holes.get(conversation):
                law.left["an end kept by a node that kept no record"] += 1
                continue
            law.judged += 1
            law.compared += 1
            if end is None or not (end[0] < at and record.on_disk_before(end[1], end[0], at)):
                law.broke.append(f"the end of {turn} was shown at {at} before it was on the disk")
                continue
            now = record.now_before(conversation, at)
            if now is not None and now.get("turn") == turn:
                law.broke.append(f"the end of {turn} was shown at {at} while now still said it ran")
        elif kind == "heard" and event.get("delivery"):
            law.began += 1
            law.hit += 1
            law.judged += 1
            law.compared += 1
            receipt = record.receipts.get((conversation, event["delivery"]))
            if receipt is None or receipt > at:
                law.broke.append(f"{event['delivery']} was shown as heard at {at} before its receipt was kept")

    # ---- Stops -------------------------------------------------------------------
    law = laws["stop-after-asked"]
    for send in record.sent:
        if send.get("method") != "turn/interrupt":
            continue
        law.began += 1
        law.hit += 1
        law.judged += 1
        law.compared += 1
        asked = record.stops.get(send.get("turn"))
        if asked is None or asked > send["at"]:
            law.broke.append(f"the host was asked to stop {send.get('turn')} at {send['at']} before who asked was in the records")

    controls(record, laws)
    return laws


def controls(record, laws):
    """The laws of controls: what goes to the host for one, what one withdrawn never does, and what the composer
    holds before one that failed ends."""
    conversation_of = {}
    for send in record.sent:
        handover = handover_of(send.get("client"))
        if handover and send.get("thread") and record.members.get(handover):
            conversation_of.setdefault(send["thread"], record.members[handover][0][0])

    def running_at(conversation, at):
        """The controls of `conversation` kept as running on the disk before `at` and not ended by then."""
        found = []
        for (talk, control), entries in record.control_rows.items():
            if talk != conversation:
                continue
            before = [entry for entry in entries if entry[0] < at]
            end = record.control_ends.get((talk, control))
            if before and before[-1][2] == "running" and not (end is not None and end[0] < at):
                running = before[-1]
                found.append((control, record.on_disk_before(running[1], running[0], at)))
        return found

    law, sent_for = laws["control-after-running"], collections.defaultdict(list)
    for send in record.sent:
        if send.get("method") not in CONTROL_METHODS:
            continue
        law.began += 1
        conversation = conversation_of.get(send.get("thread"))
        if conversation is None:
            law.left["a thread no words of the World's went to"] += 1
            continue
        law.hit += 1
        running = running_at(conversation, send["at"])
        if not running and record.holes.get(conversation):
            law.left["a node that kept no record may have kept it"] += 1
            continue
        law.judged += 1
        law.compared += 1
        if not running:
            law.broke.append(f"{send['method']} went to {conversation}'s host at {send['at']} with no control of it kept as running")
        elif len(running) > 1:
            law.broke.append(f"{send['method']} went to {conversation}'s host at {send['at']} with {len(running)} controls running")
        elif not running[0][1]:
            law.broke.append(f"{send['method']} went to {conversation}'s host at {send['at']} before {running[0][0]} was kept as running on the disk")
        for control, _ in running:
            sent_for[(conversation, control)].append(send["at"])

    withdrawn = laws["withdrawn-never-sent"]
    for key, end in record.control_ends.items():
        if end[2] != "cancelled":
            continue
        withdrawn.began += 1
        withdrawn.hit += 1
        withdrawn.judged += 1
        withdrawn.compared += 1
        if sent_for.get(key):
            withdrawn.broke.append(f"{key[1]} of {key[0]} ended withdrawn at {end[0]} though its host was asked at {sent_for[key]}")

    held = laws["held-before-failed"]
    for (conversation, control), (at, _, state, automatic) in record.control_ends.items():
        if state not in ("failed", "uncertain") or automatic:
            continue
        held.began += 1
        commits = record.composers.get(conversation, [])
        placed = [entry for entry in commits if entry[0] < at and "!" + control in (entry[1] or [])]
        if not placed:
            held.left["never had a place among the composer's words"] += 1
            continue
        held.hit += 1
        held.judged += 1
        held.compared += 1
        last = placed[-1]
        released = [entry for entry in commits if entry[0] > last[0] and "!" + control not in (entry[1] or [])]
        queue = last[1]
        after = [entry for entry in queue[queue.index("!" + control) + 1:] if not entry.startswith("!")]
        ran = any(entry[2] == "running" for entry in record.control_rows.get((conversation, control), []))
        if ran and (not released or released[0][0] > at):
            held.broke.append(f"{control} of {conversation} ended {state} at {at} before the composer let its place go")
        elif ran and after and not released[0][2]:
            held.broke.append(f"{control} of {conversation} was done and ended {state}; the words after it {after} were not held")
        elif not ran and after and released and released[0][2]:
            held.broke.append(f"{control} of {conversation} failed without being done and held the words after it {after}")


def main():
    arguments = [argument for argument in sys.argv[1:] if not argument.startswith("--")]
    if not arguments:
        print(__doc__)
        return 2
    rows = load(arguments[0])
    record = Record(rows)
    laws = check(record)
    kinds = collections.Counter(row["k"] for row in rows)
    holes = sum(len(found) for found in record.holes.values())
    if "--json" in sys.argv:
        print(json.dumps({"lines": len(rows), "kinds": kinds, "holes": holes, "torn": len(record.torn),
                          "laws": {name: law.numbers() for name, law in laws.items()}}))
    else:
        print(f"{len(rows)} things recorded: " + ", ".join(f"{count} {kind}" for kind, count in sorted(kinds.items())))
        if holes:
            print(f"{holes} times a node that kept no record worked on a conversation between two that did")
        for at, conversation, last, place in record.torn[:5]:
            print(f"TORN  the record of {conversation} skips from place {last} to {place} at {at} within one run of the node")
        for name, law in laws.items():
            left = "; ".join(f"{count} {why}" for why, count in law.left.items())
            print(f"{'BROKE' if law.broke else 'held ' if law.compared else 'none '} {name:20} began {law.began:5}  hit {law.hit:5}  "
                  f"judged {law.judged:5}  compared {law.compared:5}  broke {len(law.broke):3}" + (f"  left: {left}" if left else ""))
            show = law.broke if "--all" in sys.argv else law.broke[:5]
            for line in show:
                print("      " + line)
    return 1 if record.torn or any(law.broke for law in laws.values()) else 0


if __name__ == "__main__":
    sys.exit(main())
