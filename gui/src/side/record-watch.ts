import { after, whyOf } from "../world/again";
import { unwatch } from "../world/bridge";

export interface RecordIssue {
  detail: string;
  retry(): void;
}

export type ReportIssue = (issue: RecordIssue | null) => void;

/** The shell reconnects an open stream. Only a failure to create the
 *  stream itself needs a new id from the page. */
export function recordWatch<T>(
  open: (take: (piece: T) => void) => Promise<number>,
  take: (piece: T) => void,
  failed: (why: string) => void,
): { stop(): void; retry(): void } {
  let alive = true;
  let epoch = 0;
  let id: number | null = null;
  let waiting: (() => void) | null = null;
  let failures = 0;
  const close = () => {
    epoch++;
    waiting?.();
    waiting = null;
    if (id !== null) void unwatch(id);
    id = null;
  };
  const start = () => {
    if (!alive) return;
    close();
    const mine = epoch;
    void open((piece) => {
      if (mine === epoch) take(piece);
    }).then((fresh) => {
      if (mine !== epoch) {
        void unwatch(fresh);
        return;
      }
      id = fresh;
      failures = 0;
    }, (error: unknown) => {
      if (mine !== epoch) return;
      waiting = after(++failures + 1, start);
      failed(whyOf(error));
    });
  };
  start();
  return { retry: start, stop: () => { alive = false; close(); } };
}
