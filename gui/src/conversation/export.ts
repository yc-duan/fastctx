// A conversation as Markdown, to keep or hand on: who said what in the
// order it was said, what the agent did as one line each, its plans and
// steps, and what its own agents that went on in the background handed
// back. Thinking is left out; tool output is left to the conversation. All
// of it, however long: what the page does not hold is read a part at a
// time and let go once written. The initial end stays fixed; each event is
// its version at reading time. A rebuilt history restarts the export.

import type { Words } from "../words";
import type { Conversation } from "./conversation";
import { toldSaid } from "./agents";
import { headline } from "./tool";
import { ExportAnswers } from "./last-words";

export interface ExportNames {
  title: string;
  /** "Codex", the agent by its name. */
  agent: string;
  you: string;
  plan: string;
  waiting: string;
}

/** A file's name for a conversation's Markdown: its title, the text's first
 *  line, without what a file's name may not hold. */
export function markdownFileName(markdown: string): string {
  const end = markdown.indexOf("\n");
  const title = (end < 0 ? markdown : markdown.slice(0, end)).replace(/^#\s*/, "");
  const name = title
    .replace(/[\\/:*?"<>|\u0000-\u001f]/g, " ")
    .replace(/\s+/g, " ")
    .trim()
    .replace(/^\.+|\.+$/g, "")
    .slice(0, 80)
    .trim();
  return `${name || "conversation"}.md`;
}

/** Page-sized Markdown parts. Null resets the destination after a rebuild. */
export async function* markdownOf(conversation: Conversation, words: Words, names: ExportNames): AsyncGenerator<string | null> {
  for (let attempt = 0; attempt < 3; attempt++) {
    const answers = new ExportAnswers();
    let speaker = "";
    let list = false;
    let restart = false;
    const out = [`# ${names.title}`];
    const block = (text: string) => {
      list = false;
      out.push("\n\n", text);
    };
    const turnTo = (who: string) => {
      if (who !== speaker) block(`## ${who}`);
      speaker = who;
    };
    for await (const reading of conversation.everything()) {
      if ("restart" in reading) {
        restart = true;
        break;
      }
      if ("previewBytes" in reading) {
        block(words.english
          ? `> Only the preview is available for this event (${reading.previewBytes} bytes).`
          : `> 此条内容共 ${reading.previewBytes} 字节，仅包含可用的预览。`);
      } else {
        for (const entry of reading) {
          if (!answers.include(entry)) continue;
          switch (entry.kind) {
            case "heard":
              turnTo(
                !entry.from || entry.from.kind === "user"
                  ? names.you
                  : entry.from.kind === "world"
                    ? words.world
                    : entry.from.kind === "page"
                      ? words.aPage(entry.from.page.page)
                      : `${entry.from.address.resident} (${entry.from.address.machine})`,
              );
              block(entry.text);
              break;
            case "prose":
              if (entry.prose === "thinking" || !entry.text.trim()) break;
              turnTo(names.agent);
              block(entry.prose === "plan" ? `**${names.plan}**\n\n${entry.text}` : entry.text);
              break;
            case "tool": {
              if (speaker !== names.agent) turnTo(names.agent);
              const line = headline(entry.tool, entry.ended, words);
              out.push((list ? "\n" : "\n\n") + `- ${line.action}${line.object ? ` \`${line.object.replace(/`/g, "'")}\`` : ""}`);
              list = true;
              break;
            }
            case "steps":
              turnTo(names.agent);
              block(entry.steps.map((step) => `- [${step.status === "done" ? "x" : " "}] ${step.text}`).join("\n"));
              break;
            case "ask":
              turnTo(names.agent);
              block(`> ${names.waiting}: ${entry.request}`);
              break;
            case "agent-told": {
              const said = toldSaid(entry.end, entry.end.task ?? conversation.agent(entry.agent)?.label() ?? null, words);
              const handed = entry.end.answer ?? entry.end.reason;
              block([`> ${said}`, ...(handed ? [">", ...handed.split("\n").map((row) => `> ${row}`.trimEnd())] : [])].join("\n"));
              break;
            }
            default:
              break;
          }
        }
      }
      if (out.length) {
        yield out.join("");
        out.length = 0;
      }
    }
    if (!restart) {
      yield `${out.join("")}\n`;
      return;
    }
    yield null;
    await new Promise((resolve) => setTimeout(resolve, 150 * (attempt + 1)));
  }
  throw new Error(words.english ? "Conversation history is updating. Try exporting again shortly." : "对话记录正在更新，请稍后重新导出。");
}
