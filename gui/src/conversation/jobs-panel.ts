// The running list keeps stop and confirmation local. A command opens
// the same read-only window as a command in the transcript or on Home.

import type { Terminal } from "../terminal/dialog";
import type { Job } from "../terminal/job";
import { Popover } from "./popover";
import { Steady } from "../app/steady";
import { glyph } from "./glyphs";
import { escape } from "./prose";

export interface JobsWords {
  title: string;
  stop: string;
  stopAsk: string;
  notStopped: string;
  cancel: string;
  lasted(ms: number): string;
}

export interface JobsPanelOptions {
  words: JobsWords;
  /** Stops a job by the World's own way; absent where it cannot be. */
  stop?: ((job: string, machine: string) => Promise<void>) | undefined;
  /** Opens a job's output; absent where it cannot be read from here. */
  open?: ((job: Job) => Terminal) | undefined;
  /** The World's words for why a stop failed, for the pointer resting on
   *  it. */
  detail(error: unknown): string;
}

interface Row {
  job: Job;
  element: HTMLElement;
}

export class JobsPanel {
  private readonly rows = new Map<string, Row>();
  private readonly popover: Popover;
  private readonly list: HTMLUListElement;
  private readonly steady: Steady;
  private terminal: Terminal | null = null;

  constructor(
    private readonly button: HTMLButtonElement,
    pop: HTMLElement,
    private readonly options: JobsPanelOptions,
  ) {
    pop.innerHTML = `<p class="jobs-title">${escape(options.words.title)}</p><ul class="jobs-list"></ul>`;
    this.list = pop.querySelector("ul")!;
    this.steady = new Steady(pop);
    this.popover = new Popover(pop, button, () => this.steady.free());
    button.addEventListener("click", () => this.show(!this.popover.open));
    pop.addEventListener("click", (event) => void this.act(event));
  }

  private show(shown: boolean): void {
    if (!shown) return this.popover.hide();
    this.popover.show();
    this.steady.hold();
  }

  /** Its page is let go. */
  dispose(): void {
    this.terminal?.dismiss();
    this.popover.dispose();
  }

  update(jobs: Job[], now: Date): void {
    const { words } = this.options;
    const keyOf = (job: Job) => JSON.stringify([job.machine, job.job, job.started_at]);
    const running = new Set(jobs.map(keyOf));
    for (const [key, row] of this.rows) {
      if (running.has(key)) continue;
      row.element.remove();
      this.rows.delete(key);
    }
    for (const job of jobs) {
      const key = keyOf(job);
      let row = this.rows.get(key);
      if (!row) {
        row = { job, element: this.draw(job) };
        row.element.dataset.rowKey = key;
        this.rows.set(key, row);
        this.list.append(row.element);
      }
      row.job = job;
      const where = escape(`${job.machine} ${words.lasted(now.getTime() - Date.parse(job.started_at))}`);
      const shown = row.element.querySelector<HTMLElement>(".job-where")!;
      if (shown.dataset.drawn !== where) {
        shown.dataset.drawn = where;
        shown.innerHTML = where;
      }
    }
    const count = jobs.length;
    this.button.hidden = this.rows.size === 0;
    if (!this.rows.size) this.show(false);
    this.button.title = words.title;
    this.button.setAttribute("aria-label", `${words.title} ${count}`);
    const html = `${glyph("terminal", 16)}<span class="jobs-count">${count}</span>`;
    if (this.button.innerHTML !== html) this.button.innerHTML = html;
  }

  private draw(job: Job): HTMLElement {
    const { words } = this.options;
    const element = document.createElement("li");
    element.className = "job-item";
    element.dataset.job = job.job;
    const command = job.command.split("\n")[0] ?? "";
    const what = `<code class="job-command">${escape(command)}</code><span class="job-where"></span>`;
    element.innerHTML = `<div class="job-row"><span class="pulse" aria-hidden="true"></span>${
      this.options.open
        ? `<button class="job-what" type="button" data-open aria-haspopup="dialog" title="${escape(job.command)}">${what}</button>`
        : `<span class="job-what" title="${escape(job.command)}">${what}</span>`
    }${this.options.stop ? `<button class="icon-button job-stop" type="button" data-stop title="${escape(words.stop)}" aria-label="${escape(words.stop)}">${glyph("stop", 14)}</button>` : ""}</div>`;
    return element;
  }

  private async act(event: Event): Promise<void> {
    const target = (event.target as HTMLElement).closest<HTMLButtonElement>("button");
    const element = target?.closest<HTMLElement>(".job-item");
    const row = element ? this.rows.get(element.dataset.rowKey!) : undefined;
    if (!target || !row) return;
    const { words } = this.options;
    if (target.dataset.open !== undefined) {
      if (this.options.open) {
        this.show(false);
        this.button.focus({ preventScroll: true });
        this.terminal = this.options.open(row.job);
      }
      return;
    }
    if (target.dataset.stop !== undefined) {
      if (row.element.querySelector(".jobs-confirm")) return;
      row.element
        .querySelector(".job-row")!
        .insertAdjacentHTML(
          "afterend",
          `<div class="jobs-confirm"><span>${escape(words.stopAsk)}</span><button class="ask-button" type="button" data-cancel>${escape(words.cancel)}</button><button class="ask-button ask-primary" type="button" data-confirm>${escape(words.stop)}</button></div>`,
        );
      return;
    }
    const confirm = target.closest<HTMLElement>(".jobs-confirm");
    if (!confirm) return;
    if (target.dataset.cancel !== undefined) {
      confirm.remove();
      return;
    }
    if (target.dataset.confirm !== undefined && this.options.stop) {
      target.disabled = true;
      try {
        await this.options.stop(row.job.job, row.job.machine);
        confirm.remove();
      } catch (error) {
        // That it did not stop beside it, why in the kernel's own words a
        // hover away: the user decides what next.
        const why = this.options.detail(error);
        const said = confirm.querySelector("span")!;
        said.textContent = words.notStopped;
        said.title = why;
        target.disabled = false;
      }
    }
  }
}
