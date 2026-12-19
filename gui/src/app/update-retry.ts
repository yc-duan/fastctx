import type { UpdateState } from "../world/updates";

const HOUR = 3_600_000;
const DAY = 24 * HOUR;

export function failureOf(state: UpdateState, version: string): UpdateState["failed"] {
  const failed = state.failed;
  return failed?.version === version && failed.target === state.app?.target ? failed : undefined;
}

export function retryable(state: UpdateState, version: string): boolean {
  const failure = failureOf(state, version);
  return !!failure && !["no_package", "not_newer", "withdrawn"].includes(failure.reason?.kind ?? "");
}

/** A node deadline belongs to one release and target. An old deadline
 *  cannot be reused after the attempt that consumed it. */
export class Retry {
  private version = "";
  private last = 0;
  private count = 0;

  due(state: UpdateState, version: string, failedHere: number | undefined): boolean {
    const now = Date.now();
    if (this.version !== version) {
      this.version = version;
      this.last = failedHere ?? now;
      this.count = 0;
    }
    if (failureOf(state, version)) {
      if (!retryable(state, version)) return false;
      const at = state.retry_at && Date.parse(state.retry_at);
      if (at && (!this.count || at > this.last) && (!failedHere || at >= failedHere)) {
        return at <= now;
      }
    }
    return now >= Math.max(this.last, failedHere ?? 0) + Math.min(HOUR * 2 ** this.count, DAY);
  }

  attempted(): void {
    this.last = Date.now();
    this.count++;
  }
}
