//! Every cursor belongs to one authorized directory. Opening an article,
//! searching its quotes and exporting it all use the same checked pages.
import type { Ask, Collection, Entry, Reader } from "../world/memories";
import { reason, type Words } from "./shared";

function contains(entry: Entry, words: string[]): boolean {
  const text = [entry.title, entry.description, entry.section, ...entry.terms, entry.text,
    ...entry.evidence.map((e) => e.quote)].join("\n").toLowerCase();
  return words.every((word) => text.includes(word));
}

interface Search {
  words: string[];
  matches: Set<number>;
  remaining: Entry[];
  bytes: number;
  checked: number;
  stage: "scanning" | "offer" | "done" | "error";
  message: string;
}

export class Articles {
  selected: number | null = null;
  article: Entry | null = null;
  error = "";
  proof = false;
  reading = false;
  search: Search | null = null;
  private next = 0;
  private request = 0;
  private readonly t: Words;

  constructor(readonly book: Collection, private readonly reader: Reader, private readonly ask: Ask,
    private readonly current: () => boolean, private readonly changed: () => void, t: Words) {
    this.t = t;
  }

  private async page(heads: Entry[]): Promise<Entry[]> {
    const { version, key } = this.book;
    if (!this.current() || version == null || !heads.length) throw new Error("Collection changed");
    const ids = heads.slice(0, 64).map((e) => e.id);
    const response = await this.ask(this.reader, { action: "page", key, version, ids });
    if (!this.current() || response.kind !== "collection" || response.collection.key !== key
      || response.collection.version !== version) throw new Error("Collection changed");
    const { entries } = response.collection;
    if (!entries.length || entries.length > ids.length || entries.some((e, i) => e.id !== ids[i] || e.reference)) {
      throw new Error(this.t("这一页内容不完整，请重试。", "This page was incomplete. Try again."));
    }
    return entries;
  }

  // A long article can occupy a whole page. Consume only the returned
  // prefix, even when the next request is for the same directory.
  private async *pages(entries: Entry[], active: () => boolean): AsyncGenerator<Entry[]> {
    for (let index = 0; index < entries.length && active();) {
      const batch = entries.slice(index, index + 64);
      const page = batch.every((e) => !e.reference) ? batch : await this.page(batch);
      if (!active() || !this.current()) return;
      index += page.length;
      yield page;
    }
  }

  async *export(): AsyncGenerator<string> {
    const { key, version, project, entries } = this.book;
    if (!this.current()) throw new Error("Collection changed");
    yield JSON.stringify({ key, version, project }).slice(0, -1) + ',\n"entries": [\n';
    let count = 0;
    for await (const part of this.pages(entries, this.current)) {
      const prefix = count ? ",\n" : "";
      count += part.length;
      yield prefix + part.map((e) => JSON.stringify(e, null, 2)).join(",\n");
    }
    if (!this.current() || count !== entries.length) throw new Error("Collection changed");
    yield "\n]}\n";
    if (!this.current()) throw new Error("Collection changed");
  }

  restore(previous: Articles): void {
    const { selected, article, reading, proof } = previous;
    if (!selected || (!reading && !proof) || this.book.key !== previous.book.key) return;
    const head = this.book.entries.find((e) => e.id === selected);
    if (!head) return;
    const digest = previous.book.entries.find((e) => e.id === selected)?.reference?.digest;
    if (article && digest && head.reference?.digest === digest) {
      this.article = article;
      this.selected = selected;
      this.proof = proof;
      this.reading = reading;
    } else {
      // A second device may have corrected the open article. Keep the
      // reader on that topic, but never show text from the old revision.
      this.selected = selected;
      this.proof = !head.pinned && proof;
      this.reading = reading || head.pinned;
      void this.open(head, "restore");
    }
  }

  dispose(): void {
    window.clearTimeout(this.next);
    this.request++;
    this.search = null;
    this.article = null;
  }

  returnTo(head: Entry): Promise<Entry | undefined> {
    this.selected = head.id;
    this.reading = true;
    this.proof = true;
    return this.open(head, "restore");
  }

  release(): void {
    this.request++;
    this.selected = null;
    this.article = null;
    this.reading = this.proof = false;
    this.error = "";
  }

  async open(head: Entry, action: "read" | "proof" | "edit" | "restore"): Promise<Entry | undefined> {
    const request = ++this.request;
    const same = this.selected === head.id;
    if (!same) {
      this.article = null;
      this.selected = head.id;
      this.reading = this.proof = false;
    }
    if (!head.reference) this.article = head;
    if (action === "read") this.reading = true;
    if (action === "proof") this.proof = !this.proof || !!this.error;
    this.error = "";
    this.changed();
    if (!this.reading && !this.proof && action !== "edit") return;
    if (!this.article) {
      try {
        const [entry] = await this.page([head]);
        if (request !== this.request || !this.current()) return;
        this.article = entry!;
        const search = this.search;
        if (search && contains(this.article, search.words)) search.matches.add(head.id);
      } catch (error) {
        if (request !== this.request || !this.current()) return;
        this.error = reason(error, this.t);
      }
      this.changed();
    }
    return this.article ?? undefined;
  }

  filter(text: string, known?: number[]): void {
    window.clearTimeout(this.next);
    const words = text.trim().toLowerCase().split(/\s+/).filter(Boolean);
    if (!words.length) {
      this.search = null;
      this.changed();
      return;
    }
    if (known) {
      this.search = { words, matches: new Set(known), remaining: [], bytes: 0, checked: 0, stage: "done", message: "" };
      this.changed();
      return;
    }
    const matches = new Set<number>();
    const remaining: Entry[] = [];
    let bytes = 0;
    for (const e of this.book.entries) {
      const opened = this.selected === e.id ? this.article : null;
      if (contains(e, words) || (opened && contains(opened, words))) matches.add(e.id);
      else if (e.reference) {
        bytes += e.reference.bytes;
        remaining.push(e);
      }
    }
    const stage = !remaining.length ? "done" : bytes > 384 * 1024 ? "offer" : "scanning";
    this.search = { words, matches, remaining, bytes, checked: 0, stage, message: "" };
    this.changed();
    if (stage === "scanning") this.next = window.setTimeout(() => void this.scan(), 300);
  }

  async scan(): Promise<void> {
    const query = this.search;
    if (!query || !this.current()) return;
    const active = () => this.current() && this.search === query && query.stage === "scanning";
    query.stage = "scanning";
    this.changed();
    let last = performance.now();
    try {
      for await (const batch of this.pages(query.remaining.slice(query.checked), active)) {
        if (!active()) return;
        for (const e of batch) if (contains(e, query.words)) query.matches.add(e.id);
        query.checked += batch.length;
        if (performance.now() - last > 160) { last = performance.now(); this.changed(); }
      }
      if (!active()) return;
      query.stage = "done";
    } catch (error) {
      if (!active()) return;
      query.stage = "error";
      query.message = reason(error, this.t);
    }
    this.changed();
  }
}
