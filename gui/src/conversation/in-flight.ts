import type { Entry } from "./model";

/** Preserve the insertion point of a local send across a fresh read. Use
 * shared entry keys, since the sender and the host have different clocks.
 * Once the delivery is recorded, its timeline position wins. */
export function restoreInFlight(previous: readonly Entry[], current: Entry[]): Entry[] {
  const pending = (e: Entry) => e.kind === "heard" && e.intoTurn && e.sending;
  if (!current.some(pending)) return current;
  const positions = new Map<string, number>();
  const retained: Entry[] = [];
  const outgoing = new Map<string, Entry>();
  for (const entry of current) {
    if (pending(entry)) outgoing.set(entry.key, entry);
    else positions.set(entry.key, retained.push(entry));
  }
  const ordered: Entry[] = [];
  let copied = 0;
  let boundary = 0;
  for (const entry of previous) {
    const sent = outgoing.get(entry.key);
    if (sent) {
      while (copied < boundary) ordered.push(retained[copied++]!);
      ordered.push(sent);
      outgoing.delete(entry.key);
    } else {
      boundary = Math.max(boundary, positions.get(entry.key) ?? 0);
    }
  }
  return ordered.concat(retained.slice(copied), [...outgoing.values()]);
}
