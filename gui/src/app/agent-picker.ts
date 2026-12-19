// The logins of one agent, grouped by how they are available to the
// current account. Keep the columns aligned across collapsible groups.
// Very long lists are materialized only as they come into view.

import { agentMark, glyph, type GlyphName } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import type { AgentFacts } from "../world/agents";
import { accountOf, windowsShort } from "./agent-homes";
import { readOn } from "./read-on";

export type PickerHold = "mine" | "shared" | "others" | "assist";

/** Which agent's logins the table shows. */
export type PickerKind = "codex" | "claude" | "antigravity";

/** The agents a new conversation can go to, in the order they are offered. */
export const pickerKinds: readonly PickerKind[] = ["codex", "claude", "antigravity"];

/** The kind a remembered or chosen word names; Codex for one it does not. */
export const kindOf = (word: string | null | undefined): PickerKind =>
  pickerKinds.find((kind) => kind === word) ?? "codex";

/** One machine as the picker shows it. */
export interface PickerMachine {
  hold: PickerHold;
  written: string;
  /** Whose it is, where it is another person's. */
  owner: string | null;
  /** What kind of computer it is, for its icon. */
  form: "desktop" | "laptop" | "server";
  online: boolean | null;
  /** What follows its name: this computer, offline, whom it assists from. */
  notes: string[];
  rows: PickerRow[];
}

/** One login on a machine. */
export interface PickerRow {
  key: string;
  agent: string;
  facts: AgentFacts | null;
  /** Who is logged in, as the row names it. */
  who: string | null;
  /** Why it cannot begin, or what is not known of it yet. */
  note: string | null;
  /** What it lacks though it can begin: the user's consent for Claude. */
  caution: string | null;
  startable: boolean;
  chosen: boolean;
}

export interface PickerWords {
  english: boolean;
  holds: Record<PickerHold, string>;
  agent: string;
  /** Where none of the user's machines has a login of this agent. */
  noneOf(agent: string): string;
  noMachine: string;
  token: string;
  onCredits: string;
  /** A usage window past the reset it was read before. */
  reset: string;
  /** A person's row: how many machines, how many logins. */
  personSub(machines: number, logins: number): string;
}

/** What the viewer set: which agent, which machines and people are open,
 *  and what is typed to narrow the table to, lower-cased. */
export interface PickerView {
  now: number;
  kind: PickerKind;
  open(key: string, byDefault: boolean): boolean;
  query?: string;
  /** At most how many rows are drawn, a person's, a machine's or a login's
   *  alike; the rest wait under a mark at the end (`read-on.ts`). Every row
   *  when absent. */
  reach?: number;
}

/** The table drawn, and how many rows each person's opens onto. */
export interface PickerDrawn {
  html: string;
  /** By a person's key: the rows of their machines and logins, drawn as
   *  the person is opened. */
  inside: Map<string, number>;
}

/** The rows a drawing may still take, and whether any were left out. */
class Budget {
  private left: number;
  cut = false;

  constructor(reach: number | undefined) {
    this.left = reach ?? Infinity;
  }

  /** Takes the next row: whether it is drawn. */
  take(): boolean {
    if (this.left <= 0) {
      this.cut = true;
      return false;
    }
    this.left -= 1;
    return true;
  }
}

const HOLDS: PickerHold[] = ["mine", "shared", "others", "assist"];

/** A person whose machines are shared with the user opens by itself up to
 *  this many logins; a member an administrator oversees waits closed. */
const OPEN_PERSON = 6;

const programNames: Record<string, string> = { codex: "Codex", claude: "Claude", antigravity: "Antigravity" };
export const programName = (agent: string) => programNames[agent] ?? agent;
export const markOf = (agent: string): GlyphName => agentMark(agent);

/** The key a machine's row opens and closes by. */
export const machineKey = (written: string) => `machine:${written}`;

export function agentPicker(machines: PickerMachine[], words: PickerWords, view: PickerView): PickerDrawn {
  // Only this agent's logins; a machine with none of them is not listed.
  const kept = machines
    .map((machine) => ({ ...machine, rows: machine.rows.filter((row) => row.agent === view.kind) }))
    .filter((machine) => machine.rows.length);
  // Narrowed, a machine whose name or owner holds what is typed keeps all
  // its logins, any other the logins whose account or plan holds it; all
  // of it open.
  const query = view.query ?? "";
  const shown = query
    ? kept.flatMap((machine) => {
        const named = machine.written.toLowerCase().includes(query) || (machine.owner ?? "").toLowerCase().includes(query);
        const rows = named ? machine.rows : machine.rows.filter((row) => rowFind(row, words).includes(query));
        return rows.length ? [{ ...machine, rows }] : [];
      })
    : kept;
  if (query) view = { ...view, open: () => true };
  const budget = new Budget(view.reach);
  const inside = new Map<string, number>();
  const body = HOLDS.map((hold) => {
    const held = shown.filter((machine) => machine.hold === hold);
    if (!held.length) return "";
    const people = hold === "shared" || hold === "others";
    const rows = people ? persons(held, hold === "shared", words, view, budget, inside) : held.map((machine) => machineRows(machine, 0, words, view, budget)).join("");
    const metered = held.some((m) => m.rows.some((row) => !row.note && row.facts?.limits?.kind === "known" && row.facts.limits.value.windows.length));
    const usage = metered ? `<span>${words.english ? "Usage" : "已用额度"}</span>` : "";
    return rows ? `<div class="agent-hold"><h3 class="agent-group">${escape(words.holds[hold])}${usage}</h3>${rows}</div>` : "";
  }).join("");
  const none = query ? (words.english ? "No matching logins" : "没有匹配的登录")
    : machines.length ? words.noneOf(programName(view.kind)) : words.noMachine;
  const more = budget.cut ? readOn : "";
  const help = !query && !body ? `<span>${words.english
    ? "Check the login and turn on its Workbench."
    : "请检查登录，并为它开启工作台。"}</span>` : "";
  return { html: `<div class="agent-picker" role="radiogroup" aria-label="${escape(words.agent)}">${body || `<p class="agent-none">${escape(none)}${help}</p>`}${more}</div>`, inside };
}

/** A row that opens and closes what is under it, and what is under it. */
function fold(key: string, open: boolean, head: string, inside: string, depth: number, className: string): string {
  const at = depth ? ` style="--depth:${depth}"` : "";
  return `<button type="button" class="${className}${open ? " open" : ""}" data-choice="fold" data-value="${escape(key)}" aria-expanded="${open}"${at}>${head}<span class="agent-arrow" aria-hidden="true">${glyph("chevron", 14)}</span></button><div class="agent-fold${open ? "" : " shut"}" data-fold="${escape(key)}"${open ? "" : " inert"}><div class="agent-fold-inner">${inside}</div></div>`;
}

/** Other people's machines: a row a person, opening onto theirs. A person
 *  holding the login chosen is open, so the choice is in sight. */
function persons(held: PickerMachine[], shared: boolean, words: PickerWords, view: PickerView, budget: Budget, inside: Map<string, number>): string {
  const owners = new Map<string, PickerMachine[]>();
  for (const machine of held) {
    const theirs = owners.get(machine.owner ?? "");
    if (theirs) theirs.push(machine);
    else owners.set(machine.owner ?? "", [machine]);
  }
  return [...owners]
    .map(([owner, theirs]) => {
      const key = `person:${owner}`;
      // A machine's row, and its logins' where it is there to begin on.
      inside.set(key, theirs.reduce((sum, machine) => sum + 1 + (machine.online === false ? 0 : machine.rows.length), 0));
      if (!budget.take()) return "";
      const logins = theirs.reduce((sum, machine) => sum + machine.rows.length, 0);
      const chosen = theirs.some((machine) => machine.rows.some((row) => row.chosen));
      const open = view.open(key, chosen || (shared && logins <= OPEN_PERSON));
      const head = `<span class="agent-icon" aria-hidden="true"><span class="agent-face">${escape([...owner][0]?.toUpperCase() ?? "")}</span></span><span class="agent-machine-name">${escape(owner)}</span><span class="agent-machine-note">${escape(words.personSub(theirs.length, logins))}</span>`;
      // Folded, a person's machines are drawn as they are opened: a network's
      // administrator may hold thousands.
      const rows = open ? theirs.map((machine) => machineRows(machine, 1, words, view, budget)).join("") : "";
      return `<div class="agent-people">${fold(key, open, head, rows, 0, "agent-person")}</div>`;
    })
    .join("");
}

function machineRows(machine: PickerMachine, depth: number, words: PickerWords, view: PickerView, budget: Budget): string {
  if (!budget.take()) return "";
  const state = machine.online === false ? " offline" : machine.online === true ? " online" : "";
  const notes = machine.notes.map((note) => `<span class="agent-machine-note">${escape(note)}</span>`).join("");
  const head = `<span class="agent-icon" aria-hidden="true">${glyph(machine.form, 15)}</span><span class="agent-machine-name">${escape(machine.written)}</span>${notes}`;
  const host = (inner: string) => `<div class="agent-host">${inner}</div>`;
  // Away, it is its name alone: nothing under it can begin.
  if (machine.online === false) {
    const at = depth ? ` style="--depth:${depth}"` : "";
    return host(`<div class="agent-machine${state}"${at}>${head}</div>`);
  }
  const key = machineKey(machine.written);
  const open = view.open(key, true);
  const rows = machine.rows.map((row) => (budget.take() ? rowHtml(row, depth + 1, words, view.now) : "")).join("");
  return host(fold(key, open, head, rows, depth, `agent-machine${state}`));
}

/** A login's plan, as its row says it. */
function planOf(row: PickerRow, words: PickerWords): string | null {
  const facts = row.facts;
  const account = facts ? accountOf(facts) : { email: null, plan: null };
  const token = facts?.login.kind === "known" && facts.login.value.kind === "logged_in" && facts.login.value.method === "oauth_token";
  if (row.agent === "codex" && facts?.login.kind === "known" && facts.login.value.kind === "logged_in"
    && ["apiProvider", "apiKey"].includes(facts.login.value.method ?? "")) return "API";
  return account.plan ?? (token ? words.token : null);
}

/** What a login is found by: who is logged in, and the plan. */
function rowFind(row: PickerRow, words: PickerWords): string {
  const description = row.facts?.home?.found === "default" ? words.english ? "default login" : "默认登录" : "";
  return [row.who, planOf(row, words), description].filter(Boolean).join(" ").toLowerCase();
}

function rowHtml(row: PickerRow, depth: number, words: PickerWords, now: number): string {
  const name = programName(row.agent);
  const facts = row.facts;
  const plan = planOf(row, words);
  const windows = row.note ? [] : windowsShort(facts?.limits, now, row.agent);
  const credits = windows.some((win) => win.level === "spent") && facts?.limits?.kind === "known"
    && facts.limits.value.credits ? words.onCredits : null;
  const note = row.note ?? row.caution ?? credits;
  const who = row.who ?? name;
  const provider = row.agent === "antigravity" && facts?.limits?.kind === "known"
    ? [new Date(facts.limits.value.observed_at).toLocaleString(words.english ? "en-US" : "zh-CN"),
      words.english ? "Account identity unavailable" : "官方未提供账号标识"].join("  ") : "";
  const known = windows.map((win) => {
    const value = win.reset ? words.reset : win.percent;
    const when = win.at ? new Date(win.at) : null;
    const next = when && !win.reset && Number.isFinite(when.getTime())
      ? when.toLocaleString(words.english ? "en-US" : "zh-CN", {
          day: "numeric", month: "short", hour: "2-digit", minute: "2-digit", hourCycle: "h23",
        }) : "";
    const detail = next ? (words.english ? `Resets ${next}` : `${next} 重置`) : "";
    const title = [win.label, value, detail, provider].filter(Boolean).join("  ");
    return { title, content: `<span class="agent-limit ${win.level}" title="${escape(title)}">
      <span class="agent-limit-name">${escape(win.label)}</span>
      <span class="agent-limit-track"><i class="${win.width ? "" : "empty"}" style="width:${win.width}%"></i></span>
      <span class="agent-limit-used">${escape(value)}</span></span>` };
  });
  const empty = !known.length && !note ? (words.english ? "No reading" : "暂无读数") : "";
  const said = [name, who === name ? null : who, plan, ...known.map((one) => one.title), empty, note].filter(Boolean).join("　");
  const kind = row.note ? "" : row.caution ? " caution" : credits ? " credits" : "";
  const defaultHome = row.agent === "antigravity" && facts?.home?.found === "default" && who === ".gemini";
  const main = defaultHome ? (words.english ? "Default login" : "默认登录") : who;
  const extra = defaultHome ? who : plan;
  const extended = row.agent === "antigravity" || windows.length > 2 || windows.some((w) => w.label.length > 4);
  return `<button type="button" class="agent-row${row.chosen ? " chosen" : ""}" role="radio" aria-checked="${row.chosen}" aria-label="${escape(said)}" title="${escape(said)}" data-choice="pick" data-value="${escape(row.key)}" style="--depth:${depth}"${row.startable ? "" : " disabled"}>
    <span class="agent-row-lead">
      <span class="agent-row-who" dir="auto" title="${escape(who)}">${escape(main)}</span>
      ${extra ? `<span class="agent-row-plan${defaultHome ? " directory" : ""}">${escape(extra)}</span>` : ""}
    </span>
    ${known.length || empty ? `<span class="agent-row-limits${extended ? " grouped" : ""}">${known.map((one) => one.content).join("") || empty}</span>` : ""}
    ${note ? `<span class="agent-row-note${kind}">${escape(note)}</span>` : ""}
    <span class="agent-tick" aria-hidden="true">${row.chosen ? glyph("check", 16) : ""}</span>
  </button>`;
}

/** Opens or closes one row's machines or logins where it is drawn: what is
 *  under it slides in or out. */
export function foldInPicker(root: HTMLElement, key: string, open: boolean): void {
  const head = [...root.querySelectorAll<HTMLElement>("[data-choice='fold']")].find((one) => one.dataset.value === key);
  const body = [...root.querySelectorAll<HTMLElement>(".agent-fold")].find((one) => one.dataset.fold === key);
  if (!head || !body) return;
  head.setAttribute("aria-expanded", String(open));
  head.classList.toggle("open", open);
  body.classList.toggle("shut", !open);
  body.inert = !open && !root.querySelector(".agent-picker.narrowing");
}
