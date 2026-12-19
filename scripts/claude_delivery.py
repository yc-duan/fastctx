"""Compare user input with what the offline Messages stand-in actually received."""
import re

import peak


def _texts(content):
    if isinstance(content, str):
        yield content
    elif isinstance(content, list):
        for block in content:
            if not isinstance(block, dict):
                continue
            if block.get("type") == "text":
                yield block.get("text", "")
            elif block.get("type") == "tool_result":
                yield from _texts(block.get("content"))


def user_words(request):
    """Main model requests only. A mid-turn user prompt can arrive beside a
    tool result or in a system message. A plugin note quoting it is not a delivery.
    """
    if not request.get("stream") or not peak.tool(request.get("tools"), "run"):
        return
    for message in request.get("messages", []):
        if message.get("role") not in ("user", "system"):
            continue
        for text in _texts(message.get("content")):
            # Each reminder is attributed separately even in a folded tool result.
            for part in re.split(r"</?system-reminder>", text):
                if "plugin, not from the user:" in part:
                    continue
                if message["role"] == "user" or "The user sent a new message while you were working:" in part:
                    yield part
