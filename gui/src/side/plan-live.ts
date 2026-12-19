import { after, whyOf } from "../world/again";
import { bareName } from "../app/store";
import { planRead, watchPlan, type PlanAccount, type PlanPage, type PlanPiece } from "../world/plan";
import type { Address } from "../world/wire";
import { recordWatch, type ReportIssue } from "./record-watch";

/** Metadata can arrive before the first read, during a read, or after
 *  a newer edit. Keep one read in flight and track the greatest revision
 *  requested. A failed read must recover even if nobody edits again. */
export function followPlan(
  address: Address,
  account: PlanAccount | null,
  show: (page: PlanPage) => void,
  report?: ReportIssue,
  readPage: () => Promise<PlanPage> = () => planRead(address.resident, account, bareName(address.machine)),
): () => void {
  let alive = true;
  let received = -1;
  let wanted = 0;
  let reading = false;
  let failures = 0;
  let waiting: (() => void) | null = null;
  let streamError = "";
  let readError = "";
  const retry = () => {
    if (!alive) return;
    if (streamError) watch.retry();
    if (readError) read();
  };
  const status = () => {
    const detail = readError || streamError;
    report?.(detail ? { detail, retry } : null);
  };
  const read = () => {
    if (!alive || reading || received >= wanted) return;
    waiting?.();
    waiting = null;
    reading = true;
    void readPage().then((page) => {
      if (!alive) return;
      const version = page.metadata?.version ?? 0;
      if (version > received) {
        received = version;
        show(page);
      }
      if (received >= wanted) {
        failures = 0;
        readError = "";
        status();
      }
    }).catch((error: unknown) => {
      if (!alive) return;
      readError = whyOf(error);
      status();
    }).finally(() => {
      reading = false;
      if (!alive || received >= wanted) return;
      waiting = after(++failures + (readError ? 1 : 0), read, address.machine);
    });
  };
  const trouble = (why: string) => {
    streamError = why;
    status();
  };
  const watch = recordWatch<PlanPiece>((take) => watchPlan(address.resident, take, account), (piece) => {
    if (piece.kind === "interrupted") {
      trouble(piece.error);
      return;
    }
    streamError = "";
    wanted = Math.max(wanted, piece.metadata?.version ?? 0);
    status();
    read();
  }, trouble);
  read();
  return () => {
    alive = false;
    waiting?.();
    watch.stop();
  };
}
