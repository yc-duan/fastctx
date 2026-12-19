import type { BookAnswer, BookQuery, ChangeCursor } from "../world/book";
import { bookChanges, type RowsOf } from "./book";
import type { FileChange } from "./model";

export interface BookWindow {
  from: number;
  to: number;
  next: ChangeCursor | null;
  changes: FileChange[];
  outside: Set<string>;
  /** The source only has a historical copy or could not page its answer. */
  partial: boolean;
}

export type ReadWindow = (machine: string, previous: BookWindow | null, earlier: boolean, path?: string) => Promise<BookWindow>;

/** Use local calendar days across daylight-saving transitions. */
export function startOfSpan(now: number, days: number): number {
  const first = new Date(now);
  first.setDate(first.getDate() - days + 1);
  first.setHours(0, 0, 0, 0);
  return first.getTime();
}

interface Source {
  name: string;
  path?: string | undefined;
  read(query: BookQuery): Promise<BookAnswer>;
  rows?: RowsOf | undefined;
}

/** An earlier page continues a fixed time window. Refreshing replaces it,
 *  including any rows that ceased to be visible. Omitted page metadata
 *  means an old node answered with deeds rather than file changes. */
export async function readWindow(
  source: Source,
  from: number,
  now: number,
  previous: BookWindow | null,
  earlier: boolean,
  current: () => boolean = () => true,
): Promise<BookWindow> {
  const prior = previous?.from === from ? previous : null;
  const append = earlier && prior?.next ? prior : null;
  const to = append?.to ?? now + 60_000;
  const outside = new Set(append?.outside);
  const changes = new Map(append?.changes.map((change) => [change.id, change]));
  let before = append?.next;
  const size = append ? 2000 : Math.max(512, prior?.changes.length ?? 0);
  while (current()) {
    const answer = await source.read({
      ask: "deeds", from: new Date(from).toISOString(), to: new Date(to).toISOString(),
      limit: Math.min(2000, size), files: { ...(before ? { before } : {}), ...(source.path ? { path: source.path } : {}) },
    });
    if (answer.kind !== "deeds") throw new Error("The activity book did not return changes");
    if (before && !answer.files) {
      return { from, to, next: null, changes: [...changes.values()], outside, partial: true };
    }
    const named = source.name && answer.machine !== source.name ? { ...answer, machine: source.name } : answer;
    for (const change of bookChanges(named, from, source.rows)) {
      if (!source.path || change.path === source.path) changes.set(change.id, change);
    }
    for (const deed of answer.deeds) {
      if (!deed.held && deed.agent === "codex" && deed.session?.endsWith(`@${answer.machine}`)) outside.add(deed.session);
    }
    const next = answer.files?.next ?? null;
    if (next && before && next.at === before.at && next.number === before.number && next.path === before.path) {
      throw new Error("The activity book returned the same page twice");
    }
    if (!next || append || !prior || changes.size >= prior.changes.length) {
      return { from, to, next, changes: [...changes.values()], outside, partial: !!answer.files?.copied || (answer.more && !next) };
    }
    before = next;
  }
  throw new DOMException("The activity window changed", "AbortError");
}
