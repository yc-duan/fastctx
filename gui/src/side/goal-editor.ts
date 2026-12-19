import { escape } from "../conversation/prose";
import { checkBox } from "../plan/render";
import type { GoalPageActs } from "./goal-page";
import type { GoalShown } from "./types";
import type { GoalWords } from "./words";

/** An incoming version can update the base but never replace a draft,
 *  including text typed while a save is in flight. */
export class GoalEditor {
  readonly element = document.createElement("div");
  private readonly field: HTMLTextAreaElement;
  private readonly controls: HTMLElement;
  private current: GoalShown | null = null;
  private standing = false;
  private sending: string | null = null;
  private generation = 0;

  constructor(private readonly words: GoalWords, private readonly submit: GoalPageActs["save"]) {
    this.element.className = "gp-edit";
    this.element.innerHTML = `<textarea class="gp-field" rows="2" spellcheck="false" placeholder="${escape(words.ask)}" aria-label="${escape(words.ask)}"></textarea>
      <div class="gp-save" hidden></div>`;
    this.field = this.element.querySelector("textarea")!;
    this.controls = this.element.querySelector(".gp-save")!;
    this.field.addEventListener("input", () => {
      this.fit();
      this.refresh();
    });
    this.field.addEventListener("keydown", (event) => {
      if (event.key === "Enter" && !event.isComposing && (event.ctrlKey || event.metaKey)) {
        event.preventDefault();
        void this.save();
      }
    });
    this.element.addEventListener("click", (event) => {
      const action = (event.target as HTMLElement).closest<HTMLElement>("[data-act]")?.dataset.act;
      if (action === "save") void this.save();
      if (action === "standing") {
        this.standing = !this.standing;
        this.refresh();
        this.controls.querySelector<HTMLElement>(".gp-standing")?.focus({ preventScroll: true });
      }
      if (action === "discard") {
        this.reset();
        this.field.focus({ preventScroll: true });
      }
    });
  }

  show(goal: GoalShown | null, revoked: boolean): void {
    const dirty = this.field.value !== (this.current?.objective ?? "");
    this.current = goal;
    if (revoked) {
      this.generation++;
      this.sending = null;
      this.reset();
    } else if (!dirty && this.sending === null) this.reset();
    else this.refresh();
  }

  fit(): void {
    if (!this.field.clientWidth) return;
    this.field.style.height = "auto";
    this.field.style.height = `${this.field.scrollHeight}px`;
  }

  private reset(): void {
    this.standing = false;
    const content = this.current?.objective ?? "";
    if (this.field.value !== content) this.field.value = content;
    this.fit();
    this.refresh();
  }

  private refresh(): void {
    const { words, current } = this;
    const text = this.field.value.trim();
    const dirty = this.field.value !== (current?.objective ?? "");
    this.controls.hidden = !dirty && this.sending === null;
    if (this.controls.hidden) return;
    const fresh = !current || current.status === "complete";
    const standing = fresh ? `<button class="gp-standing" type="button" data-act="standing" aria-pressed="${this.standing}" title="${escape(words.standingTip)}">
      <span class="gp-standing-box" aria-hidden="true">${checkBox(this.standing, "goal-standing")}</span><span>${escape(words.standing)}</span></button>` : "";
    const html = this.sending !== null
      ? `<span role="status">${escape(words.saving)}</span>`
      : `${standing}<button class="gp-act" type="button" data-act="discard">${escape(words.discard)}</button>
         <button class="gp-main" type="button" data-act="save"${!text || text === current?.objective.trim() ? " disabled" : ""}>${escape(fresh ? words.start : words.save)}</button>`;
    if (this.controls.innerHTML !== html) this.controls.innerHTML = html;
  }

  private async save(): Promise<void> {
    const text = this.field.value.trim();
    if (!text || this.sending !== null || this.controls.hidden || text === this.current?.objective.trim()) return;
    const open = !this.current || this.current.status === "complete";
    const mine = ++this.generation;
    this.sending = text;
    this.refresh();
    const before = this.field.value;
    const done = await this.submit(text, this.current?.version, open && this.standing);
    if (mine !== this.generation) return;
    this.sending = null;
    if (done && this.field.value === before) this.reset();
    else this.refresh();
  }
}
