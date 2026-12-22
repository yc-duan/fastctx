// Edit an existing login from a machine, including when it is offline.

import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import { managesOf, type AccountChange, type AssistSeen } from "../world/accounts";
import { t } from "../labels";
import { accountProblem } from "./account-writes";
import { wholeDollars } from "../world/money";
import type { AccessWords, EndAssistWords } from "./account-words";
import { Confirm, Sheet } from "./confirm";
import { redrawKeepingFocus } from "./focus";
import { NameSuggest } from "./name-suggest";
import { WhenPicker } from "./when";

const accountRule = "[a-z][a-z0-9\\-]{0,63}";

/** What an assistance allows: until when (none: no end), what may be spent
 *  of the login a day and a week, in dollars (none: no limit), the share
 *  of the login's own five-hour window, in percent, past which it assists
 *  no one (none: no limit), and the most turns the login runs at once
 *  (none: as the vendor's rate limits allow). */
export interface Terms {
  until: Date | null;
  daily: number | null;
  weekly: number | null;
  share: number | null;
  fiveHour: number | null;
  turns: number | null;
}

/** One account the login assists, on its terms. */
export interface Assistance {
  source: AssistSeen;
  to: string;
  /** Its grants, as the hub gave them (`AssistSeen::grants`). */
  grants: string[];
  until: string | null;
  daily: number | null;
  weekly: number | null;
  fiveHour: number | null;
  turns: number | null;
}

/** Lets the login assist `to` on `terms`, or no longer when there are
 *  none; answers the assistances as they are then. */
export type Assist = (to: string, terms: Terms | null, source?: AssistSeen) => Promise<Assistance[]>;

/** What the sheet opens on. */
export interface AssistOpening {
  title: string;
  assistances: Assistance[];
  assist: Assist;
  limits(entries: AssistSeen[], fiveStop: number | null, turns: number | null): Promise<Assistance[]>;
  /** The assistance opened to be changed at once. */
  editing?: string | null;
  /** Existing subscription grants can be edited without a live inventory. */
  subscription?: boolean;
  costs: boolean;
  /** The accounts listed as one is typed. */
  names: string[];
}

const dollars = (micro: number | undefined) => (micro ? micro / 1_000_000 : null);

/** The accounts `agent`'s login `home` on `machine` assists, among a hub's
 *  assistances; `home` is none for the agent's default login there. */
export function assistancesIn(assists: AssistSeen[], machine: string, agent: string, home: string | null): Assistance[] {
  return assists
    .filter((assist) => assist.machine === machine && assist.agent === agent && (assist.home ?? null) === home)
    .map((assist) => ({ source: assist, to: assist.account, grants: assist.grants ?? [], until: assist.until ?? null, daily: dollars(assist.daily), weekly: dollars(assist.weekly), fiveHour: assist.five_hour ?? null, turns: assist.turns ?? null }));
}

/** Asks once, then ends the assistance of `to` for good: what was born
 *  under it is deleted, and nothing is undone (the user, 2026-11-20:
 *  「「结束协助」直接删数据，同时去掉撤销，改成弹确认框」). */
export function endAssist(
  confirm: Confirm,
  words: EndAssistWords,
  to: string,
  shown: string[],
  act: () => Promise<void>,
  done: () => void,
): () => void {
  // Never unbound: an assistance whose grants are not at hand here is not
  // ended for good, lest one given again since be taken for it.
  const bound = () => (shown.length ? act() : Promise.reject(new Error(words.endAssistStale)));
  return confirm.question({ title: words.endAssistTitle(to), what: words.endAssistWhat(to), go: words.endAssistGo, act: bound, done });
}

/** The change that has the login assist `to` on `terms`, or no longer. */
export function assistChange(machine: string, agent: string, home: string | null, to: string, terms: Terms | null, shown: string[] = []): AccountChange {
  return {
    change: "assist",
    machine,
    to,
    agent,
    ...(home ? { home } : {}),
    assisting: !!terms,
    // Ended for good: what was born under it is deleted (`endAssist`), the
    // assistance as it was shown as that was asked.
    ...(terms ? {} : { purge: true }),
    ...(shown.length ? { shown } : {}),
    ...(terms?.share != null ? { share: terms.share } : {}),
    ...(terms?.until ? { until: terms.until.toISOString() } : {}),
    ...(terms?.weekly ? { weekly: Math.round(terms.weekly * 1_000_000) } : {}),
    ...(terms?.daily ? { daily: Math.round(terms.daily * 1_000_000) } : {}),
    ...(terms?.fiveHour ? { five_hour: terms.fiveHour } : {}),
    ...(terms?.turns ? { turns: terms.turns } : {}),
  };
}

/** What is being changed: one assistance, with the picker its deadline is
 *  changed in and its amounts as they were, or the login's five-hour share,
 *  or its turns at once. */
type Editing =
  | { kind: "one"; to: string; picker: WhenPicker; daily: string; weekly: string }
  | { kind: "window"; share: string }
  | { kind: "turns"; turns: string }
  | null;

export class AssistSheet {
  private readonly sheet = new Sheet("device-sheet assist-sheet");
  /** Asks before an assistance is ended for good (`endAssist`). */
  private readonly ending: Confirm;
  private opening!: AssistOpening;
  private assistances: Assistance[] = [];
  /** The share of its five-hour window the login lends at most, which every
   *  assistance it gives carries; kept here for the next one while it
   *  assists no one. */
  private fiveHour: number | null = null;
  /** The most turns the login runs at once, kept the same way. */
  private turns: number | null = null;
  /** The deadline for the next one assisted. */
  private fresh: WhenPicker;
  private editing: Editing = null;
  private readonly suggest: NameSuggest;
  private cancelEnd: (() => void) | undefined;
  private freshAmounts = { daily: "", weekly: "" };

  constructor(private readonly words: AccessWords) {
    this.ending = new Confirm(words);
    this.fresh = new WhenPicker(words.when, null);
    this.suggest = new NameSuggest(words.assistNames);
    this.sheet.body.tabIndex = -1;
    this.sheet.body.addEventListener("click", (event) => {
      const button = (event.target as HTMLElement).closest<HTMLButtonElement>("button");
      if (!button || button.disabled) return;
      if (button.dataset.takeBack) {
        const to = button.dataset.takeBack;
        const shown = this.assistances.find((one) => one.to === to)?.grants ?? [];
        this.cancelEnd = endAssist(this.ending, words, to, shown, () => this.change(to, null), () => {});
      }
      else if (button.dataset.change) this.edit(button.dataset.change);
      else if (button.hasAttribute("data-window")) this.editWindow();
      else if (button.hasAttribute("data-turns")) this.editTurns();
      else if (button.dataset.save) this.save();
      else if (button.hasAttribute("data-cancel")) this.edit(null);
    });
    // The Fable limit under the weekly field follows what is typed there.
    this.sheet.body.addEventListener("input", (event) => {
      const input = event.target;
      if (!(input instanceof HTMLInputElement) || input.name !== "weekly") return;
      const line = input.closest("label")?.querySelector<HTMLElement>("[data-fable]");
      if (line) line.textContent = this.fableOf(input.value, line.dataset.fable === "share");
    });
    this.sheet.body.addEventListener("submit", (event) => {
      event.preventDefault();
      if (this.editing) return this.save();
      const to = this.sheet.body.querySelector<HTMLInputElement>("[name=to]")!.value.trim();
      if (this.assistances.some((one) => one.to === to)) return this.edit(to);
      const amounts = this.amounts(".assist-new");
      if (amounts && to) void this.change(to, { until: this.fresh.value, ...amounts, fiveHour: this.fiveHour, turns: this.turns });
    });
  }

  /** Opens the sheet on whom the login assists now. */
  open(opening: AssistOpening): void {
    this.opening = opening;
    this.freshAmounts = { daily: "", weekly: "" };
    this.assistances = opening.assistances;
    this.fiveHour = shareOf(opening.assistances);
    this.turns = turnsOf(opening.assistances);
    this.fresh = new WhenPicker(this.words.when, null);
    this.editing = null;
    this.sheet.body.innerHTML = "";
    const editing = opening.editing;
    if (editing && opening.assistances.some((one) => one.to === editing)) this.edit(editing);
    else this.draw();
    this.sheet.show();
    const opened = this.editing as Editing;
    if (opened?.kind === "one") {
      opened.picker.reveal();
      // Nothing is typed first: the sheet itself holds the focus, and no
      // button wears a ring it was never pressed for.
      this.sheet.body.focus({ preventScroll: true });
    } else this.sheet.body.querySelector<HTMLInputElement>("[name=to]")?.focus();
  }

  dismiss(): void {
    this.cancelEnd?.();
    this.sheet.dismiss();
  }

  private edit(to: string | null): void {
    const found = this.assistances.find((one) => one.to === to);
    this.editing = found
      ? { kind: "one", to: found.to, picker: new WhenPicker(this.words.when, found.until ? new Date(found.until) : null), daily: found.daily ? String(found.daily) : "", weekly: String(found.source.share ?? found.weekly ?? "") }
      : null;
    redrawKeepingFocus(this.sheet.body, () => this.draw());
    if (this.editing?.kind === "one") this.editing.picker.reveal();
  }

  private editWindow(): void {
    this.editing = { kind: "window", share: this.fiveHour ? String(this.fiveHour) : "" };
    redrawKeepingFocus(this.sheet.body, () => this.draw());
    const field = this.sheet.body.querySelector<HTMLInputElement>("[name=five-hour]");
    field?.focus();
    field?.select();
  }

  private editTurns(): void {
    this.editing = { kind: "turns", turns: this.turns ? String(this.turns) : "" };
    redrawKeepingFocus(this.sheet.body, () => this.draw());
    const field = this.sheet.body.querySelector<HTMLInputElement>("[name=turns]");
    field?.focus();
    field?.select();
  }

  private save(): void {
    const editing = this.editing;
    if (editing?.kind === "window") {
      const share = shareTyped(this.sheet.body.querySelector<HTMLInputElement>("[name=five-hour]")?.value ?? editing.share);
      if (share === undefined) return this.say(this.words.fiveHourBad);
      return void this.setLogin({ fiveHour: share });
    }
    if (editing?.kind === "turns") {
      const turns = turnsTyped(this.sheet.body.querySelector<HTMLInputElement>("[name=turns]")?.value ?? editing.turns);
      if (turns === undefined) return this.say(this.words.turnsBad);
      return void this.setLogin({ turns });
    }
    if (editing?.kind !== "one") return;
    const amounts = this.amounts(".assist-edit", this.assistances.find((one) => one.to === editing.to)?.source);
    if (amounts) void this.change(editing.to, { until: editing.picker.value, ...amounts, fiveHour: this.fiveHour, turns: this.turns });
  }

  /** The amounts typed under `within`, or none when one is not an amount,
   *  said beside the sheet's foot. */
  private amounts(within: string, source?: AssistSeen): Pick<Terms, "daily" | "weekly" | "share"> | null {
    if (!this.opening.costs) return { daily: null, weekly: null, share: null };
    const typed = (name: string) => this.sheet.body.querySelector<HTMLInputElement>(`${within} [name=${name}]`)?.value ?? "";
    const daily = amountOf(typed("daily"));
    if (daily === undefined) {
      this.say(this.words.dailyBad);
      return null;
    }
    if (legacy(source)) {
      const weekly = amountOf(typed("weekly"));
      if (weekly === undefined) {
        this.say(this.words.weeklyBad);
        return null;
      }
      return { daily, weekly, share: null };
    }
    const share = shareTyped(typed("weekly"));
    if (share === undefined || (share === null && !this.opening.subscription && !(source && managesOf(source)))) {
      this.say(t("每周份额请填 1 到 100 的整数。", "Enter a weekly share from 1 to 100."));
      return null;
    }
    if (this.opening.subscription) return { daily: null, weekly: null, share: share ?? (source?.share ? 0 : null) };
    // Keep the dollar counterpart for older readers, on the same basis
    // as other grants on this login.
    const reference = this.assistances.map((one) => one.source).find((row) => row.weekly && row.share);
    const perPercent = reference ? reference.weekly! / reference.share! : 30_000_000;
    const weekly = share === null ? null : share === source?.share && source.weekly ? dollars(source.weekly) : share * perPercent / 1_000_000;
    return { daily, weekly, share };
  }

  private draw(): void {
    const { words, sheet, editing, opening } = this;
    const now = new Date();
    const typed = sheet.body.querySelector<HTMLInputElement>("[name=to]")?.value ?? "";
    for (const key of ["daily", "weekly"] as const) {
      const input = sheet.body.querySelector<HTMLInputElement>(`.assist-new [name=${key}]`);
      if (input) this.freshAmounts[key] = input.value;
    }
    const rows = this.assistances
      .map((one) => {
        const until = one.until ? new Date(one.until) : null;
        const open = editing?.kind === "one" && editing.to === one.to;
        return `<li class="assist-row${open ? " editing" : ""}${opening.costs ? " costs" : ""}">
          <span class="give-who">${glyph("person", 14)}<span>${escape(one.to)}</span></span>
          <button class="assist-until${until ? "" : " none"}" type="button" data-change="${escape(one.to)}" title="${escape(words.changeUntil)}">${glyph("history", 14)}<span>${escape(until ? words.moment.until(until, now) : words.when.none)}</span></button>
          ${opening.costs ? this.amountsPill(one) : ""}
          <button class="text-button quiet-button" type="button" data-take-back="${escape(one.to)}">${escape(words.endAssist)}</button>
          ${
            open
              ? `<div class="assist-edit"><div class="assist-edit-when"></div>${opening.costs ? this.amountFields(editing.daily, editing.weekly, one.source) : ""}${this.acts()}</div>`
              : ""
          }
        </li>`;
      })
      .join("");
    sheet.body.innerHTML = `
      ${sheet.head(opening.title, words.close)}
      <p class="confirm-what">${escape(words.assistWhat)}</p>
      <p class="field-hint give-sees">${glyph("shield", 14)}<span>${escape(words.assistSees)}</span></p>
      ${this.windowLine()}
      ${this.turnsLine()}
      <section class="give-list">
        <h3 class="field-label">${escape(words.assisting)}</h3>
        ${rows ? `<ul class="assist-rows">${rows}</ul>` : `<p class="field-hint">${escape(words.nobodyYet)}</p>`}
      </section>
      ${
        // While anything is changed, the next one assisted waits.
        editing
          ? `<input type="hidden" name="to" value="${escape(typed)}">`
          : `<div class="assist-new">
        <label class="field"><span class="field-label">${escape(words.assistWho)}</span>
          <input name="to" autocomplete="off" spellcheck="false" autocapitalize="off" pattern="${accountRule}" placeholder="${escape(words.toHint)}" value="${escape(typed)}"></label>
        <div class="field assist-when"><span class="field-label">${escape(words.assistUntil)}</span></div>
        ${opening.costs ? this.amountFields(this.freshAmounts.daily, this.freshAmounts.weekly) : ""}
      </div>`
      }
      <p class="sheet-note" role="alert" hidden></p>
      ${editing ? "" : `<footer class="sheet-foot"><span></span><button class="sheet-go" type="submit">${escape(words.assistGo)}</button></footer>`}`;
    if (editing?.kind === "one") sheet.body.querySelector(".assist-edit-when")?.append(editing.picker.element);
    else if (!editing) {
      sheet.body.querySelector(".assist-when")!.append(this.fresh.element);
      this.fresh.reveal();
      // Those it assists already are not listed again.
      const field = sheet.body.querySelector<HTMLInputElement>(".assist-new [name=to]");
      if (field) this.suggest.attach(field, opening.names.filter((name) => !this.assistances.some((one) => one.to === name)));
    }
  }

  private windowLine(): string {
    const { words, editing, fiveHour } = this;
    const open = editing?.kind === "window";
    return `<section class="assist-window-line${open ? " editing" : ""}">
      <span class="field-label">${escape(words.fiveHour)}</span>
      <span></span>
      <button class="assist-until${fiveHour === null ? " none" : ""}" type="button" data-window title="${escape(words.fiveHourHint)}"><span>${escape(fiveHour === null ? words.fiveHourNone : words.fiveHourOf(fiveHour))}</span></button>
      ${
        open
          ? `<div class="assist-edit"><label class="field assist-amount" title="${escape(words.fiveHourHint)}">
          <span class="assist-amount-input"><input name="five-hour" inputmode="numeric" autocomplete="off" spellcheck="false" aria-label="${escape(words.fiveHour)}" placeholder="${escape(words.fiveHourNone)}" value="${escape(editing.share)}"><span class="assist-unit">%</span></span></label>${this.acts()}</div>`
          : ""
      }
    </section>`;
  }

  /** The most turns the login runs at once, pressed to change. */
  private turnsLine(): string {
    const { words, editing, turns } = this;
    const open = editing?.kind === "turns";
    return `<section class="assist-window-line assist-turns-line${open ? " editing" : ""}">
      <span class="field-label">${escape(words.turns)}</span>
      <span></span>
      <button class="assist-until${turns === null ? " none" : ""}" type="button" data-turns title="${escape(words.turnsHint)}"><span>${escape(turns === null ? words.turnsNone : words.turnsOf(turns))}</span></button>
      ${
        open
          ? `<div class="assist-edit"><label class="field assist-amount" title="${escape(words.turnsHint)}">
          <span class="assist-amount-input"><input name="turns" inputmode="numeric" autocomplete="off" spellcheck="false" aria-label="${escape(words.turns)}" placeholder="${escape(words.turnsNone)}" value="${escape(editing.turns)}"><span class="assist-unit">${escape(words.turnsUnit)}</span></span></label>${this.acts()}</div>`
          : ""
      }
    </section>`;
  }

  /** What one may spend a day and a week, pressed to change. */
  private amountsPill(one: Assistance): string {
    const { words } = this;
    const said = [
      managesOf(one.source) ? t("共管", "Manager") : "",
      one.daily ? words.dailyOf(wholeDollars(one.daily)) : "",
      one.source.share ? t(`每周 ${one.source.share}%`, `${one.source.share}% weekly`) : one.weekly ? words.weeklyOf(wholeDollars(one.weekly)) : "",
    ].filter(Boolean);
    const inside = said.length ? said.map((part) => `<span>${escape(part)}</span>`).join("") : `<span>${escape(words.noAllowance)}</span>`;
    return `<button class="assist-until assist-amounts-pill${said.length ? "" : " none"}" type="button" data-change="${escape(one.to)}" title="${escape(said.join(t("，", ", ")) || words.noAllowance)}">${inside}</button>`;
  }

  private amountFields(daily: string, weekly: string, source?: AssistSeen): string {
    const { words } = this;
    const share = !legacy(source);
    const label = share ? t("每周份额", "Weekly share") : words.weekly;
    const hint = share ? t("每周额度的百分比", "Percent of the weekly allowance") : words.weeklyHint;
    const dollar = '<span class="assist-unit">$</span>';
    const input = (name: string, value: string, percent: boolean) =>
      `<span class="assist-amount-input">${percent ? "" : dollar}<input name="${name}" inputmode="${percent ? "numeric" : "decimal"}" autocomplete="off" spellcheck="false" placeholder="${percent && !this.opening.subscription && !(source && managesOf(source)) ? "1–100" : escape(words.weeklyNone)}" value="${escape(value)}">${percent ? '<span class="assist-unit">%</span>' : ""}</span>`;
    if (this.opening.subscription) {
      return `<div class="assist-amounts"><label class="field assist-amount"><span class="field-label">${escape(label)}</span>${input("weekly", weekly, true)}
        <span class="field-hint">${t("留空表示不限额。共管身份可在智能体页调整。", "Leave blank for unlimited use. Change managers on the Agents page.")}</span></label></div>`;
    }
    return `<div class="assist-amounts">
      <label class="field assist-amount" title="${escape(words.dailyHint)}"><span class="field-label">${escape(words.daily)}</span>${input("daily", daily, false)}</label>
      <label class="field assist-amount" title="${escape(hint)}"><span class="field-label">${escape(label)}</span>${input("weekly", weekly, share)}
        <span class="field-hint assist-fable" data-fable="${share ? "share" : "amount"}">${escape(this.fableOf(weekly, share))}</span></label>
    </div>`;
  }

  private fableOf(weekly: string, share: boolean): string {
    if (share) {
      const value = shareTyped(weekly);
      return value ? t(`Fable 最多 ${value / 2}%`, `Fable up to ${value / 2}%`) : "";
    }
    const amount = amountOf(weekly);
    if (typeof amount !== "number") return "";
    const half = Math.round(amount * 50) / 100;
    return this.words.fableOf(`$${Number.isInteger(half) ? half : half.toFixed(2)}`);
  }

  private acts(): string {
    const { words } = this;
    return `<div class="assist-edit-acts"><button class="text-button quiet-button" type="button" data-cancel>${escape(words.cancel)}</button><button class="sheet-go" type="button" data-save="1">${escape(words.save)}</button></div>`;
  }

  /** Has the login assist `to` on `terms`, or no longer. */
  private async change(to: string, terms: Terms | null): Promise<void> {
    if (terms?.until && terms.until <= new Date()) return this.say(this.words.untilPassed);
    const wasNew = !!terms && !(this.editing?.kind === "one" && this.editing.to === to);
    const source = this.assistances.find((one) => one.to === to)?.source;
    await this.run(() => this.opening.assist(to, terms, source), wasNew, !terms);
  }

  /** Sets what holds for the whole login, the share of its five-hour
   *  window it lends at most or the turns it runs at once, on every
   *  assistance it gives; while it gives none, for the next one. */
  private async setLogin(change: { fiveHour?: number | null; turns?: number | null }): Promise<void> {
    const given = this.assistances;
    if (!given.length) {
      if (change.fiveHour !== undefined) this.fiveHour = change.fiveHour;
      if (change.turns !== undefined) this.turns = change.turns;
      this.edit(null);
      return;
    }
    const five = change.fiveHour === undefined ? this.fiveHour : change.fiveHour;
    const turns = change.turns === undefined ? this.turns : change.turns;
    await this.run(() => this.opening.limits(given.map((one) => one.source), five, turns), false);
  }

  /** Does `work` with the sheet held still, and draws what it answers. */
  private async run(work: () => Promise<Assistance[]>, wasNew: boolean, confirming = false): Promise<void> {
    const { sheet, words } = this;
    if (sheet.busy) return;
    const controls = [...sheet.body.querySelectorAll<HTMLInputElement | HTMLButtonElement>("input, button:not(.sheet-close)")];
    const opening = this.opening;
    const active = controls.filter((control) => !control.disabled);
    const submit = !confirming && sheet.body.querySelector<HTMLButtonElement>(".sheet-go");
    const original = submit ? submit.textContent : "";
    if (submit) submit.textContent = words.working;
    sheet.busy = true;
    for (const control of active) control.disabled = true;
    sheet.body.querySelector<HTMLElement>(".sheet-note")!.hidden = true;
    try {
      const changed = await work();
      if (opening !== this.opening || !sheet.dialog.open) return;
      this.assistances = changed;
      this.fiveHour = shareOf(this.assistances) ?? (this.assistances.length ? null : this.fiveHour);
      this.turns = turnsOf(this.assistances) ?? (this.assistances.length ? null : this.turns);
      sheet.busy = false;
      this.editing = null;
      if (wasNew) this.fresh = new WhenPicker(words.when, null);
      redrawKeepingFocus(sheet.body, () => this.draw());
      if (wasNew) {
        const field = sheet.body.querySelector<HTMLInputElement>("[name=to]")!;
        field.value = "";
        for (const amount of sheet.body.querySelectorAll<HTMLInputElement>(".assist-new .assist-amount input")) amount.value = "";
        field.focus();
      }
    } catch (error) {
      if (opening !== this.opening || !sheet.dialog.open) return;
      sheet.busy = false;
      if (submit) submit.textContent = original;
      for (const control of active) control.disabled = false;
      if (confirming) throw error;
      this.say(accountProblem(error, words.failed), error);
    }
  }

  private say(text: string, error?: unknown): void {
    const note = this.sheet.body.querySelector<HTMLElement>(".sheet-note")!;
    note.textContent = text;
    note.title = error instanceof Error ? error.message : error ? String(error) : "";
    note.hidden = false;
    note.scrollIntoView({ block: "nearest" });
  }
}

function legacy(source?: AssistSeen): boolean {
  return !!source && !source.share && !!(source.weekly || source.daily);
}

/** The share the login's assistances carry; they carry one alike. */
function shareOf(assistances: Assistance[]): number | null {
  return assistances.find((one) => one.fiveHour)?.fiveHour ?? null;
}

/** The turns at once the login's assistances carry; they carry one alike. */
function turnsOf(assistances: Assistance[]): number | null {
  return assistances.find((one) => one.turns)?.turns ?? null;
}

/** Turns as typed: a whole number from 1, none when empty, and undefined
 *  otherwise. */
function turnsTyped(text: string): number | null | undefined {
  const plain = text.replace(/\s/g, "");
  if (!plain) return null;
  const turns = Number(plain);
  return /^\d+$/.test(plain) && turns >= 1 && turns <= 1000 ? turns : undefined;
}

/** An amount as typed: dollars to the cent, none when empty, and undefined
 *  when it is no amount above zero. */
function amountOf(text: string): number | null | undefined {
  const plain = text.replace(/[$,，\s]/g, "").replace(/。/g, ".");
  if (!plain) return null;
  if (!/^\d+(\.\d+)?$/.test(plain)) return undefined;
  const amount = Math.round(Number(plain) * 100) / 100;
  return amount > 0 && Number.isFinite(amount) ? amount : undefined;
}

/** A share as typed: a whole percent from 1 to 100, none when empty, and
 *  undefined otherwise. */
function shareTyped(text: string): number | null | undefined {
  const plain = text.replace(/[%％\s]/g, "");
  if (!plain) return null;
  const share = Number(plain);
  return /^\d+$/.test(plain) && share >= 1 && share <= 100 ? share : undefined;
}
