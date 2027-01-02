// Saved turns can outlive both the node and the Codex version that wrote them.
// Match the provider envelope, not an arbitrary mention of a large array.
import { escape } from "./prose";

interface Limit { maximum: number; received: number }

function outputLimit(reason: string): Limit | null {
  if (reason.length > 32 * 1024 || !reason.trimStart().startsWith("{")) return null;
  try {
    const envelope: { error?: { type?: unknown; message?: unknown; param?: unknown } } | null = JSON.parse(reason);
    const error = envelope?.error;
    if (error?.type !== "invalid_request_error" || typeof error.message !== "string") return null;
    const match = /^(?:Invalid response\.create payload: )?Invalid '(input\[\d+\]\.output)': array too long\. Expected an array with maximum length (\d+), but got an array with length (\d+) instead\.$/.exec(error.message);
    if (!match || (error.param != null && error.param !== match[1])) return null;
    const maximum = Number(match[2]), received = Number(match[3]);
    return maximum > 0 && received > maximum && received <= 0xffff_ffff ? { maximum, received } : null;
  } catch {
    return null;
  }
}

/** The most recent error need not be the one that introduced the bad
 *  result. Never offer to rewind the latest turn as if that would fix it. */
export function outputLimitNotice(reason: string, english: boolean): string | null {
  const limit = outputLimit(reason);
  if (!limit) return null;
  const maximum = limit.maximum.toLocaleString("en-US");
  const received = limit.received.toLocaleString("en-US");
  const title = english
    ? `The tool returned ${received} parts. The limit is ${maximum}.`
    : `工具输出 ${received} 项，最多 ${maximum} 项`;
  const help = english
    ? "Continuing may send the same result again. Edit the first affected prompt to ask for smaller batches, or start a new chat."
    : "直接重试可能仍会失败。请编辑第一次出错时的提问，让 Codex 分批输出，或新建对话。";
  return `<div class="turn-problem output-limit">
    <p class="turn-problem-said">${escape(title)}</p>
    <p class="turn-problem-why">${escape(help)}</p>
    <details><summary>${english ? "Original error" : "原始错误"}</summary><p>${escape(reason)}</p></details>
  </div>`;
}
