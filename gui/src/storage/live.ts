// Subscribe before reading the directory. A change names one file. Gaps
// and reconnections are the only reasons to reread every page.

import type { Login } from "../world/accounts";
import { unwatch } from "../world/bridge";
import { observe } from "../world/delivery";

type Changed = { kind: "file"; key: string; version: number; deleted: boolean };
type Piece = Changed | { kind: "preferences"; version: number | null } | { kind: "reload" };

/** A page owns both the subscription and its outstanding open request. */
export function listen(login: Login, files: boolean, receive: (piece: Piece) => void, failed: (error: unknown) => void): () => void {
  let current = true;
  const opened = observe<Piece, number>("storage_watch", { hub: login.hubName, account: login.account, files }, (event) => {
    if (!current) return;
    if (event.kind === "interrupted") {
      if (!event.gap) failed(event.error);
    } else receive(event);
  });
  void opened.catch((error) => {
    if (current) failed(error);
  });
  return () => {
    current = false;
    void opened.then(unwatch).catch(() => {});
  };
}

/** Coalesce bursts without delaying a steady trickle indefinitely.
 *  Hold revisions received while a directory change is in progress. */
export class FileChanges {
  private pending = new Map<string, Changed>();
  private listing = false;
  private timer = 0;
  private off: () => void;
  private closed = false;
  private running = false;
  constructor(
    login: Login,
    failed: (error: unknown) => void,
    private readonly update: (batch: Changed[] | null) => Promise<void>,
    private readonly ready: () => boolean
  ) {
    this.off = listen(
      login,
      true,
      (event) => {
        if (event.kind === "file" && !this.listing && this.pending.size < 64) this.pending.set(event.key, event);
        else {
          this.pending.clear();
          this.listing = true;
        }
        this.resume();
      },
      failed
    );
  }

  reload() {
    this.pending.clear();
    this.listing = true;
    this.resume();
  }
  resume(): void {
    if (this.closed || this.running || this.timer || !this.ready() || (!this.listing && !this.pending.size)) return;
    this.timer = window.setTimeout(
      () => {
        this.timer = 0;
        if (!this.ready()) return;
        const updates = this.listing ? null : [...this.pending.values()];
        this.listing = false;
        this.pending.clear();
        this.running = true;
        void this.update(updates).finally(() => {
          this.running = false;
          this.resume();
        });
      },
      this.listing ? 0 : 90
    );
  }
  close() {
    this.closed = true;
    clearTimeout(this.timer);
    this.off();
    this.pending.clear();
  }
}
