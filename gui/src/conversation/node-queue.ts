// Words waiting for the agent's turn to end, as the node of its machine
// keeps them (`world-gui.md`, 对话): a block above the input, one line each,
// the same on every device. The node sends the first once a turn ends as it
// should, one at a time and never merged; a turn stopped or a word not taken
// holds them, and the node says why. Each can be sent at once into the turn
// under way, changed like the input itself (pasting, attaching, taking a
// file out), taken out, or moved by its grip. Commands the node took to do
// once a turn ends stand among them where the node keeps them, and are
// moved the same way.

import type { ComposerSession, ComposerSessionState } from "./composer";
import { bindComposer, type ComposerDocument } from "./composer";
import type { AttachWords } from "./attach";
import type { PickStored } from "../storage/picker";
import { NodeTray, type Failed } from "./node-tray";
import { queuedMessage } from "./queued-message";
import type { QueueWords } from "./queue";
import { pickFiles } from "./file-picker";
import type { Attachment } from "../world/attachments";
import type { ComposerUpdated } from "../world/composer";
import { glyph } from "./glyphs";
import { escape } from "./prose";
import { composing } from "../typing";
import { sends } from "../send-key";
import { limitComposerInput } from "./composer/limit";
import { textareaText } from "./composer/characters";
import { attachText, showTextNotice } from "./text-attachment";
import { enText, zhText } from "./text-words";
import { controlRow, placeControls, withdrawn, type ControlQueueWords } from "./control-queue";
import type { PendingControl } from "../world/control";

/** How long words sent into the queue look queued before, the node not
 *  having taken them yet, they say they are still being sent. */
const SLOW_MS = 1500;

interface Editing {
  id: string;
  document: ComposerDocument;
  field: HTMLTextAreaElement;
  tray: NodeTray | null;
  unbind: () => void;
}

export class NodeQueue {
  readonly element: HTMLElement;
  private state: ComposerSessionState | null = null;
  private drawn = "";
  private readonly sending = new Set<string>();
  private editing: Editing | null = null;
  private dragging: { id: string; pointer: number; startY: number } | null = null;
  /** The rows drawn last, which rise in no more; none before the first drawing. */
  private rows: Set<string> | null = null;
  private controls: PendingControl[] = [];
  private commands: { words: ControlQueueWords; withdraw: (id: string) => void } | null = null;
  /** Words sent into the queue from here, shown in it at once as queued
   *  until the node's own queue holds them, or until they did not go;
   *  `slow` once the node has not taken them for a while, and `take`, once
   *  no answer came for them in time, takes them back into the input. */
  private going: { text: string; files: number; before: Set<string>; drawn: boolean; slow: boolean; take?: () => void }[] = [];

  constructor(
    private readonly words: QueueWords,
    private readonly attachWords: AttachWords | null,
    private readonly session: ComposerSession,
    private readonly failed: Failed,
    private readonly pickStored: PickStored | null = null,
    /** A line sent at once: the page shows it below the turn's line until
     *  the session takes it in (walkthrough items 9, 10). */
    private readonly sentNow: ((id: string, text: string, attachments: readonly Attachment[], sending: Promise<ComposerUpdated>) => void) | null = null,
    private readonly english = false,
    private readonly note: HTMLElement = window.document.createElement("span"),
    private readonly openText: ((attachment: Attachment) => void) | null = null,
    private readonly pictures?: import("./sent-images").SentImages,
  ) {
    this.element = document.createElement("div");
    this.element.className = "send-queue";
    this.element.hidden = true;
    this.element.addEventListener("click", (event) => this.click(event));
    this.element.addEventListener("keydown", (event) => this.keyed(event));
    this.element.addEventListener("pointerdown", (event) => this.grab(event));
    this.element.addEventListener("paste", (event) => {
      const files = [...(event.clipboardData?.files ?? [])];
      if (!files.length || !this.editing) return;
      if (!event.clipboardData?.getData("text/plain")) event.preventDefault();
      this.editing.tray?.addFiles(files);
    });
  }

  /** Shows the commands the node holds among the words, each withdrawable
   *  while it waits. */
  showControls(words: ControlQueueWords, withdraw: (id: string) => void): void {
    this.commands = { words, withdraw };
  }

  setControls(rows: PendingControl[]): void {
    this.controls = rows;
    this.draw();
  }

  /** Shows `text` in the queue at once, as sent from this device: the node
   *  takes it in over the network, which may take a while. Gives what takes
   *  it out again, once the node's queue holds it or it did not go, and what
   *  says no answer came for it in time, with what takes it back. */
  pending(text: string, files: number): { done(): void; late(take: () => void): void } {
    const entry: (typeof this.going)[number] = { text, files, before: new Set((this.state?.composer.queue ?? []).map((item) => item.id)), drawn: false, slow: false };
    this.going.push(entry);
    this.draw();
    // The node takes words in within moments: only words it has not taken
    // after a while say they are still being sent.
    const slow = window.setTimeout(() => {
      entry.slow = true;
      this.draw();
    }, SLOW_MS);
    return {
      done: () => {
        window.clearTimeout(slow);
        const at = this.going.indexOf(entry);
        if (at < 0) return;
        this.going.splice(at, 1);
        this.draw();
      },
      late: (take) => {
        entry.take = take;
        this.draw();
      },
    };
  }

  /** How many wait. */
  get count(): number {
    return this.state?.composer.queue.length ?? 0;
  }

  /** A local Steer owns the row until the node answers. */
  steering(id: string): boolean {
    return !!this.sentNow && this.sending.has(id);
  }

  private act(done: Promise<unknown>): void {
    done.catch((error: unknown) => this.failed(String(error instanceof Error ? error.message : error)));
  }

  private click(event: Event): void {
    const control = withdrawn(event);
    if (control) {
      this.commands?.withdraw(control);
      return;
    }
    const button = (event.target as HTMLElement).closest<HTMLButtonElement>("[data-queue]");
    if (!button) return;
    if(button.dataset.queue==="stored" && this.editing && this.pickStored) {
      const draft=this.editing;
      this.storedPicker=this.pickStored(file=>{if(draft===this.editing)draft.tray?.addStored(file);});
      return;
    }
    if (button.dataset.queue === "pick" && this.editing) {
      const pick = this.element.querySelector<HTMLInputElement>(".queue-pick:not(.queue-shot)");
      const draft = this.editing;
      if (pick) pickFiles(pick, (files) => {
        if (draft === this.editing) draft.tray?.addFiles(files);
      }, this.failed);
      return;
    }
    if (button.dataset.queue === "shot" && this.editing) {
      this.element.querySelector<HTMLInputElement>(".queue-shot")?.click();
      return;
    }
    const id = button.closest<HTMLElement>("[data-key]")?.dataset.key;
    if (!id) return;
    if (button.dataset.queue === "take") {
      this.going[Number(button.closest<HTMLElement>("[data-going]")?.dataset.going)]?.take?.();
      return;
    }
    switch (button.dataset.queue) {
      case "now": {
        const item = this.state?.composer.queue.find((one) => one.id === id);
        if (!item || item.sending || this.sending.has(id)) return;
        this.sending.add(id);
        const sending = this.session.sendQueued(id).finally(() => {
          this.sending.delete(id);
          this.draw();
        });
        this.sentNow?.(id, item.draft.text, item.draft.attachments, sending);
        this.act(sending);
        this.draw();
        return;
      }
      case "edit":
        void this.edit(id);
        return;
      case "done":
        void this.finish();
        return;
      case "remove":
        if (this.editing?.id === id) this.close();
        this.act(this.session.deleteQueued(id));
    }
  }

  /** Changing one: the node holds it back from being sent meanwhile, and
   *  the field is the input's own kind, its words shared live. */
  private async edit(id: string): Promise<void> {
    if (this.editing) await this.finish();
    try {
      const document = await this.session.editQueued(id);
      const field = window.document.createElement("textarea");
      field.className = "queue-edit";
      field.rows = 2;
      field.setAttribute("aria-label", this.words.edit);
      const tray = this.attachWords ? new NodeTray(this.attachWords, this.session, document, this.failed, () => {}, this.openText, this.pictures) : null;
      this.editing = { id, document, field, tray, unbind: this.bind(field, document, tray) };
      this.draw();
      field.focus();
    } catch (error) {
      this.failed(String(error instanceof Error ? error.message : error));
    }
  }

  private bind(field: HTMLTextAreaElement, document: ComposerDocument, tray: NodeTray | null): () => void {
    const words = this.english ? enText : zhText;
    const unlimit = limitComposerInput(field, (text, typing) => {
      if (typing) showTextNotice(this.note, words.limit);
      else void attachText(text, words, async (file) => {
        if (!tray) throw new Error("the conversation cannot receive attachments");
        await tray.addText(file);
      }, this.note).catch(() => {});
    }, () => textareaText(document.view.characters));
    const unbind = bindComposer(field, document, undefined, this.note, words.limit);
    return () => { unlimit(); unbind(); };
  }

  private async finish(): Promise<void> {
    const editing = this.editing;
    if (!editing) return;
    try {
      editing.unbind();
      await editing.tray?.settledRemovals();
      await this.session.finishEditing(editing.document);
      editing.tray?.close();
      if (this.editing === editing) this.editing = null;
      this.draw();
    } catch (error) {
      editing.unbind = this.bind(editing.field, editing.document, editing.tray);
      this.failed(String(error instanceof Error ? error.message : error));
    }
  }

  /** Releases the editor after any requested attachment removals finish. */
  private storedPicker?:ReturnType<PickStored>;
  async leave(): Promise<void> {
    this.storedPicker?.close();
    this.editing?.unbind();
    await this.editing?.tray?.close();
    this.editing = null;
  }

  private close(): void {
    this.storedPicker?.close();
    this.editing?.unbind();
    this.editing?.tray?.close();
    this.editing = null;
  }

  private keyed(event: KeyboardEvent): void {
    const target = event.target as HTMLElement;
    if (target.classList.contains("queue-edit")) {
      if (composing(event)) return;
      if (event.key === "Escape" || sends(event)) {
        event.preventDefault();
        event.stopPropagation();
        if (!event.repeat) void this.finish();
      }
      return;
    }
    const row = target.closest<HTMLElement>("[data-key]");
    if (!row || !event.altKey || (event.key !== "ArrowUp" && event.key !== "ArrowDown")) return;
    event.preventDefault();
    // Words and commands, as they stand.
    const ids = this.movable().map((one) => one.dataset.key!);
    const at = ids.indexOf(row.dataset.key!);
    const to = event.key === "ArrowUp" ? at - 1 : at + 2;
    if (at < 0 || to < 0 || to > ids.length) return;
    this.act(this.session.moveQueued(row.dataset.key!, ids[to] ?? null));
  }

  /** A row is moved by its grip: it follows the pointer and lands where it
   *  is let go, among the others by their middles. */
  private grab(event: PointerEvent): void {
    const grip = (event.target as HTMLElement).closest<HTMLElement>(".queue-grip");
    const row = grip?.closest<HTMLElement>("[data-key]");
    if (!grip || !row || this.editing) return;
    event.preventDefault();
    grip.setPointerCapture(event.pointerId);
    this.dragging = { id: row.dataset.key!, pointer: event.pointerId, startY: event.clientY };
    row.classList.add("dragging");
    const moved = (move: PointerEvent) => {
      if (!this.dragging || move.pointerId !== this.dragging.pointer) return;
      row.style.transform = `translateY(${move.clientY - this.dragging.startY}px)`;
    };
    const dropped = (up: PointerEvent) => {
      grip.removeEventListener("pointermove", moved);
      grip.removeEventListener("pointerup", dropped);
      grip.removeEventListener("pointercancel", dropped);
      const dragging = this.dragging;
      this.dragging = null;
      row.classList.remove("dragging");
      row.style.transform = "";
      if (!dragging || up.type === "pointercancel") return;
      const others = this.movable().filter((other) => other !== row);
      const next = others.find((other) => {
        const box = other.getBoundingClientRect();
        return box.top + box.height / 2 >= up.clientY;
      });
      this.act(this.session.moveQueued(dragging.id, next?.dataset.key ?? null));
    };
    grip.addEventListener("pointermove", moved);
    grip.addEventListener("pointerup", dropped);
    grip.addEventListener("pointercancel", dropped);
  }

  /** The lines that can be moved, in their order. */
  private movable(): HTMLElement[] {
    return [...this.element.querySelectorAll<HTMLElement>(".queue-row[data-key]:not(.unsure)")];
  }

  // Shrinking the shelf before the transcript grows would clamp scrollTop
  // while the two still have different versions of the same message.
  private transferring = false;

  transfer(): void {
    this.transferring = true;
  }

  placed(): void {
    if (!this.transferring) return;
    this.transferring = false;
    this.draw();
  }

  draw(state: ComposerSessionState | null = this.state): void {
    this.state = state;
    if (this.transferring) return;
    const { words } = this;
    const composer = state?.composer;
    // Words on their way are said in the conversation, not kept here. Any
    // other can be sent at once meanwhile: it goes right after them.
    const queue = (composer?.queue ?? []).filter((item) => !item.sending && !this.steering(item.id));
    const unobserved = composer?.unobserved ?? [];
    const said = (text: string) => text.replace(/\s+/g, " ").trim();
    // Words sent from here that the node's queue now holds are its own row,
    // which takes their place without rising in again.
    const matched = new Set<string>();
    this.going = this.going.filter((one) => {
      const held = queue.find((item) => !matched.has(item.id) && !one.before.has(item.id) && said(item.draft.text) === said(one.text));
      if (held) {
        matched.add(held.id);
        this.rows?.add(held.id);
      }
      return !held;
    });
    // The one being changed is gone from the queue: it was sent or removed.
    if (this.editing && !queue.some((item) => item.id === this.editing!.id)) this.close();
    const places = this.commands ? placeControls(queue, this.controls, composer?.commands) : [];
    const commands = places.flat();
    this.element.hidden = queue.length === 0 && unobserved.length === 0 && commands.length === 0 && this.going.length === 0;
    if (this.element.hidden) {
      this.element.innerHTML = "";
      this.drawn = "";
      return;
    }
    const waiting = queue.length + this.going.length + commands.filter((one) => one.row.state === "waiting").length;
    const returned = queue.find((item) => item.returned);
    const explanation = returned && (queue.some((item) => item.returned === "unconfirmed") ? words.unconfirmed : words.returned);
    const head = composer?.held || explanation
      ? `<div class="queue-head held" role="status" title="${escape(explanation ?? composer?.held ?? "")}">${escape(explanation ?? words.paused)}</div>`
      : waiting
        ? `<div class="queue-head">${escape(words.waiting(waiting))}</div>`
        : "";
    const before = (index: number) => (places[index] ?? []).map((one) => controlRow(one, this.commands!.words, words.reorder)).join("");
    const files = (count: number) => (count ? `<span class="queue-files">${escape(words.files(count))}</span>` : "");
    const rows = queue
      .map((item, index) => {
        if (this.editing?.id === item.id) {
          return `${before(index)}<li class="queue-row editing" data-key="${escape(item.id)}"><span class="queue-edit-slot"></span><span class="queue-tray-slot"></span><span class="queue-acts">${this.attachWords ? `<button class="icon-button" type="button" data-queue="pick" aria-label="${escape(this.attachWords.attach)}" title="${escape(this.attachWords.attach)}">${glyph("attach", 14)}</button><input class="queue-pick" type="file" multiple hidden>${
            this.pickStored?`<button class="icon-button" type="button" data-queue="stored" title="${escape(this.attachWords.stored)}" aria-label="${escape(this.attachWords.stored)}">${glyph("disk",14)}</button>`:""
          }${
            // On a phone the camera is one tap away here too.
            matchMedia("(pointer: coarse)").matches
              ? `<button class="icon-button" type="button" data-queue="shot" aria-label="${escape(this.attachWords.photo)}" title="${escape(this.attachWords.photo)}">${glyph("camera", 14)}</button><input class="queue-shot queue-pick" type="file" accept="image/*" capture="environment" hidden>`
              : ""
          }` : ""}<button class="text-button" type="button" data-queue="done">${escape(words.done)}</button></span></li>`;
        }
        return before(index) + queuedMessage(item, words, this.sending.has(item.id));
      })
      .join("");
    // Sent where the World cannot tell whether they arrived: kept apart,
    // never sent again by themselves.
    const unsure = unobserved
      .map(
        (item) =>
          `<li class="queue-row unsure" data-key="${escape(item.id)}"><span class="queue-spot" aria-hidden="true"></span><span class="queue-text" title="${escape(item.draft.text)}">${escape(said(item.draft.text))}</span><span class="queue-state">${escape(words.unsure)}</span><span class="queue-acts"><button class="icon-button" type="button" data-queue="remove" aria-label="${escape(words.remove)}" title="${escape(words.remove)}">${glyph("close", 14)}</button></span></li>`,
      )
      .join("");
    const going = this.going
      .map((one, at) => {
        const fresh = one.drawn ? "" : " fresh";
        one.drawn = true;
        // No answer came in time: not known to have gone, and to be taken back.
        if (one.take) {
          return `<li class="queue-row going unsure" data-going="${at}"><span class="queue-spot" aria-hidden="true"></span><span class="queue-text" title="${escape(one.text)}">${escape(said(one.text))}</span>${files(one.files)}<span class="queue-state">${escape(words.unsure)}</span><span class="queue-acts"><button class="icon-button" type="button" data-queue="take" aria-label="${escape(words.remove)}" title="${escape(words.remove)}">${glyph("close", 14)}</button></span></li>`;
        }
        const state = one.slow ? `<span class="queue-state">${escape(words.sending)}</span>` : "";
        return `<li class="queue-row queue-message going${fresh}"><span class="queue-spot" aria-hidden="true"></span><span class="queue-text" title="${escape(one.text)}">${escape(said(one.text))}</span>${files(one.files)}${state}<span class="queue-acts" aria-hidden="true"></span></li>`;
      })
      .join("");
    const html = `${head}<ol class="queue-rows">${rows}${before(queue.length)}${going}${unsure}</ol>`;
    if (this.drawn !== html) {
      const scrolled = this.element.querySelector(".queue-rows")?.scrollTop ?? 0;
      const focused = this.editing?.field === window.document.activeElement;
      this.drawn = html;
      this.element.innerHTML = html;
      // A row rises into the queue the first time it is drawn, not the
      // rows there as the page opened, and never again.
      const shown = new Set<string>();
      for (const row of this.element.querySelectorAll<HTMLElement>(".queue-row[data-key]")) {
        const key = row.dataset.key ?? "";
        shown.add(key);
        if (this.rows && !this.rows.has(key)) row.classList.add("fresh");
      }
      this.rows = shown;
      if (this.editing) {
        this.element.querySelector(".queue-edit-slot")?.replaceWith(this.editing.field);
        if (focused) this.editing.field.focus({ preventScroll: true });
        if (this.editing.tray) {
          this.element.querySelector(".queue-tray-slot")?.replaceWith(this.editing.tray.element);
        }
        for (const pick of this.element.querySelectorAll<HTMLInputElement>(".queue-pick")) {
          pick.addEventListener("change", () => {
            if (pick.files && this.editing) this.editing.tray?.addFiles(pick.files);
            pick.value = "";
          });
        }
      }
      const list = this.element.querySelector(".queue-rows");
      if (list) list.scrollTop = scrolled;
    }
    if (this.editing && state) this.editing.tray?.draw(state);
  }
}
