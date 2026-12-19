// The account's MCP servers (`world-user-config.md`, MCP): one list across
// its machines, grouped by where each runs. A server a command starts sits
// under its machine, this computer first, and so does one a machine reaches
// for the sessions by its address (`fastctx_types::mcp_bridge`), with how it
// stands authorized; one each host reaches itself sits under 「网址」. Each says what it is on a quiet line and what its machine says
// of it; its 「⋯」 tries it, edits it, removes it. New ones are added by
// pasting the `mcpServers` JSON every tool writes, by filling in a form, or
// by importing what Claude Desktop, Claude Code and Cursor on a machine
// already have (`./mcp-sheet`, `./mcp-import`).

import { escape } from "../conversation/prose";
import { glyph } from "../conversation/glyphs";
import type { Login } from "../world/accounts";
import type { WorldNow } from "../world/bridge";
import type { Listed, Tested } from "../world/profile";
import { ActsMenu } from "./acts-menu";
import { pickables, type Pickable } from "./agent-machines";
import type { Confirm } from "./confirm";
import { McpAuthSheet } from "./mcp-auth-sheet";
import { McpImport } from "./mcp-import";
import { McpSheet } from "./mcp-sheet";
import { groups, machineOf, rank } from "./mcp-groups";
import { AccountChoice, type ProfileCalls } from "./profile-account";
import type { ProfileWords } from "./profile-words";
import { detailOf } from "./problem";
import type { Page } from "./shell";
import { effect } from "./signals";
import type { Store } from "./store";
import { waiting } from "./waiting";

export interface McpPageOptions {
  store: Store;
  words: ProfileWords;
  head(title: string, actions?: string): string;
  calls: ProfileCalls;
  confirm: Confirm;
  /** Says what is close by, to close a sheet. */
  close: string;
}

type State = { kind: "none" } | { kind: "reading" } | { kind: "failed"; detail: string } | { kind: "older" } | { kind: "ready"; servers: Listed[] };

type Trial = { kind: "running" } | { kind: "done"; tested: Tested; open: boolean } | { kind: "failed"; detail: string };

/** Number of tool names visible before expanding a test result. */
const TOOLS_SHOWN = 12;

let shared: ActsMenu | null = null;
function rowsMenu(): ActsMenu {
  shared ??= new ActsMenu();
  return shared;
}

export class McpPage implements Page {
  readonly element: HTMLElement;
  readonly title: string;
  private readonly body: HTMLElement;
  private readonly account: AccountChoice;
  private readonly stop: () => void;
  private readonly menu = rowsMenu();
  private readonly sheet: McpSheet;
  private readonly importing: McpImport;
  private readonly authorizing: McpAuthSheet;
  private state: State = { kind: "none" };
  private shownLogin: Login | null = null;
  private request = 0;
  private cancelQuestion: (() => void) | null = null;
  private trials = new Map<string, Trial>();
  private drawn = "";

  constructor(private readonly options: McpPageOptions) {
    const { words } = options;
    this.title = words.sections.mcp;
    this.account = new AccountChoice(words, (login) => void this.load(login));
    this.sheet = new McpSheet(words, options.close);
    this.importing = new McpImport(words, options.close);
    this.authorizing = new McpAuthSheet(words, options.close);
    this.element = document.createElement("div");
    this.element.className = "prof-page mcp-page";
    const actions = `<button class="text-button quiet-button mcp-head-act" type="button" data-import title="${escape(words.mcp.import)}">${glyph("save", 16)}<span>${escape(words.mcp.import)}</span></button><button class="text-button mcp-head-act mcp-add" type="button" data-add title="${escape(words.mcp.add)}">${glyph("plus", 16)}<span>${escape(words.mcp.add)}</span></button>`;
    this.element.innerHTML = `${options.head(`<h1 class="page-title">${escape(words.sections.mcp)}</h1><span class="prof-account-place"></span>`, actions)}
      <div class="prof-body scroller"></div>`;
    this.element.querySelector(".prof-account-place")!.replaceWith(this.account.element);
    this.body = this.element.querySelector<HTMLElement>(".prof-body")!;
    this.element.addEventListener("click", (event) => void this.click(event));
    this.stop = effect(() => {
      const world = options.store.world.get();
      this.account.draw(world);
      const login = this.account.chosen();
      if (login !== this.shownLogin) void this.load(login);
      else this.draw();
    });
  }

  leave(): void {
    this.stop();
    this.dismiss();
    this.account.leave();
  }

  private dismiss(): void {
    this.menu.close();
    this.sheet.dismiss();
    this.importing.dismiss();
    this.authorizing.dismiss();
    this.cancelQuestion?.();
    this.cancelQuestion = null;
  }

  private async load(login: Login | null): Promise<void> {
    const request = ++this.request;
    if (!login || login !== this.shownLogin || this.state.kind === "failed") {
      this.dismiss();
      this.trials.clear();
      this.shownLogin = login;
      this.state = { kind: login ? "reading" : "none" };
      this.draw();
    }
    if (!login) return;
    try {
      const [view, listed] = await Promise.all([this.options.calls.read(login.hubName, login.account), this.options.calls.mcp(login.hubName, login.account, { do: "list" })]);
      if (this.request !== request || !this.account.current(login)) return;
      this.state = !view.kept ? { kind: "older" } : listed.reply === "listed" ? { kind: "ready", servers: listed.servers } : { kind: "failed", detail: listed.reply };
    } catch (error) {
      if (this.request !== request || !this.account.current(login)) return;
      this.state = { kind: "failed", detail: detailOf(error) };
    }
    this.draw();
  }

  private reload(): void {
    const login = this.account.chosen();
    if (login) {
      this.trials.clear();
      void this.load(login);
    }
  }

  private draw(): void {
    const { words } = this.options;
    const world = this.options.store.world.peek();
    const state = this.state;
    const ready = state.kind === "ready";
    for (const button of this.element.querySelectorAll<HTMLButtonElement>(".mcp-head-act")) button.hidden = !ready || state.servers.length === 0;
    let html: string;
    switch (state.kind) {
      case "none":
        html = "";
        break;
      case "reading":
        html = waiting({ label: words.reading, shape: "rows", rows: 3 });
        break;
      case "failed":
        html = `<div class="mcp-retry prof-board" role="status">
          <p class="prof-quiet" title="${escape(state.detail)}">${escape(words.readFailed)}</p>
          <button type="button" class="text-button" data-retry>${escape(words.mcp.retry)}</button>
        </div>`;
        break;
      case "older":
        html = `<div class="prof-empty">${glyph("server", 40)}<p class="prof-quiet">${escape(words.olderHub)}</p></div>`;
        break;
      case "ready":
        html = state.servers.length
          ? groups(state.servers, world, words.mcp, (service, away, windows) => this.row(service, away, windows))
          : `<div class="prof-empty">${glyph("plug", 40)}<div class="prof-empty-acts"><button class="text-button quiet-button" type="button" data-import>${escape(words.mcp.import)}</button><button class="sheet-go" type="button" data-add>${escape(words.mcp.add)}</button></div></div>`;
        break;
    }
    if (html === this.drawn) return;
    const focus = document.activeElement;
    const active = focus instanceof HTMLElement && this.body.contains(focus) ? focus : null;
    const name = active?.closest<HTMLElement>("[data-name]")?.dataset.name;
    const action = ["check", "log", "more", "auth"].find((key) => active?.hasAttribute(`data-${key}`));
    this.drawn = html;
    this.body.innerHTML = html;
    if (name && action) {
      const row = this.body.querySelector<HTMLElement>(`[data-name="${CSS.escape(name)}"]`);
      row?.querySelector<HTMLButtonElement>(`[data-${action}]`)?.focus({ preventScroll: true });
    }
  }

  private row(listed: Listed, away: boolean, windows: boolean): string {
    const { words } = this.options;
    const server = listed.server;
    const trial = this.trials.get(listed.name);
    let detail = "";
    let tag = "";
    let hint = "";
    let kind = glyph(server.kind === "unknown" ? "plug" : "terminal", 16);
    if (server.kind === "remote") {
      kind = glyph("link", 16);
      detail = server.url;
      hint = words.mcp.remoteReaches;
    } else if (server.kind === "command") {
      const state = server.state;
      if (!away && state.state === "offline") tag = `<span class="mcp-tag">${escape(words.mcp.offline)}</span>`;
      else if (state.state === "missing") tag = `<span class="mcp-tag caution">${escape(words.mcp.missing)}</span>`;
      else if (state.state === "older") tag = `<span class="mcp-tag caution">${escape(words.mcp.older)}</span>`;
      else if (state.state === "failed") tag = `<span class="mcp-tag caution" title="${escape(state.problem)}">${escape(words.mcp.failed)}</span>`;
      if (windows) hint = words.mcp.sessionZero;
      const bridge = server.bridge;
      if (bridge) {
        kind = glyph("link", 16);
        detail = bridge.url;
        hint = words.mcp.bridged;
        if (bridge.auth === "needed") tag = `<button class="mcp-tag caution mcp-auth-tag" type="button" data-auth>${escape(words.mcp.needsAuth)}</button>`;
        else if (bridge.auth === "authorizing") tag = `<button class="mcp-tag mcp-auth-tag" type="button" data-auth><span class="pulse" aria-hidden="true"></span>${escape(words.mcp.authorizing)}</button>`;
        else if (bridge.auth === "authorized") tag = `<span class="mcp-tag">${escape(words.mcp.authorized)}</span>`;
      }
    }
    if (trial?.kind === "running") tag = `<span class="mcp-tag"><span class="pulse" aria-hidden="true"></span>${escape(words.mcp.testing)}</span>`;
    else if (trial?.kind === "done" && !trial.tested.problem) tag = `<span class="mcp-tag">${escape(trial.tested.tools.length ? words.mcp.tools(trial.tested.tools.length) : words.mcp.noTools)}</span>`;
    else if (trial?.kind === "done" || trial?.kind === "failed") tag = `<span class="mcp-tag wrong">${escape(words.mcp.didNotStart)}</span>`;
    const quiet = away || server.kind === "unknown";
    const result = this.trialResult(listed.name, trial);
    const test = quiet || server.kind === "command" && server.state.state !== "kept" ? "" :
      `<button type="button" class="mcp-check-now" data-check aria-label="${escape(words.mcp.test)} ${escape(listed.name)}" aria-disabled="${trial?.kind === "running"}">${escape(words.mcp.test)}</button>`;
    return `<li class="mcp-row${quiet ? " away" : ""}${detail ? "" : " bare"}${result ? " tried" : ""}" data-name="${escape(listed.name)}"${hint ? ` title="${escape(hint)}"` : ""}>
        <span class="mcp-kind">${kind}</span>
        <span class="mcp-service"><span class="mcp-name">${escape(listed.name)}</span><span class="mcp-detail">${escape(detail)}</span></span>
        ${tag}${test}
        <button class="mcp-more" type="button" data-more aria-haspopup="menu" aria-expanded="false" aria-label="${escape(words.mcp.more)} ${escape(listed.name)}" title="${escape(words.mcp.more)}">${glyph("more", 18)}</button>
        ${result}
      </li>`;
  }

  /** What trying a server found, in its own card under its name: its
   *  tools, or why it did not start and, opened, the end of what it wrote. */
  private trialResult(name: string, trial: Trial | undefined): string {
    const { words } = this.options;
    if (!trial || trial.kind === "running") return "";
    if (trial.kind === "failed") return `<div class="mcp-trial"><p class="mcp-trial-problem">${escape(trial.detail)}</p></div>`;
    const { tested } = trial;
    if (!tested.problem) {
      if (!tested.tools.length) return "";
      const rest = tested.tools.length - TOOLS_SHOWN;
      const shown = trial.open ? tested.tools : tested.tools.slice(0, TOOLS_SHOWN);
      const toggle = rest > 0 ? `<button type="button" class="mcp-tool-toggle" data-log="${escape(name)}" aria-expanded="${trial.open}">${escape(trial.open ? words.mcp.less : words.mcp.showAll(tested.tools.length))}</button>` : "";
      return `<div class="mcp-trial"><ul class="mcp-tools" aria-label="${escape(words.mcp.tools(tested.tools.length))}">${shown
        .map((tool) => `<li class="mcp-tool" title="${escape(tool)}">${escape(tool)}</li>`)
        .join("")}</ul>${toggle}</div>`;
    }
    return `<div class="mcp-trial"><p class="mcp-trial-problem">${escape(tested.problem)}</p>${
      tested.log ? `<button class="text-button quiet-button mcp-log-toggle" type="button" data-log="${escape(name)}" aria-expanded="${trial.open}">${escape(words.mcp.log)}${glyph("chevron", 12)}</button>` : ""
    }${trial.open && tested.log ? `<pre class="mcp-log">${escape(tested.log)}</pre>` : ""}</div>`;
  }

  private listedOf(name: string): Listed | null {
    return this.state.kind === "ready" ? (this.state.servers.find((one) => one.name === name) ?? null) : null;
  }

  private async click(event: MouseEvent): Promise<void> {
    const target = event.target as HTMLElement;
    const login = this.account.chosen();
    if (login && this.state.kind === "failed" && target.closest("[data-retry]")) return this.reload();
    if (!login || this.state.kind !== "ready") return;
    const taken = this.state.servers.map((one) => one.name);
    const world = this.options.store.world.peek();
    const on = target.closest<HTMLElement>("[data-add-on]");
    const authorize = (name: string) => this.authorize(login, name);
    if (on) {
      this.sheet.open({ mode: "add", machine: on.dataset.addOn!, taken, machines: placeable(world), calls: this.options.calls, login, done: () => this.reload(), authorize });
      return;
    }
    if (target.closest("[data-add]")) {
      this.sheet.open({ mode: "add", taken, machines: placeable(world), calls: this.options.calls, login, done: () => this.reload(), authorize });
      return;
    }
    if (target.closest("[data-import]")) {
      this.importing.open({ taken, machines: placeable(world), calls: this.options.calls, login, done: () => this.reload() });
      return;
    }
    const auth = target.closest<HTMLElement>("[data-auth]")?.closest<HTMLElement>("[data-name]")?.dataset.name;
    if (auth) {
      this.authorize(login, auth);
      return;
    }
    const log = target.closest<HTMLElement>("[data-log]");
    if (log) {
      const trial = this.trials.get(log.dataset.log!);
      if (trial?.kind === "done") trial.open = !trial.open;
      this.draw();
      return;
    }
    const check = target.closest<HTMLElement>("[data-check]")?.closest<HTMLElement>("[data-name]")?.dataset.name;
    if (check) return this.test(login, check);
    const more = target.closest<HTMLElement>("[data-more]");
    const name = more?.closest<HTMLElement>("[data-name]")?.dataset.name;
    if (!more || !name) return;
    const listed = this.listedOf(name);
    if (!listed) return;
    const { words } = this.options;
    // A command server's machine keeps its command to itself, and a bridged
    // one's what reaches the server: each is filled in anew, never shown.
    const editable = listed.server.kind === "remote" || (listed.server.kind === "command" && listed.server.state.state === "kept");
    const edit = listed.server.kind === "command" ? words.mcp.refill : words.mcp.edit;
    const bridge = listed.server.kind === "command" ? listed.server.bridge : undefined;
    const authorizes = bridge !== undefined && bridge.auth !== "none";
    this.menu.open(more, name, [
      { act: "test", icon: "tool", label: words.mcp.test },
      ...(authorizes ? [{ act: "authorize", icon: "key" as const, label: bridge.auth === "authorized" ? words.mcp.reauthorize : words.mcp.authorize }] : []),
      ...(editable ? [{ act: "edit", icon: "edit" as const, label: edit }] : []),
      { rule: true },
      { act: "remove", icon: "trash", label: words.mcp.remove, danger: true },
    ], (act) => {
      if (!this.account.current(login)) return;
      if (act === "test") void this.test(login, name);
      else if (act === "authorize") this.authorize(login, name);
      else if (act === "edit") this.edit(login, listed, taken, world);
      else if (act === "remove") this.remove(login, listed, world);
    });
  }

  private authorize(login: Login, name: string): void {
    this.authorizing.open({
      name,
      login,
      calls: this.options.calls,
      here: this.options.store.world.peek()?.here ?? null,
      done: () => this.reload(),
    });
  }

  private async test(login: Login, name: string): Promise<void> {
    if (this.trials.get(name)?.kind === "running") return;
    const trial: Trial = { kind: "running" };
    this.trials.set(name, trial);
    this.draw();
    try {
      const reply = await this.options.calls.mcp(login.hubName, login.account, { do: "test", name });
      if (this.trials.get(name) !== trial) return;
      if (reply.reply === "tested") {
        const { reply: _, ...tested } = reply;
        this.trials.set(name, { kind: "done", tested, open: false });
      }
      else this.trials.set(name, { kind: "failed", detail: reply.reply });
    } catch (error) {
      if (this.trials.get(name) !== trial) return;
      this.trials.set(name, { kind: "failed", detail: detailOf(error) });
    }
    this.draw();
  }

  private edit(login: Login, listed: Listed, taken: string[], world: WorldNow | null): void {
    const server = listed.server;
    if (server.kind === "remote") {
      const { kind: _, ...remote } = server;
      this.sheet.open({ mode: "edit", name: listed.name, server: { kind: "remote", ...remote }, taken, machines: placeable(world), calls: this.options.calls, login, done: () => this.reload() });
    } else if (server.kind === "command" && server.state.state === "kept" && server.bridge) {
      // What its machine says of it, its secrets but whether there are
      // any: those left empty stay as the machine keeps them.
      const said = server.bridge;
      const oauth = said.oauth
        ? { ...(said.oauth.client_id ? { client_id: said.oauth.client_id } : {}), ...(said.oauth.scope ? { scope: said.oauth.scope } : {}), ...(said.oauth.callback_port ? { callback_port: said.oauth.callback_port } : {}) }
        : null;
      const bridge = {
        kind: "bridge" as const,
        url: said.url,
        ...(said.transport ? { transport: said.transport } : {}),
        ...(said.headers?.length ? { headers: Object.fromEntries(said.headers.map((name) => [name, ""])) } : {}),
        ...(oauth ? { oauth } : {}),
      };
      const kept = { helper: !!said.helper, secret: !!said.oauth?.secret };
      this.sheet.open({ mode: "edit", name: listed.name, server: bridge, kept, machine: server.machine, taken, machines: placeable(world), calls: this.options.calls, login, done: () => this.reload(), authorize: (name) => this.authorize(login, name) });
    } else if (server.kind === "command" && server.state.state === "kept") {
      this.sheet.open({ mode: "edit", name: listed.name, server: { kind: "command", command: "" }, machine: server.machine, taken, machines: placeable(world), calls: this.options.calls, login, done: () => this.reload() });
    }
  }

  private remove(login: Login, listed: Listed, world: WorldNow | null): void {
    const { words } = this.options;
    const machine = listed.server.kind === "command" ? (machineOf(pickables(world), listed.server.machine)?.written ?? listed.server.machine) : null;
    this.cancelQuestion = this.options.confirm.question({
      title: words.mcp.removeTitle(listed.name),
      what: machine ? words.mcp.removeCommand(machine) : words.mcp.removeRemote,
      go: words.mcp.removeGo,
      act: async () => {
        if (!this.account.current(login)) return;
        await this.options.calls.mcp(login.hubName, login.account, { do: "remove", name: listed.name });
      },
      done: () => {
        if (!this.account.current(login)) return;
        this.trials.delete(listed.name);
        this.reload();
      },
    });
  }
}

/** The machines a server a command starts may be kept on: those the user
 *  may run commands on, their own first. */
export function placeable(world: WorldNow | null): Pickable[] {
  return pickables(world)
    .filter((machine) => machine.hold === "mine" || machine.hold === "shared" || machine.hold === "others")
    .sort((a, b) => rank(a) - rank(b));
}
