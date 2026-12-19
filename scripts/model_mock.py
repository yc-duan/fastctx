"""A stand-in for a model vendor, for drills that must send no request to one: an HTTP server on
127.0.0.1 that answers the Responses API as a streaming endpoint, the way Codex asks a model provider
whose `base_url` points at it.

What the "model" does is said in the latest user input, by markers:

    [[run: COMMAND]]   call the World's `run` tool with COMMAND, then answer once its output comes
    [[later: COMMAND]] the same, asking the World to wait only a second: the command goes on, and its
                       end comes back later as a notice of its own
    [[tell: TEXT]]     call the World's `message_user` with TEXT, then answer
    [[note: TEXT]]     call the World's `message_colleague` with TEXT and no one named, as a
                       colleague tells the agent that asked it, then answer
    [[calls: SERVER/TOOL ...]]  call each MCP tool named, one after another, then answer with what
                       each returned: `called: SERVER/TOOL=WHAT; ...`, an `mcp-zoo/...` answer where
                       the output holds one, else its first words
    [[history: SEED]]  send a large reproducible reply for the background transfer drill
    [[slow: SECONDS]]  wait that long before answering
    [[hang]]           never answer: the stream opens and nothing comes on it
    [[fail]]           answer with an HTTP 500

Without a marker it answers "ok". Every request is kept (`requests`) so a drill can see what a
session sent: the tools it was given, the inputs it carried; a long drill keeps only its last
`keep`. Words a drill marks `#wN` are counted however long it runs (`marked`): how many of the
user's messages in one request carry the mark, the most seen. A session given the same words twice
carries them twice in everything it asks afterwards.

    python scripts/model_mock.py [PORT]   runs one in the foreground, for trying it by hand
"""
import base64
import random
import collections
import json
import re
import sys
import threading
import time
import uuid
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

MARKER = re.compile(r"\[\[(run|later|slow|hang|fail|tell|note|calls|history)(?::\s*(.*?))?\]\]", re.S)
ZOO_ANSWER = re.compile(r"mcp-zoo/[\w.-]+/[\w-]+")
MARKED = re.compile(r"#w\d+\b")


class Quiet(ThreadingHTTPServer):
    """A server that says nothing when a client goes before its answer is written."""

    def handle_error(self, request, client_address):
        if not isinstance(sys.exc_info()[1], (ConnectionError, TimeoutError)):
            super().handle_error(request, client_address)


class Mock:
    def __init__(self, port=0, keep=None):
        self.requests = [] if keep is None else collections.deque(maxlen=keep)
        self.marked = {}
        self.lock = threading.Lock()
        mock = self

        class Handler(BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def log_message(self, *args):
                pass

            def do_GET(self):
                if self.path.rstrip("/").endswith("/models"):
                    body = json.dumps({"object": "list", "data": [{"id": "mock-model", "object": "model"}]}).encode()
                    self.send_response(200)
                    self.send_header("Content-Type", "application/json")
                    self.send_header("Content-Length", str(len(body)))
                    self.end_headers()
                    self.wfile.write(body)
                    return
                self.send_error(404)

            def do_POST(self):
                length = int(self.headers.get("Content-Length") or 0)
                raw = self.rfile.read(length) if length else b""
                try:
                    request = json.loads(raw or b"{}")
                except ValueError:
                    request = {}
                with mock.lock:
                    mock.requests.append({"path": self.path, "body": request, "at": time.time()})
                    for mark, times in marks(request.get("input") or []).items():
                        mock.marked[mark] = max(mock.marked.get(mark, 0), times)
                if not self.path.rstrip("/").endswith("/responses"):
                    self.send_error(404)
                    return
                mock.respond(self, request)

        self.server = Quiet(("127.0.0.1", port), Handler)
        self.server.daemon_threads = True
        self.port = self.server.server_address[1]
        self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)
        self.thread.start()

    @property
    def base_url(self):
        return f"http://127.0.0.1:{self.port}/v1"

    def close(self):
        self.server.shutdown()
        self.server.server_close()

    def respond(self, handler, request):
        items = request.get("input") or []
        raw = last_user_text(items)
        if "PLACEMENT_GOAL_CANARY" in raw and raw.startswith("{"):
            try:
                review = json.loads(raw)
            except ValueError:
                review = {}
            if review.get("objective") == "PLACEMENT_GOAL_CANARY":
                self.goal_evidence = (review.get("cause") == "blocked" and
                    "PLACEMENT_BLOCKED_CANARY" in str(review.get("blocked_claim")) and
                    bool(review.get("recorded_actions")) and not request.get("tools"))
                return stream(handler, [message(json.dumps({"result": "stand", "looked": "", "saw": "",
                                                           "reason": "PLACEMENT_REVIEW_CANARY"}))])
        text = last_user_text(items)
        found = MARKER.search(text or "")
        # Once the World's tool has answered, the turn's answer follows it;
        # MCP tools called in turn go on to the next, then say what came.
        if items and isinstance(items[-1], dict) and items[-1].get("type") == "function_call_output":
            if found and found.group(1) == "calls":
                return self.next_call(handler, request, (found.group(2) or "").split(), outputs_since_user(items))
            return stream(handler, [message("done")])
        if not found:
            return stream(handler, [message("ok")])
        kind, argument = found.group(1), (found.group(2) or "").strip()
        if kind == "calls":
            return self.next_call(handler, request, argument.split(), [])
        if kind == "fail":
            body = b'{"error":{"message":"the mock was told to fail"}}'
            handler.send_response(500)
            handler.send_header("Content-Type", "application/json")
            handler.send_header("Content-Length", str(len(body)))
            handler.end_headers()
            handler.wfile.write(body)
            return
        if kind == "hang":
            # Nothing comes on the stream: the session's own idle limit ends it.
            start(handler)
            time.sleep(600)
            return
        if kind == "history":
            source = random.Random(argument)
            return stream(handler, [message(base64.b64encode(source.randbytes(768 * 1024)).decode("ascii"))
                                    for _ in range(12)])
        if kind == "slow":
            time.sleep(float(argument or "5"))
            return stream(handler, [message("ok")])
        wanted = {"tell": "message_user", "note": "message_colleague"}.get(kind, "run")
        tool = world_tool(request.get("tools") or [], wanted)
        if tool is None:
            return stream(handler, [message(f"no {wanted} tool was offered")])
        namespace, name = tool
        arguments = ({"message": argument, "status": "info"} if kind == "tell"
                     else {"message": argument} if kind == "note"
                     else {"command": argument, "wait": 1 if kind == "later" else 600})
        call = {"type": "function_call", "call_id": f"call_{uuid.uuid4().hex[:12]}", "name": name,
                "arguments": json.dumps(arguments)}
        if namespace:
            call["namespace"] = namespace
        return stream(handler, [call])

    def next_call(self, handler, request, wanted, outputs):
        """The next of the MCP tools `wanted` (`SERVER/TOOL`), `outputs` those already answered; once
        all are, what each returned."""
        if len(outputs) >= len(wanted):
            said = "; ".join(f"{spec}={answered(output)}" for spec, output in zip(wanted, outputs))
            return stream(handler, [message(f"called: {said}")])
        server, _, name = wanted[len(outputs)].partition("/")
        tool = mcp_tool(request.get("tools") or [], server, name)
        if tool is None:
            offered = sorted(tool_names(request.get("tools") or []))
            return stream(handler, [message(f"no tool {server}/{name} was offered; offered: {', '.join(offered)}")])
        namespace, called = tool
        call = {"type": "function_call", "call_id": f"call_{uuid.uuid4().hex[:12]}", "name": called, "arguments": "{}"}
        if namespace:
            call["namespace"] = namespace
        return stream(handler, [call])


def outputs_since_user(items):
    """The tools' outputs after the latest of the user's messages, in order."""
    outputs = []
    for item in reversed(items):
        if not isinstance(item, dict):
            continue
        if item.get("role") == "user":
            break
        if item.get("type") == "function_call_output":
            outputs.append(item.get("output"))
    return list(reversed(outputs))


def answered(output):
    """What a tool's output said: the zoo's answer where it holds one, else its first words."""
    text = output if isinstance(output, str) else json.dumps(output, ensure_ascii=False)
    found = ZOO_ANSWER.search(text)
    return found.group(0) if found else " ".join(text.split())[:80]


def mcp_tool(tools, server, wanted):
    """The tool `wanted` of the MCP server `server` as this request offers it: its namespace, when it is
    in one, and its name. Names are read by their `__`-separated parts, as Codex joins them."""
    for tool in tools:
        if not isinstance(tool, dict):
            continue
        if tool.get("type") == "namespace":
            if server not in (tool.get("name") or "").split("__"):
                continue
            for inner in tool.get("tools") or []:
                name = inner.get("name") if isinstance(inner, dict) else None
                if name and name.split("__")[-1] == wanted:
                    return tool.get("name"), name
            continue
        name = tool.get("name") or (tool.get("function") or {}).get("name") or ""
        if name.split("__")[-2:] == [server, wanted]:
            return None, name
    return None


def tool_names(tools):
    """Every tool name a request offers, a namespace's as `NAMESPACE.NAME`."""
    for tool in tools:
        if not isinstance(tool, dict):
            continue
        if tool.get("type") == "namespace":
            for inner in tool.get("tools") or []:
                if isinstance(inner, dict):
                    yield f"{tool.get('name')}.{inner.get('name')}"
            continue
        yield tool.get("name") or (tool.get("function") or {}).get("name") or "?"


def marks(items):
    """How many of the user's messages among `items` carry each mark."""
    carried = collections.Counter()
    for item in items:
        if not isinstance(item, dict) or item.get("role") != "user":
            continue
        content = item.get("content")
        text = content if isinstance(content, str) else "\n".join(
            part.get("text", "") for part in content or [] if isinstance(part, dict))
        carried.update(set(MARKED.findall(text)))
    return carried


def last_user_text(items):
    for item in reversed(items):
        if not isinstance(item, dict) or item.get("role") != "user":
            continue
        content = item.get("content")
        if isinstance(content, str):
            return content
        parts = [part.get("text", "") for part in content or [] if isinstance(part, dict)]
        return "\n".join(parts)
    return ""


def world_tool(tools, wanted):
    """The World's tool `wanted` as this request offers it: its namespace, when it is in one, and its name."""
    for tool in tools:
        if not isinstance(tool, dict):
            continue
        if tool.get("type") == "namespace":
            for inner in tool.get("tools") or []:
                if isinstance(inner, dict) and inner.get("name") == wanted:
                    return tool.get("name"), wanted
            continue
        name = tool.get("name") or (tool.get("function") or {}).get("name") or ""
        if name == wanted or name.endswith("__" + wanted):
            return None, name
    return None


def message(text):
    return {"type": "message", "role": "assistant", "id": f"msg_{uuid.uuid4().hex[:12]}",
            "content": [{"type": "output_text", "text": text}]}


def start(handler):
    handler.send_response(200)
    handler.send_header("Content-Type", "text/event-stream")
    handler.send_header("Cache-Control", "no-cache")
    handler.send_header("Connection", "close")
    handler.end_headers()


def stream(handler, items):
    response = f"resp_{uuid.uuid4().hex[:12]}"
    events = [{"type": "response.created", "response": {"id": response}}]
    for item in items:
        events.append({"type": "response.output_item.added", "output_index": 0, "item": item})
        events.append({"type": "response.output_item.done", "output_index": 0, "item": item})
    events.append({"type": "response.completed", "response": {
        "id": response,
        "usage": {"input_tokens": 10, "input_tokens_details": {"cached_tokens": 0}, "output_tokens": 2,
                  "output_tokens_details": {"reasoning_tokens": 0}, "total_tokens": 12}}})
    start(handler)
    try:
        for event in events:
            handler.wfile.write(f"event: {event['type']}\ndata: {json.dumps(event)}\n\n".encode())
            handler.wfile.flush()
    except OSError:
        pass
    handler.close_connection = True


if __name__ == "__main__":
    mock = Mock(int(sys.argv[1]) if len(sys.argv) > 1 else 0)
    print(f"model mock at {mock.base_url}", flush=True)
    try:
        while True:
            time.sleep(3600)
    except KeyboardInterrupt:
        mock.close()
