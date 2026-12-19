"""A stand-in for Anthropic's Messages API, for drills where a Claude Code session calls MCP tools.

`[[calls: SERVER/TOOL ...]]` in the user's words calls each tool named, `mcp__SERVER__TOOL` as Claude
Code names it, one after another, then answers with what each returned: `called: SERVER/TOOL=WHAT;
...`, an `mcp-zoo/...` answer where the result holds one, else its first words. Claude Code offers an
MCP server's tools deferred, by name in the conversation's words alone. Separate servers can
appear on different model requests. Ask `ToolSearch` for the names still missing when each
tool is needed, or search by the tool's own name if no full name is available. Without the marker it answers "ok". Answers stream as `peak.Model`'s do,
on a port of its own (`serve`).
"""
import json
import re
import threading

from peak import STARTED, Model, Server, texts

CALLS = re.compile(r"\[\[calls:\s*(.*?)\]\]", re.S)
ZOO_ANSWER = re.compile(r"mcp-zoo/[\w.-]+/[\w-]+")
TOOL_NAME = re.compile(r"mcp__[\w.-]+?__[\w.-]+")
SEARCH = "toolu_search_"


def answered(result):
    """What a tool's result said: the zoo's answer where it holds one, else its first words."""
    content = result.get("content")
    text = content if isinstance(content, str) else json.dumps(content, ensure_ascii=False)
    found = ZOO_ANSWER.search(text)
    return found.group(0) if found else " ".join(text.split())[:80]


class Messages(Model):
    def answer(self, request, number):
        messages = request.get("messages", [])
        wanted = []
        for message in reversed(messages):
            if message.get("role") != "user":
                continue
            found = [match for match in map(CALLS.search, texts(message.get("content"))) if match]
            if found:
                wanted = found[-1].group(1).split()
                break
        tools = request.get("tools") or []
        if not wanted or not tools:
            return [{"type": "text", "text": "ok"}]
        blocks = [block for message in messages if isinstance(message.get("content"), list)
                  for block in message["content"] if isinstance(block, dict) and block.get("type") == "tool_result"]
        results = [block for block in blocks if str(block.get("tool_use_id", "")).startswith("toolu_mcp_")]
        if len(results) >= len(wanted):
            said = "; ".join(f"{spec}={answered(result)}" for spec, result in zip(wanted, results))
            return [{"type": "text", "text": f"called: {said}"}]
        server, _, tool = wanted[len(results)].partition("/")
        name = next((offered.get("name") for offered in tools
                     if (offered.get("name") or "").split("__")[-2:] == [server, tool]), None)
        searching = next((offered.get("name") for offered in tools if offered.get("name") == "ToolSearch"), None)
        if name is None and searching:
            # Deferred tools may arrive between calls. Never repeat a search
            # for the same set, or treat a name in prose as a callable tool.
            searched = {block["input"].get("query") for message in messages
                        for block in (message.get("content") or []) if isinstance(block, dict)
                        and block.get("type") == "tool_use" and str(block.get("id", "")).startswith(SEARCH)}
            pairs = {tuple(spec.partition("/")[::2]) for spec in wanted[len(results):]}
            words = texts(request.get("system")) + [text for message in messages for text in texts(message.get("content"))]
            available = {offered.get("name") for offered in tools}
            named = sorted({found for text in words for found in TOOL_NAME.findall(text)
                            if found not in available and tuple(found.split("__")[-2:]) in pairs})
            query = "select:" + ",".join(named) if named else tool
            if query not in searched and len(searched) <= len(wanted):
                return [{"type": "tool_use", "id": f"{SEARCH}{STARTED}_{number}", "name": searching,
                         "input": {"query": query, "max_results": 50}}]
        if name is None:
            offered = ", ".join(sorted(offered.get("name") or "?" for offered in tools))
            return [{"type": "text", "text": f"no tool {server}/{tool} was offered; offered: {offered}"}]
        return [{"type": "tool_use", "id": f"toolu_mcp_{STARTED}_{number}", "name": name, "input": {}}]


def serve():
    """A stand-in listening on a port of its own, answering in threads of its own."""
    server = Server(("127.0.0.1", 0), Messages)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server
