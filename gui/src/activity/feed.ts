import { BOOK, followState } from "../world/topics";
import { QUIET_MS } from "../app/numbers";
import { readWindow, startOfSpan, type BookWindow } from "../files/book-pages";
import type { ActivityOptions, BookMachine } from "./page";
import type { FileChange } from "../files/model";

const PARALLEL = 4;

interface Source extends BookMachine {
  window: BookWindow | null;
  updated: number;
  requested: "refresh" | "earlier" | null;
  active: Promise<void> | null;
  error: string | null;
}

export interface Reading {
  changes: FileChange[];
  outside: Set<string>;
  loading: number;
  waiting: string[];
  incomplete: string[];
  failed: [string, string][];
  more: boolean;
}

/** The local book is independent of network reads. Each remote machine
 *  contributes as soon as it answers. Repeated changes during a read only
 *  request one more read of that machine. */
export class ActivityFeed {
  private readonly sources = new Map<string, Source>();
  private readonly stops: (() => void)[] = [];
  private from = 0;
  private account = "";
  private visible = true;
  private active = 0;
  private localStarted = false;
  private frame = 0;

  constructor(
    private readonly options: ActivityOptions,
    private readonly days: () => number,
    private readonly show: (reading: Reading, reset: boolean) => void,
  ) {}

  start(): void {
    this.sync();
    this.stops.push(
      followState(BOOK, async () => {
        this.sync();
        this.localStarted = true;
        for (const source of this.sources.values()) {
          if (source.written !== null) continue;
          if (source.active) await source.active;
          if (!this.visible || this.sources.get(source.name) !== source) continue;
          await this.read(source, false);
          if (source.error) throw new Error(source.error);
        }
      }, 4000),
      followState(null, () => this.check(), 30_000),
    );
    const books = this.options.books;
    if (books) {
      this.stops.push(books.follow((changed) => {
        this.sync();
        for (const name of changed) {
          const source = this.sources.get(name);
          if (source?.written && source.online) source.requested = "refresh";
        }
        this.advance();
      }));
    }
  }

  stop(): void {
    this.visible = false;
    this.sources.clear();
    if (this.frame) cancelAnimationFrame(this.frame);
    for (const stop of this.stops) stop();
  }

  private now(): number {
    return this.options.now?.() ?? Date.now();
  }

  sync(): void {
    if (!this.visible) return;
    const account = this.options.books?.reader() ?? "";
    const from = startOfSpan(this.now(), this.days());
    const reset = account !== this.account || from !== this.from;
    if (reset) {
      this.from = from;
      this.account = account;
      this.sources.clear();
    }
    const machines = this.options.machines();
    const present = new Set(machines.map((machine) => machine.name));
    let removed = false;
    for (const name of this.sources.keys()) {
      if (!present.has(name)) {
        this.sources.delete(name);
        removed = true;
      }
    }
    for (const machine of machines) {
      const old = this.sources.get(machine.name);
      if (old && old.written === machine.written && old.online === machine.online) continue;
      this.sources.set(machine.name, {
        ...machine, window: null, active: null, updated: 0, error: null,
        requested: machine.online ? "refresh" : null,
      });
    }
    if (reset || removed) this.publish(true);
    this.advance();
  }

  private check(): void {
    this.sync();
    const told = this.options.books?.told();
    const now = Date.now();
    for (const source of this.sources.values()) {
      if (source.written === null || !source.online || source.requested || source.active) continue;
      if (source.error || !told?.has(source.name) || now - source.updated >= QUIET_MS) source.requested = "refresh";
    }
    this.advance();
  }

  load(earlier: boolean): void {
    this.sync();
    for (const source of this.sources.values()) {
      if (source.active || source.requested) continue;
      if (earlier && source.window?.next) source.requested = "earlier";
      if (!earlier && (source.error || !source.online || source.window?.partial)) source.requested = "refresh";
    }
    this.advance();
  }

  private advance(): void {
    if (!this.visible) return;
    for (const source of this.sources.values()) {
      if (source.active || !source.requested) continue;
      if (source.written === null ? !this.localStarted : this.active >= PARALLEL) continue;
      void this.read(source, source.requested === "earlier");
    }
    if (!this.frame) this.frame = requestAnimationFrame(() => {
      this.frame = 0;
      this.publish(false);
    });
  }

  private read(source: Source, earlier: boolean): Promise<void> {
    source.requested = null;
    if (source.written !== null) this.active++;
    const current = () => this.sources.get(source.name) === source;
    source.active = readWindow({
      name: source.name,
      read: (query) => this.options.read(source.written, query),
      rows: this.options.rows,
    }, this.from, this.now(), source.window, earlier, current).then((window) => {
      if (!current()) return;
      source.window = window;
      source.error = null;
      source.updated = Date.now();
    }, (error: unknown) => {
      if (!current()) return;
      source.error = error instanceof Error ? error.message : String(error);
      if (!earlier) source.window = null;
    }).finally(() => {
      source.active = null;
      if (source.written !== null) this.active--;
      this.advance();
    });
    return source.active;
  }

  private publish(reset: boolean): void {
    const reading: Reading = {
      changes: [], outside: new Set(), loading: 0, waiting: [], incomplete: [], failed: [], more: false,
    };
    for (const source of this.sources.values()) {
      const busy = !!(source.active || source.requested);
      if (busy && (!source.window || !source.online)) reading.loading++;
      if (source.error) reading.failed.push([source.name, source.error]);
      else if (!source.online && !busy && !source.window) reading.waiting.push(source.name);
      const book = source.window;
      if (!book) continue;
      for (const change of book.changes) reading.changes.push(change);
      if (source.written === null) reading.outside = book.outside;
      if (book.partial) reading.incomplete.push(source.name);
      if (book.next && !busy) reading.more = true;
    }
    this.show(reading, reset);
  }
}
