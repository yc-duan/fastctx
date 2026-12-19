import type { Block } from "../../conversation/model";
import type { Brief, Publication } from "../../world/background";

export interface BriefBlock {
  kind: "brief";
  key: "plan-brief";
  stamp: number;
  time: number;
  brief: Brief;
}

/** The only copy lives in the view. Saving a plan must never add a message
 * to the conversation, change event offsets, or revive work on a later turn. */
export function withBrief(source: Block[], item: Publication | null): Block[] {
  if (!item?.brief || !source.length) return source;
  const time = Date.parse(item.at);
  if (!Number.isFinite(time)) return source;
  let end = source.length;
  let turn: string | null = null;
  let found = false;
  for (let i = source.length - 1; i >= 0; --i) {
    const block = source[i]!;
    if (block.kind === "gap") {
      // The relevant turn may be outside the loaded window.
      if (!found && (end < source.length || block.later)) return source;
      break;
    }
    if (block.kind !== "heard" || block.notice || block.sending?.state === "failed") continue;
    if (block.time !== undefined && block.time > time && !block.intoTurn) {
      end = i;
      continue;
    }
    found = true;
    turn = block.turn;
    break;
  }
  if (end === 0 || (!found && end < source.length)) return source;
  let index = end;
  while (index > 0) {
    const row = source[index - 1]!;
    if (row.kind === "ended" || (row.kind === "heard" && row.sending && row.intoTurn)) {
      --index;
      continue;
    }
    if (turn && "turn" in row && row.turn && row.turn !== turn) break;
    // Folding happens before placement. Never split a run of commands
    // and thoughts, even across adjacent pages of the same turn.
    if (row.kind === "activity-group") {
      --index;
      while (index > 0) {
        const before = source[index - 1]!;
        if (before.kind !== "activity-group" || before.turn !== row.turn) break;
        --index;
      }
    } else if (
      row.kind === "say" || row.kind === "command" ||
      (row.kind === "ask" && row.state.state === "waiting") ||
      (row.kind === "prose" && row.prose === "message")
    ) {
      // Finishing a paragraph is not a new block. Leave the card where
      // it stood while those words were streaming.
      --index;
    }
    break;
  }
  const block: BriefBlock = { kind: "brief", key: "plan-brief", stamp: item.version, brief: item.brief, time };
  const out = source.slice();
  out.splice(index, 0, block);
  return out;
}
