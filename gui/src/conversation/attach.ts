// Files stay in the input until storage confirms their receipts. A new
// conversation defers transfer until its account and host are known.

import { picture, type SelectedFile } from "../world/page-upload";
import { leave } from "../app/leave";
import { receivedFile } from "../world/editor";
import { viewAttached } from "./attached-pictures";
import { AttachmentRows } from "./attachment-rows";
import type { TextWords } from "./text-words";

import type { PickedFile } from "../world/storage";

/** Browser selections, native paths and existing originals all share
 *  the draft tray. Only the first two upload bytes. */
export type NewFile = ({ kind: "path"; path: string } | { kind: "bytes"; file: SelectedFile }) & { operation: string };
export type AttachSource = NewFile | {kind:"stored"; picked:PickedFile; operation:string};

export interface AttachWords {
  text: TextWords;
  attach: string;
  /** Taking a photo straight into the words, on a device with a camera. */
  photo: string;
  drop(agent: string): string;
  remove: string;
  preparing: string;
  sending: string;
  confirming: string;
  /** An upload whose connection broke, waiting to go on from where it stopped. */
  resuming: string;
  removing: string;
  failed(why: string): string;
  retry: string;
  size(bytes: number): string;
  /** Said when words are sent while something attached is still going. */
  wait: string;
  stored: string;
  accountMismatch: string;
}

export interface Attached {
  key: string;
  name: string;
  size: number | null;
  image: boolean;
  /** A picture of it, where the page holds its bytes. */
  preview: string | null;
  /** Where its bytes come from; none for one that arrived before. */
  source: AttachSource | null;
  /** Waiting is a deferred tray's: held here until the words go. */
  state: "waiting" | "sending" | "ready" | "failed";
  /** What the World answered for it, handed back with the words. */
  ref: unknown;
  why: string | null;
}

export interface AttachSeam {
  /** Resolve once the selected storage computer has accepted this upload. */
  upload(source: AttachSource, name: string, progress: import("../world/page-upload").Progress): Promise<unknown>;
}

const IMAGE = /\.(png|jpe?g|gif|webp|bmp|avif|svg)$/i;

let serial = 0;

export class AttachTray {
  readonly element: HTMLElement;
  private items: Attached[] = [];
  /** What went with words already shown in the conversation, out of the
   *  tray while it is still on its way (`setAside`). */
  private readonly aside = new Set<Attached>();
  private readonly rows: AttachmentRows;
  private sent = new Map<string, number>();
  private hashing = new Set<string>();
  constructor(
    private readonly words: AttachWords,
    private readonly seam: AttachSeam,
    /** Something attached changed: the composer redraws what depends on it. */
    private readonly changed: () => void,
    /** Holds what is attached until `sendAll`, for words whose agent is
     *  still being chosen; otherwise each file goes as it is added. */
    private deferred = false,
  ) {
    this.element = document.createElement("ul");
    this.element.className = "attach-tray";
    this.element.hidden = true;
    this.rows = new AttachmentRows(this.element, words);
    this.element.addEventListener("click", (event) => {
      const button = (event.target as HTMLElement).closest<HTMLButtonElement>("[data-remove], [data-retry]");
      if (!button) {
        viewAttached(this.element, event.target as Element);
        return;
      }
      if (button.dataset.remove) this.remove(button.dataset.remove);
      else {
        const item = this.items.find((one) => one.key === button.dataset.retry);
        if (item?.state === "failed" && (!this.deferred || !this.sending)) void this.send(item);
      }
    });
  }

  addStored(picked:PickedFile):void {
    const {name,size,media_type}=picked.entry.file.file;
    if(this.items.some(item=>item.source?.kind==="stored"&&item.source.picked.entry.file.original.id===picked.entry.file.original.id))return;
    this.add({name,size,image:media_type.startsWith("image/"),preview:null,
      source:{kind:"stored",picked,operation:crypto.randomUUID()}});
  }

  /** Files from the page: pasted, picked, or dropped in a browser. */
  addFiles(files: Iterable<SelectedFile>): void {
    for (const file of files) {
      const image = file.type.startsWith("image/") || IMAGE.test(file.name);
      this.add({
        name: file.name || this.words.attach,
        size: file.size,
        image,
        preview: image ? picture(file) : null,
        source: { kind: "bytes", file, operation: crypto.randomUUID() },
      });
    }
  }

  /** A generated text file, with a completion receipt for preserving refused edits. */
  async addText(file: File): Promise<void> {
    serial += 1;
    const item: Attached = { key: `attach-${serial}`, name: file.name, size: file.size, image: false, preview: null,
      source: { kind: "bytes", file, operation: crypto.randomUUID() }, state: this.deferred ? "waiting" : "sending", ref: null, why: null };
    this.items.push(item);
    this.draw();
    if (this.deferred) return;
    await this.send(item);
    if (!this.items.includes(item) || item.state === "failed") throw new Error(item.why ?? item.name);
  }

  /** Files on this computer, by path: dropped onto the window. */
  addPaths(paths: string[]): void {
    for (const path of paths) {
      const name = path.split(/[\\/]/).pop() ?? path;
      const image = IMAGE.test(name);
      this.add({ name, size: null, image, preview: null, source: { kind: "path", path, operation: crypto.randomUUID() } });
    }
  }

  /** Attachments that arrived with words before, put back with those
   *  words: they are where they arrived and go again as they are. */
  restore(kept: { name: string; size: number; media_type: string }[]): void {
    for (const ref of kept) {
      serial += 1;
      const image = ref.media_type.startsWith("image/");
      this.items.push({ key: `attach-${serial}`, name: ref.name, size: ref.size, image, preview: null, source: null, state: "ready", ref, why: null });
    }
    this.draw();
    this.changed();
  }

  /** Whether anything is still on its way. */
  get sending(): boolean {
    return this.items.some((item) => item.state === "sending");
  }

  get failed(): boolean {
    return this.items.some((item) => item.state === "failed");
  }

  get count(): number {
    return this.items.length;
  }

  /** Sends `items`, what is held now unless said, one after another, since
   *  the first may make the place the rest go to; resolves when all have
   *  arrived, or rejects with the first that did not. What is attached
   *  meanwhile is not among them: it stays held for the next words. */
  async sendAll(items: readonly Attached[] = this.items): Promise<void> {
    for (const item of [...items]) {
      // One taken out while the others went is not sent.
      if (item.state === "ready" || (!this.items.includes(item) && !this.aside.has(item))) continue;
      await this.send(item);
      if (item.state === "failed") throw new Error(item.why ?? item.name);
    }
  }

  /** Takes `items` out of the tray while they go on their way: the words
   *  they went with already show them in the conversation, so they are not
   *  shown twice (`putBack` returns them if the words did not go). */
  setAside(items: readonly Attached[]): void {
    for (const item of items) if (this.items.includes(item)) this.aside.add(item);
    this.items = this.items.filter((item) => !this.aside.has(item));
    this.draw();
    this.changed();
  }

  /** Puts what was set aside back at the head of the tray, as it was: its
   *  words did not go, and it goes again with the next. */
  putBack(items: readonly Attached[]): void {
    const back = items.filter((item) => this.aside.delete(item));
    if (!back.length) return;
    this.items = [...back, ...this.items];
    this.draw();
    this.changed();
  }

  /** Lets go of `items`, which went with their words; what was attached
   *  since stays. Their pictures stay with the words they went with. */
  went(items: readonly Attached[]): void {
    for (const item of items) {
      this.aside.delete(item);
      this.sent.delete(item.key);
    }
    this.items = this.items.filter((item) => !items.includes(item));
    this.draw();
    this.changed();
  }

  /** What was sent no longer fits where the words will go (another
   *  machine, agent or project was chosen): all of it waits again. */
  reset(): void {
    if (!this.deferred) return;
    for (const item of this.items) {
      item.state = "waiting";
      if (item.source) item.source.operation = crypto.randomUUID();
      item.ref = null;
      item.why = null;
    }
    this.draw();
  }

  /** What is held, as it is shown. */
  get held(): readonly Attached[] {
    return this.items;
  }

  /** Starts files held while the shared input was opening. */
  resume(): void {
    this.deferred = false;
    for (const item of this.items) if (item.state === "waiting") void this.send(item);
  }

  /** Transfers ownership of every card and preview to another input. */
  release(): Attached[] {
    const held = this.items;
    this.items = [];
    this.draw();
    return held;
  }

  /** Releases previews still owned by this input. */
  close(): void {
    for (const item of [...this.release(), ...this.aside]) if (item.preview) URL.revokeObjectURL(item.preview);
    this.aside.clear();
    this.sent.clear();
  }

  /** What arrived, for sending with the words; the tray is emptied. */
  take(): { refs: unknown[]; shown: Attached[] } {
    const ready = this.items.filter((item) => item.state === "ready");
    this.items = [];
    this.draw();
    return { refs: ready.map((item) => item.ref!), shown: ready };
  }

  private add(fields: Omit<Attached, "key" | "state" | "ref" | "why">): void {
    serial += 1;
    const item: Attached = { ...fields, key: `attach-${serial}`, state: this.deferred ? "waiting" : "sending", ref: null, why: null };
    this.items.push(item);
    if (this.deferred) this.draw();
    else void this.send(item);
  }

  private send(item: Attached): Promise<void> {
    const source = item.source;
    if (!source) return Promise.resolve();
    item.state = "sending";
    item.why = null;
    this.sent.set(item.key, 0);
    this.draw();
    return this.seam
      .upload(source, item.name, (sent, hashing) => {
        if (item.state !== "sending") return;
        if (hashing) this.hashing.add(item.key);
        else this.hashing.delete(item.key);
        this.sent.set(item.key, sent);
        this.progress(item);
      })
      .then((ref) => {
        if (item.state !== "sending") return;
        item.ref = ref;
        if (ref && typeof ref === "object" && "media_type" in ref && typeof ref.media_type === "string") {
          item.image = ref.media_type.startsWith("image/");
        }
        item.state = "ready";
      })
      .catch((error: unknown) => {
        if (item.state !== "sending") return;
        item.state = "failed";
        item.why = String(error);
      })
      .finally(() => {
        this.hashing.delete(item.key);
        if (this.items.includes(item)) this.draw();
      });
  }

  private remove(key: string): void {
    const item = this.items.find((candidate) => candidate.key === key);
    if (!item) return;
    this.items = this.items.filter((candidate) => candidate !== item);
    this.sent.delete(key);
    this.changed();
    const gone = () => {
      if (item.preview) URL.revokeObjectURL(item.preview);
      this.draw();
    };
    // It sinks out of the tray before it goes.
    const card = this.element.querySelector<HTMLElement>(`[data-item="${key}"]`);
    if (card) leave(card, gone);
    else gone();
  }

  private progress(item: Attached): void {
    const sent = this.sent.get(item.key) ?? 0;
    const fact = this.element.querySelector<HTMLElement>(`[data-item="${item.key}"] .attach-fact`);
    if (fact) fact.textContent = transferText(this.words, this.hashing.has(item.key), sent, item.size);
  }

  private draw(): void {
    const { words } = this;
    this.rows.draw(this.items.map((item) => {
      const file = item.source?.kind === "bytes" ? item.source.file : null;
      return {
        key: item.key, name: item.name, image: item.image, preview: item.preview, state: item.state,
        open: receivedFile(item.ref) ?? (file && !("document" in file) && file.type.startsWith("text/plain")
          ? () => { void import("./text-preview").then(({ previewText }) => previewText(file, words.text)); }
          : undefined),
        fact: item.state === "failed" ? words.failed(item.why ?? "")
          : item.state === "sending" ? transferText(words, this.hashing.has(item.key), this.sent.get(item.key) ?? 0, item.size)
          : item.size === null ? "" : words.size(item.size),
        why: item.why, retry: item.state === "failed" ? item.key : null, remove: item.key,
      };
    }));
    this.changed();
  }
}

/** A size as people say it: 840 B, 12 KB, 3.4 MB. */
export function sizeOf(bytes: number, units: [string, string, string, string]): string {
  if (bytes < 1024) return `${bytes} ${units[0]}`;
  if (bytes < 1024 ** 2) return `${Math.round(bytes / 1024)} ${units[1]}`;
  if (bytes < 1024 ** 3) return `${(bytes / 1024 ** 2).toFixed(1)} ${units[2]}`;
  return `${(bytes / 1024 ** 3).toFixed(1)} ${units[3]}`;
}

export function transferText(words: AttachWords, hashing: boolean, sent: number, size: number | null): string {
  const status = hashing ? words.preparing : words.sending;
  // Reading the final local slice does not confirm a remote commit.
  if (size && sent >= size) return hashing ? words.preparing : words.confirming;
  if (!sent) return status;
  return `${status.replace(/…$/, "")} ${size ? Math.min(100, Math.floor(100 * sent / size)) + '%' : words.size(sent)}`;
}
