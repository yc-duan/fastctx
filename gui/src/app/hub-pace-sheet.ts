// The server's background sync limit: how many bytes a second of background
// sync between machines it passes on in all, as its super administrator sets
// it (`fastctx_hub::data::pace`). Reading a conversation or a page is never
// limited. Each change is kept as it is made, as an application's settings
// are.

import { escape } from "../conversation/prose";
import type { MachinesWords } from "./account-words";
import { Sheet } from "./confirm";
import { redrawKeepingFocus } from "./focus";

/** What a limit starts at when it is turned on, bytes a second. */
const START = 4_000_000;
/** The least and the most a limit may be, megabytes a second. */
const LEAST_MB = 0.1;
const MOST_MB = 10_000;
const MEGABYTE = 1_000_000;

/** What the sheet opens on: the rate as the server has it, and how a new
 *  one is kept, answering the rate the server keeps. */
export interface PaceOpening {
  rate: number | null;
  set(rate: number | null): Promise<number | null>;
}

export class HubPaceSheet {
  private readonly sheet = new Sheet("device-sheet hub-pace-sheet");
  private opening: PaceOpening | null = null;
  private rate: number | null = null;
  /** The rate last limited to, offered again when the limit is turned on. */
  private last = START;

  constructor(private readonly words: MachinesWords) {
    this.sheet.body.addEventListener("click", (event) => {
      const button = (event.target as HTMLElement).closest<HTMLButtonElement>("button");
      if (!button || button.disabled) return;
      if (button.hasAttribute("data-pace-on")) void this.keep(this.rate === null ? this.last : null);
      else if (button.hasAttribute("data-done")) this.sheet.close();
    });
    this.sheet.body.addEventListener("change", (event) => {
      const field = event.target as HTMLInputElement;
      if (field.name === "rate") this.typed(field);
    });
    this.sheet.body.addEventListener("keydown", (event) => {
      const field = event.target as HTMLInputElement;
      if (event.key === "Enter" && field.name === "rate") {
        event.preventDefault();
        field.blur();
      }
    });
  }

  open(opening: PaceOpening): void {
    this.opening = opening;
    this.rate = opening.rate;
    if (opening.rate !== null) this.last = opening.rate;
    this.sheet.body.innerHTML = "";
    this.draw();
    this.sheet.show();
  }

  private draw(): void {
    const { words, sheet, rate } = this;
    const on = rate !== null;
    const shown = megabytes(rate ?? this.last);
    sheet.body.innerHTML = `
      ${sheet.head(words.pace, words.paceClose)}
      <div class="li-rows">
        <div class="li-row">
          <span class="li-what"><span class="li-name">${escape(words.paceOn)}</span><span class="li-said">${escape(words.paceOnSaid)}</span></span>
          <button class="li-switch" type="button" role="switch" aria-checked="${on}" aria-label="${escape(words.paceOn)}" data-pace-on><span class="switch-track" aria-hidden="true"><span class="switch-knob"></span></span></button>
        </div>
        <label class="li-row${on ? "" : " off"}">
          <span class="li-what"><span class="li-name">${escape(words.paceRate)}</span></span>
          <span class="li-value"><input class="li-number" name="rate" type="number" inputmode="decimal" min="${LEAST_MB}" max="${MOST_MB}" step="0.1" value="${shown}"${on ? "" : " disabled"}><span class="li-unit">${escape(words.paceUnit)}</span></span>
        </label>
      </div>
      <p class="sheet-note" role="alert" hidden></p>
      <footer class="sheet-foot"><span></span><button class="sheet-go" type="button" data-done>${escape(words.paceDone)}</button></footer>`;
  }

  /** A rate typed: kept when it is within its bounds, said otherwise. */
  private typed(field: HTMLInputElement): void {
    const value = Number(field.value);
    if (!Number.isFinite(value) || value < LEAST_MB || value > MOST_MB) {
      this.say(this.words.paceRange(LEAST_MB, MOST_MB), null);
      return;
    }
    void this.keep(Math.round(value * MEGABYTE));
  }

  /** Keeps `rate` with the sheet held still, and draws the rate as the
   *  server answers it. */
  private async keep(rate: number | null): Promise<void> {
    const { sheet, opening } = this;
    if (!opening || sheet.busy) return;
    const controls = [...sheet.body.querySelectorAll<HTMLInputElement | HTMLButtonElement>("input, button:not(.sheet-close)")];
    sheet.busy = true;
    for (const control of controls) control.disabled = true;
    sheet.body.querySelector<HTMLElement>(".sheet-note")!.hidden = true;
    try {
      this.rate = await opening.set(rate);
      if (this.rate !== null) this.last = this.rate;
      sheet.busy = false;
      redrawKeepingFocus(sheet.body, () => this.draw());
    } catch (error) {
      sheet.busy = false;
      redrawKeepingFocus(sheet.body, () => this.draw());
      const why = error instanceof Error ? error.message : String(error);
      this.say(this.words.paceFailed(why), why);
    }
  }

  private say(text: string, detail: string | null): void {
    const note = this.sheet.body.querySelector<HTMLElement>(".sheet-note")!;
    note.textContent = text;
    note.title = detail ?? "";
    note.hidden = false;
  }
}

/** Bytes a second as megabytes, to a tenth. */
const megabytes = (rate: number): string => {
  const value = Math.round(rate / (MEGABYTE / 10)) / 10;
  return Number.isInteger(value) ? String(value) : value.toFixed(1);
};
