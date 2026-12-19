import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import {
  agentPicker, foldInPicker, kindOf, machineKey, markOf, pickerKinds, programName,
  type PickerKind, type PickerMachine, type PickerWords,
} from "./agent-picker";
import { remember, remembered } from "./new-drafts";
import { link } from "./places";
import { whenNear } from "./read-on";
import type { NewTalkWords } from "./words";
import "./agent-panel.css";

const PAGE = 120;

/** Program navigation, search and results have separate lifetimes. Browsing
 * another program must not change the draft's selected login or model. */
export class AgentPanel {
  readonly element = document.createElement("div");
  private readonly field: HTMLInputElement;
  private readonly clear: HTMLButtonElement;
  private readonly list: HTMLElement;
  private readonly programs: HTMLButtonElement[];
  private readonly manage: HTMLAnchorElement;
  private readonly folds = rememberedFolds();
  private readonly words: PickerWords;
  private machines: PickerMachine[] = [];
  private now = 0;
  private accounts = "";
  private reach = PAGE;
  private inside = new Map<string, number>();
  private html = "";
  private unwatch = () => {};
  private kind: PickerKind;

  constructor(words: NewTalkWords, selected: string | null) {
    this.kind = kindOf(selected ?? remembered("agent"));
    this.words = {
      english: words.english,
      holds: { mine: words.mine, shared: words.others(true), others: words.others(false), assist: words.assisting },
      agent: words.agent, noneOf: words.noneOf, noMachine: words.noMachine, token: words.token,
      onCredits: words.onCredits, reset: words.limitReset, personSub: words.personSub,
    };
    const { element } = this;
    const en = words.english;
    const programs = pickerKinds.map((kind) =>
      `<button type="button" class="picker-kind" role="radio" data-choice="kind" data-value="${kind}">
        ${glyph(markOf(kind), 20)}<span>${programName(kind)}</span><span class="picker-count" aria-hidden="true"></span>
      </button>`).join("");
    element.className = "agent-chooser";
    element.innerHTML = `<div class="agent-rail">
      <div class="picker-head"><span>${escape(words.agent)}</span><span>${en ? "Available" : "可选"}</span></div>
      <div class="agent-programs" role="radiogroup" aria-label="${escape(words.agent)}">${programs}</div>
      <a class="picker-manage">${glyph("settings", 16)}${en ? "Manage logins" : "管理登录"}</a>
    </div>
    <div class="picker-search">${glyph("search", 17)}
      <input class="agent-filter" type="search" aria-label="${escape(words.narrow)}" placeholder="${escape(words.narrow)}" autocomplete="off" spellcheck="false">
      <button type="button" class="icon-button" data-clear aria-label="${en ? "Clear search" : "清除搜索"}" hidden>${glyph("close", 15)}</button>
    </div>
    <div class="agent-list scroller"></div>`;
    this.programs = [...element.querySelectorAll<HTMLButtonElement>(".picker-kind")];
    this.list = element.querySelector(".agent-list")!;
    this.manage = element.querySelector(".picker-manage")!;
    this.field = element.querySelector(".agent-filter")!;
    this.clear = element.querySelector("[data-clear]")!;
    this.field.oninput = () => this.filter();
    this.clear.onclick = () => {
      this.field.value = "";
      this.filter();
      this.field.focus({ preventScroll: true });
    };
    this.field.onkeydown = (e) => {
      if (e.isComposing || (e.key !== "ArrowDown" && e.key !== "Enter")) return;
      e.preventDefault();
      const hits = this.list.querySelectorAll<HTMLButtonElement>(".agent-row:enabled:not([inert] *)");
      if (e.key === "Enter" && hits.length === 1 && !this.list.querySelector(".read-on") && this.field.value.trim()) hits[0]?.click();
      else hits[0]?.focus();
    };
    for (const [index, button] of this.programs.entries()) {
      button.onclick = () => this.select(kindOf(button.dataset.value));
      button.onkeydown = (event) => {
        const delta = ["ArrowRight", "ArrowDown"].includes(event.key) ? 1 : ["ArrowLeft", "ArrowUp"].includes(event.key) ? -1 : 0;
        if (!delta && event.key !== "Home" && event.key !== "End") return;
        event.preventDefault();
        const count = this.programs.length;
        const next = delta ? (index + delta + count) % count : event.key === "Home" ? 0 : count - 1;
        this.programs[next]?.focus({ preventScroll: true });
        this.programs[next]?.click();
      };
    }
    this.list.addEventListener("click", (event) => {
      const head = (event.target as Element).closest<HTMLButtonElement>("button[data-choice=fold]");
      if (head) this.toggle(head.dataset.value!, head.getAttribute("aria-expanded") !== "true");
    });
  }

  update(machines: PickerMachine[], now: number, accounts: string): void {
    const first = !this.html;
    this.machines = machines;
    const own = machines.find((m) => m.hold === "mine" && m.online !== false);
    const target = own ?? machines.find((m) => m.hold === "mine" || m.hold === "shared");
    this.manage.href = link({ kind: "agents", machine: target?.written ?? null });
    if (first) {
      const chosen = machines.find((m) => m.rows.some((row) => row.chosen));
      if (chosen) {
        this.folds.set(machineKey(chosen.written), true);
        if (chosen.owner) this.folds.set(`person:${chosen.owner}`, true);
      }
    }
    this.now = now;
    this.accounts = accounts;
    this.draw();
    if (first) this.reveal();
  }

  destroy(): void {
    this.unwatch();
    this.element.remove();
  }

  private reveal(): void {
    this.list.scrollTop = 0;
    this.list.querySelector(".agent-row.chosen")?.scrollIntoView({ block: "nearest" });
  }

  private select(kind: PickerKind): void {
    if (this.kind === kind) return;
    this.kind = kind;
    this.reach = PAGE;
    this.draw();
    this.reveal();
  }

  private filter(): void {
    this.clear.hidden = !this.field.value;
    this.reach = PAGE;
    this.draw();
    this.list.scrollTop = 0;
  }

  private rows(): string {
    const result = agentPicker(this.machines, this.words, {
      now: this.now, kind: this.kind, open: (key, byDefault) => this.folds.get(key) ?? byDefault,
      query: this.field.value.trim().toLowerCase(), reach: this.reach,
    });
    this.inside = result.inside;
    return result.html + this.accounts;
  }

  private draw(): void {
    for (const button of this.programs) {
      const kind = button.dataset.value!;
      const active = this.kind === kind;
      let available = 0;
      for (const machine of this.machines) {
        for (const row of machine.rows) if (row.agent === kind && row.startable) available++;
      }
      const label = this.words.english ? `${available} available` : `可选 ${available} 个登录`;
      button.setAttribute("aria-label", `${programName(kind)}　${label}`);
      button.setAttribute("aria-checked", String(active));
      button.tabIndex = active ? 0 : -1;
      const count = button.querySelector(".picker-count")!;
      if (count.textContent !== String(available)) count.textContent = String(available);
    }
    const html = this.rows();
    if (this.html === html) return;
    const held = document.activeElement;
    const focus = held instanceof HTMLButtonElement && this.list.contains(held) ? held.dataset : null;
    const top = this.list.scrollTop;
    this.html = html;
    this.list.innerHTML = html;
    this.element.classList.toggle("no-logins", !this.field.value && !!this.list.querySelector(".agent-none"));
    this.list.scrollTop = top;
    if (focus) {
      const same = [...this.list.querySelectorAll<HTMLButtonElement>("[data-choice]")].find(
        (button) => button.dataset.choice === focus.choice && button.dataset.value === focus.value,
      );
      same?.focus({ preventScroll: true });
    }
    this.unwatch();
    this.unwatch = whenNear(this.list, this.list, () => {
      if (!this.element.isConnected) return;
      this.reach += PAGE;
      this.draw();
    });
  }

  private toggle(key: string, open: boolean): void {
    this.folds.set(key, open);
    remember("pickerFolds", JSON.stringify([...this.folds]));
    if (open) this.reach += this.inside.get(key) ?? 0;
    this.html = this.rows();
    if (open) fillFold(this.list, key, this.html);
    foldInPicker(this.list, key, open);
  }
}

/** The machines and people the user opened or closed in the picker, as
 *  they left them last. */
function rememberedFolds(): Map<string, boolean> {
  try {
    const kept = JSON.parse(remembered("pickerFolds") ?? "[]") as unknown;
    return new Map(Array.isArray(kept) ? kept.filter((one): one is [string, boolean] => Array.isArray(one) && typeof one[0] === "string" && typeof one[1] === "boolean") : []);
  } catch {
    return new Map();
  }
}

/** Puts what is under the fold `key` in `html` under that fold as drawn in
 *  `root`, where nothing was drawn while it was folded. */
function fillFold(root: HTMLElement, key: string, html: string): void {
  const inner = [...root.querySelectorAll<HTMLElement>(".agent-fold")].find((one) => one.dataset.fold === key)?.querySelector<HTMLElement>(":scope > .agent-fold-inner");
  if (!inner || inner.childElementCount) return;
  const drawn = document.createElement("template");
  drawn.innerHTML = html;
  const fresh = [...drawn.content.querySelectorAll<HTMLElement>(".agent-fold")].find((one) => one.dataset.fold === key)?.querySelector<HTMLElement>(":scope > .agent-fold-inner");
  if (fresh) inner.replaceChildren(...fresh.childNodes);
}
