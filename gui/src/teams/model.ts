// Stable ordering within each activity group leaves the caller's recency
// or start-time order intact. Counts and results share the same search.
export const states = ["waiting", "working", "issue", "queued", "quiet", "offline"] as const;
export type TeamState = (typeof states)[number];
export type Facet = TeamState | "all";

export interface TeamModel<T> {
  key(item: T): string;
  state(item: T): TeamState;
  terms(item: T): string;
}

export interface Matches<T> {
  rows: T[];
  counts: Record<Facet, number>;
}

export function matches<T>(items: readonly T[], model: TeamModel<T>, query: string, facet: Facet): Matches<T> {
  const tokens = query.toLowerCase().trim().split(/\s+/).filter(Boolean);
  const groups: Record<TeamState, T[]> = { waiting: [], working: [], issue: [], queued: [], quiet: [], offline: [] };
  const counts = { all: 0, waiting: 0, working: 0, issue: 0, queued: 0, quiet: 0, offline: 0 };
  for (const item of items) {
    if (tokens.length) {
      const text = model.terms(item).toLowerCase();
      if (!tokens.every((part) => text.includes(part))) continue;
    }
    const state = model.state(item);
    counts.all++;
    counts[state]++;
    if (facet === "all" || state === facet) groups[state].push(item);
  }
  return { rows: states.flatMap((state) => groups[state]), counts };
}

/** A live update keeps the first row under the reader, even when earlier
 *  tasks finish or new ones arrive. At the top, follow the latest work. */
export function anchored<T>(before: T[], after: T[], key: (r: T) => string, top: number, step: number): number {
  if (!after.length) return 0;
  if (top < step) return Math.max(0, top);
  const first = Math.floor(top / step);
  if (before[first] === undefined) return top;
  if (after[first] !== undefined && key(after[first]) === key(before[first])) return top;
  // If the first visible task finishes and goes to a different group, stay
  // with its neighbours rather than following that one task across the list.
  const anchors = new Map<string, number>();
  for (let i = first; i < Math.min(first + 3, before.length); i++) anchors.set(key(before[i]), i);
  const shifts: number[] = [];
  for (let i = 0; i < after.length && shifts.length < anchors.size; i++) {
    const was = anchors.get(key(after[i]));
    if (was !== undefined) shifts.push(i - was);
  }
  if (!shifts.length) return top;
  shifts.sort((a, b) => a - b);
  const offset = shifts.length === 2 && Math.abs(shifts[1]) < Math.abs(shifts[0]) ? shifts[1] : shifts[(shifts.length - 1) >> 1];
  return Math.max(0, top + offset * step);
}

export function windowOf(count: number, top: number, height: number, step: number) {
  const overscan = 6;
  const begin = Math.min(Math.max(0, Math.floor(top / step)), Math.max(0, count - 1));
  return {
    first: Math.max(0, begin - overscan),
    end: Math.min(count, begin + Math.ceil(height / step) + 1 + overscan),
  };
}

export function revealAt(at: number, top: number, height: number, step: number): number {
  const start = at * step;
  if (start >= top && start + step <= top + height) return top;
  return Math.max(0, start - Math.max(0, (height - step) / 2));
}
