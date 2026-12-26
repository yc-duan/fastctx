// A running group starts on its most recent batch. Once a reader stops
// following, new steps may extend the batch, but cannot slide its first
// row out from under the reader or grow the DOM without bound.
const BATCH = 60;

export type StepRequest = "earlier" | "later" | { index: number };

export class StepWindow {
  private first = 0;
  private key: string | undefined;
  private width = BATCH;
  private end = 0;
  later = 0;

  /** A closed group will next open from the latest batch, even if it
   * received new rows while its body was not being drawn. */
  follow(): void {
    this.key = undefined;
  }

  range(rows: readonly { key: string }[], following: boolean, request?: StepRequest): [number, number] {
    const count = rows.length;
    let first = this.first;
    if (typeof request === "object" && (request.index < first || request.index >= this.end)) {
      this.width = BATCH;
      first = Math.max(0, Math.min(count - BATCH, request.index - BATCH / 2));
    } else if (!this.key || (following && !request)) {
      first = Math.max(0, count - this.width);
    } else {
      if (rows[first]?.key !== this.key) {
        const now = rows.findIndex((row) => row.key === this.key);
        first = now < 0 ? Math.min(first, Math.max(0, count - this.width)) : now;
      }
      if (request === "earlier") {
        const add = Math.min(first, BATCH);
        first -= add;
        this.width += add;
      } else if (request === "later") {
        this.width += Math.min(this.later, BATCH);
      }
    }
    this.key = rows[first]?.key;
    this.first = first;
    this.end = Math.min(count, first + this.width + BATCH);
    this.later = count - this.end;
    return [first, this.end];
  }
}
