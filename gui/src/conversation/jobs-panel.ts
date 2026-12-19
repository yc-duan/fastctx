// Keep the running list compact. Full scripts and output belong to the
// terminal, so hovering over a long command never obscures nearby jobs.
import { t } from "../labels";
import { scriptSaid } from "./deeds/script";
import "./jobs-panel.css";
import type { Terminal } from "../terminal/dialog";
import type { Job } from "../terminal/job";
import { Popover } from "./popover";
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
  private readonly count: HTMLElement;
  private terminal: Terminal | null = null;

  constructor(
    private readonly button: HTMLButtonElement,
    pop: HTMLElement,
    private readonly options: JobsPanelOptions,
  ) {
    pop.setAttribute("aria-label", options.words.title);
    button.setAttribute("aria-haspopup", "dialog");
    button.innerHTML = `${glyph("terminal", 18)}<span class="jobs-count"></span>`;
    pop.innerHTML = `<header class="jobs-heading"><span class="jobs-mark" aria-hidden="true">${glyph("terminal", 18)}</span>
      <h2>${escape(options.words.title)}</h2><span class="jobs-total"></span>
      <button class="icon-button" type="button" data-dismiss aria-label="${t("关闭","Close")}">${glyph("close", 17)}</button>
    </header><ul class="jobs-list scroller"></ul>`;
    this.count = pop.querySelector(".jobs-total")!;
    this.list = pop.querySelector("ul")!;
    this.popover = new Popover(pop, button);
    pop.querySelector("[data-dismiss]")!.addEventListener("click", () => {
      this.show(false);
      button.focus({ preventScroll: true });
    });
    button.addEventListener("click", () => this.show(!this.popover.open));
    pop.addEventListener("click", (event) => void this.act(event));
  }

  private show(shown: boolean): void {
    if (!shown) return this.popover.hide();
    this.popover.show();
    this.list.scrollTop = 0;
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
      if (row.job.command !== job.command) row.element.querySelector(".job-command")!.textContent = commandName(job);
      row.job = job;
      const elapsed = words.lasted(Math.max(0, now.getTime() - Date.parse(job.started_at)));
      const clock = row.element.querySelector("time")!;
      if (clock.textContent !== elapsed) clock.textContent = elapsed;
    }
    const count = this.rows.size;
    if (this.count.textContent !== String(count)) this.count.textContent = String(count);
    this.button.hidden = this.rows.size === 0;
    if (!this.rows.size) this.show(false);
    this.button.title = words.title;
    this.button.setAttribute("aria-label", `${words.title} ${count}`);
    const shown = this.button.querySelector(".jobs-count")!;
    if (shown.textContent !== String(count)) shown.textContent = String(count);
  }

  private draw(job: Job): HTMLElement {
    const { words } = this.options;
    const element = document.createElement("li");
    element.className = "job-item";
    element.dataset.job = job.job;
    const what = `<span class="job-command">${escape(commandName(job))}</span>
      <span class="job-where">${glyph("machine", 15)}<span>${escape(job.machine)}</span><span class="job-number">${escape(job.job)}</span></span>`;
    const stop = escape(`${words.stop} ${job.job}`);
    element.innerHTML = `<div class="job-row">${this.options.open
        ? `<button class="job-what" type="button" data-open aria-haspopup="dialog">${what}</button>`
        : `<span class="job-what">${what}</span>`}
      <time datetime="${escape(job.started_at)}"></time>${this.options.stop
        ? `<button class="icon-button job-stop" type="button" data-stop title="${escape(words.stop)}" aria-label="${stop}">${glyph("stop", 17)}</button>` : ""}</div>`;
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
      const cancel = row.element.querySelector<HTMLElement>("[data-cancel]")!;
      cancel.focus({ preventScroll: true });
      cancel.closest(".jobs-confirm")?.scrollIntoView({ block: "nearest" });
      return;
    }
    const confirm = target.closest<HTMLElement>(".jobs-confirm");
    if (!confirm) return;
    if (target.dataset.cancel !== undefined) {
      confirm.remove();
      row.element.querySelector<HTMLElement>("[data-stop]")?.focus({ preventScroll: true });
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

function commandName(job: Job): string {
  const first = job.command.trim().split("\n")[0] ?? "";
  const primary = scriptSaid(job.command, job.machine)?.trim();
  if (primary && primary !== "…" && primary !== "__FX_DATA__") return primary;
  if (!first || /^(echo __FX_DATA__|(?:export |[A-Za-z_]\w*=).+ …$)/.test(first)) return t("Shell 脚本", "Shell script");
  return first;
}
