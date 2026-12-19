// Authorizing an MCP server one of the user's machines reaches, with OAuth
// (`fastctx_types::mcp_bridge`): the machine answers the address the user
// opens, and the browser comes back to it. Where that machine is this one,
// the browser is opened at once; elsewhere the address is offered to open
// here, and the page the browser ends on, which does not open, is pasted
// back. The sheet watches the account's list until the machine says the
// server is authorized.

import { escape } from "../conversation/prose";
import { glyph } from "../conversation/glyphs";
import type { Login } from "../world/accounts";
import { openOutside } from "../world/bridge";
import type { AuthState } from "../world/profile";
import { Sheet } from "./confirm";
import type { ProfileCalls } from "./profile-account";
import type { ProfileWords } from "./profile-words";
import { detailOf } from "./problem";

/** How often the list is read while the browser is away, in milliseconds. */
const LOOK_EVERY = 2000;

export interface AuthOpening {
  name: string;
  login: Login;
  calls: ProfileCalls;
  /** The machine this app runs on, to open the browser where it comes back. */
  here: string | null;
  /** The list changed: it is read again. */
  done(): void;
}

type Stage =
  | { kind: "opening" }
  | { kind: "waiting"; machine: string; url: string; copied: boolean }
  | { kind: "done" }
  | { kind: "failed"; detail: string };

export class McpAuthSheet {
  private readonly sheet = new Sheet("mcp-auth-sheet");
  private opening: AuthOpening | null = null;
  private stage: Stage = { kind: "opening" };
  /** Which opening the watch and the answers belong to. */
  private round = 0;

  constructor(
    private readonly words: ProfileWords,
    private readonly close: string,
  ) {
    const body = this.sheet.body;
    this.sheet.dialog.addEventListener("close", () => {
      if (!this.sheet.dialog.open) {
        this.round++;
        this.opening = null;
      }
    });
    body.addEventListener("click", (event) => {
      const target = event.target as HTMLElement;
      const stage = this.stage;
      if (target.closest("[data-open]") && stage.kind === "waiting") void openOutside(stage.url).catch(() => {});
      else if (target.closest("[data-copy]") && stage.kind === "waiting") void this.copy(stage);
      else if (target.closest("[data-again]")) void this.begin();
      else if (target.closest("[data-done]")) this.sheet.close();
    });
    body.onsubmit = (event) => {
      event.preventDefault();
      const pasted = body.querySelector<HTMLInputElement>("[name=pasted]")?.value.trim() ?? "";
      if (pasted) void this.finish(pasted);
    };
  }

  dismiss(): void {
    this.opening = null;
    this.round++;
    this.sheet.dismiss();
  }

  open(opening: AuthOpening): void {
    this.opening = opening;
    this.draw();
    this.sheet.show();
    void this.begin();
  }

  private async begin(): Promise<void> {
    const opening = this.opening;
    if (!opening) return;
    const round = ++this.round;
    this.stage = { kind: "opening" };
    this.draw();
    try {
      const reply = await opening.calls.mcp(opening.login.hubName, opening.login.account, { do: "authorize", name: opening.name });
      if (round !== this.round) return;
      if (reply.reply !== "authorizing") throw new Error(reply.reply);
      this.stage = { kind: "waiting", machine: reply.machine, url: reply.url, copied: false };
      this.draw();
      // The browser comes back to that machine: opened here only when this
      // is it.
      if (opening.here !== null && reply.machine === opening.here) void openOutside(reply.url).catch(() => {});
      void this.watch(round);
    } catch (error) {
      if (round !== this.round) return;
      this.stage = { kind: "failed", detail: detailOf(error) };
      this.draw();
    }
  }

  /** Reads the list until the server is authorized, the authorization
   *  ended without it, or the sheet is closed. */
  private async watch(round: number): Promise<void> {
    const opening = this.opening;
    while (opening && round === this.round && this.sheet.dialog.open && this.stage.kind === "waiting") {
      await new Promise((settle) => window.setTimeout(settle, LOOK_EVERY));
      if (round !== this.round || !this.sheet.dialog.open) return;
      const state = await this.state(opening).catch(() => null);
      if (round !== this.round) return;
      if (state === "authorized") return this.finished();
      if (state === "needed") {
        this.stage = { kind: "failed", detail: "" };
        this.draw();
        return;
      }
    }
  }

  private async state(opening: AuthOpening): Promise<AuthState | null> {
    const reply = await opening.calls.mcp(opening.login.hubName, opening.login.account, { do: "list" });
    if (reply.reply !== "listed") return null;
    const server = reply.servers.find((one) => one.name === opening.name)?.server;
    return server?.kind === "command" ? (server.bridge?.auth ?? null) : null;
  }

  private async finish(pasted: string): Promise<void> {
    const opening = this.opening;
    if (!opening || this.sheet.busy) return;
    const round = this.round;
    this.sheet.busy = true;
    const button = this.sheet.body.querySelector<HTMLButtonElement>(".mcp-auth-finish");
    if (button) button.disabled = true;
    try {
      const reply = await opening.calls.mcp(opening.login.hubName, opening.login.account, { do: "authorize", name: opening.name, callback: pasted });
      if (round !== this.round) return;
      this.sheet.busy = false;
      if (reply.reply !== "authorized") throw new Error(reply.reply);
      this.finished();
    } catch (error) {
      if (round !== this.round) return;
      this.sheet.busy = false;
      this.stage = { kind: "failed", detail: detailOf(error) };
      this.draw();
    }
  }

  private finished(): void {
    this.round += 1;
    this.stage = { kind: "done" };
    this.draw();
    this.opening?.done();
  }

  private async copy(stage: Extract<Stage, { kind: "waiting" }>): Promise<void> {
    try {
      await navigator.clipboard.writeText(stage.url);
      stage.copied = true;
      this.draw();
    } catch {
      // Copying is a convenience; the address stays on the sheet.
    }
  }

  private draw(): void {
    const opening = this.opening;
    if (!opening) return;
    const { words } = this;
    const stage = this.stage;
    let body: string;
    let foot = "";
    switch (stage.kind) {
      case "opening":
        body = `<p class="mcp-auth-line"><span class="pulse" aria-hidden="true"></span>${escape(words.auth.opening)}</p>`;
        break;
      case "waiting":
        body = `<p class="mcp-auth-said">${escape(words.auth.said(stage.machine))}</p>
          <div class="mcp-auth-address"><code class="mcp-auth-url">${escape(stage.url)}</code></div>
          <div class="mcp-auth-acts">
            <button class="sheet-go" type="button" data-open>${glyph("launch", 15)}${escape(words.auth.open)}</button>
            <button class="text-button quiet-button" type="button" data-copy>${escape(stage.copied ? words.auth.copied : words.auth.copy)}</button>
          </div>
          <p class="mcp-auth-line"><span class="pulse" aria-hidden="true"></span>${escape(words.auth.waiting)}</p>
          <label class="field"><span class="field-hint">${escape(words.auth.elsewhere)}</span>
            <input name="pasted" type="url" spellcheck="false" autocomplete="off" placeholder="${escape(words.auth.pastedPlaceholder)}"></label>`;
        foot = `<button class="text-button mcp-auth-finish" type="submit">${escape(words.auth.finish)}</button>`;
        break;
      case "done":
        body = `<p class="mcp-auth-line done">${glyph("check", 16)}${escape(words.auth.done)}</p>`;
        foot = `<button class="sheet-go" type="button" data-done>${escape(words.auth.done)}</button>`;
        break;
      case "failed":
        body = `<p class="mcp-auth-line wrong">${escape(words.auth.failed)}</p>${stage.detail ? `<p class="sheet-note-detail">${escape(stage.detail)}</p>` : ""}`;
        foot = `<button class="sheet-go" type="button" data-again>${escape(words.auth.again)}</button>`;
        break;
    }
    this.sheet.body.innerHTML = `${this.sheet.head(words.auth.title(opening.name), this.close)}
      <div class="mcp-auth">${body}</div>
      <footer class="sheet-foot"><span></span>${foot}</footer>`;
    this.sheet.anew();
  }
}
