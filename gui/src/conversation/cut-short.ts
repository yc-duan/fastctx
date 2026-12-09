// An event too large for a page comes cut short
// (`fastctx-node/src/timeline/preview.rs`): its long texts end early with a
// mark, its lists keep their first entries. A text reads as its beginning.
// The rows of a change do not: the first of them are not the change, and a
// page drawing them would show a part of a diff as the whole of it. Rows
// that are not all of their change are taken out here, so that the change
// is read from where its rows are kept, or from the event once it is opened
// whole.

import type { SessionEvent, Tool } from "../world/events";
import type { WriteFact } from "../world/run-facts";

/** What ends a text that was cut. */
export const CUT = "…";

/** The largest event a row reads whole by itself as its reader opens it; a
 *  larger one waits to be asked for. A page of the timeline is as large. */
export const WHOLE_UNASKED = 1024 * 1024;

/** The largest event read whole at all (`src-tauri/src/replica_reads.rs`). */
export const WHOLE_MOST = 8 * 1024 * 1024;

/** How many characters a text cut short keeps, and how many entries a list
 *  (`preview.rs`, the steps it tries). */
const TEXT_KEPT = [8192, 2048, 512, 256];
const ENTRIES_KEPT = [256, 64, 16, 4];

const cutText = (text: string): boolean => text.endsWith(CUT) && TEXT_KEPT.includes([...text].length - 1);

/** Whether the rows a write carries are all of its change: every line it
 *  says it added and removed is among them, and none is cut. */
function wholeRows(write: WriteFact): boolean {
  const lines = write.diff?.lines;
  if (!lines) return true;
  if (write.added === null || write.removed === null) return false;
  let added = 0;
  let removed = 0;
  for (const line of lines) {
    if (line.kind === "added") added += 1;
    else if (line.kind === "removed") removed += 1;
    if (cutText(line.text)) return false;
  }
  return added === write.added && removed === write.removed;
}

const plain = (writes: readonly WriteFact[]): WriteFact[] | null => {
  if (writes.every(wholeRows)) return null;
  return writes.map((write) => {
    if (!write.diff || wholeRows(write)) return write;
    const { lines: _cut, ...diff } = write.diff;
    return { ...write, diff };
  });
};

/** `event`, held cut short, without the rows that are not all of their
 *  change. */
export function withoutCutRows(event: SessionEvent): SessionEvent {
  if ((event.event === "began" || event.event === "updated" || event.event === "finished") && event.item.kind === "tool" && event.item.run) {
    const writes = plain(event.item.run.writes);
    return writes ? { ...event, item: { ...event.item, run: { ...event.item.run, writes } } } : event;
  }
  if (event.event === "changed" && event.change.kind === "run_facts_updated") {
    const writes = plain(event.change.update.writes);
    return writes ? { ...event, change: { ...event.change, update: { ...event.change.update, writes } } } : event;
  }
  return event;
}

/** Whether `diff`, of an event held cut short, ends where it was cut. */
export function cutDiff(diff: string): boolean {
  return cutText(diff);
}

/** Whether the lists of what a run did may have lost entries, its event
 *  held cut short: a list that was cut is left with exactly so many. */
export function mayLackEntries(tool: Tool): boolean {
  const cut = (list: readonly unknown[] | undefined): boolean => !!list && ENTRIES_KEPT.includes(list.length);
  return cut(tool.run?.writes) || cut(tool.run?.steps);
}
