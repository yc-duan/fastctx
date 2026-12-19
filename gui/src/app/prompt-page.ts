// The account's own prompt for one family (`world-user-config.md`, 用户级
// 提示词): what it writes to Claude Code, or to Codex, wherever they work for
// it, a sheet of its own filling the page, come into from that family's card
// of the models' settings. A family not written yet shows the prompt every
// agent was given before the two were apart, which it follows until it is
// saved. A concurrent edit is applied over the latest profile, keeping the
// other fields. Drafts remain on this device until saved or signed out.

import { escape } from "../conversation/prose";
import { glyph } from "../conversation/glyphs";
import type { Login } from "../world/accounts";
import { PROMPT_MOST, promptOf, type ProfileView } from "../world/profile";
import { AccountChoice, type ProfileCalls } from "./profile-account";
import { ProfileText } from "./profile-text";
import { signedIn } from "./account-id";
import { readEditor, saveProfile, trackProfile } from "./profile-writes";
import type { ProfileWords } from "./profile-words";
import { detailOf } from "./problem";
import type { Page } from "./shell";
import { effect } from "./signals";
import type { Store } from "./store";
import { waiting } from "./waiting";

export interface PromptPageOptions {
  store: Store;
  words: ProfileWords;
  agent: "claude" | "codex";
  /** The family's name, as its card heads it. */
  name: string;
  head(title: string, actions?: string): string;
  calls: ProfileCalls;
}

/** How long 「已保存」 stays after saving. */
const SAID_MS = 2400;
/** The share of the most a prompt may hold past which how much it holds is
 *  shown. */
const SHOWN_FROM = 0.75;

type State =
  | { kind: "none" }
  | { kind: "reading" }
  | { kind: "failed"; detail: string }
  | { kind: "older" }
  | { kind: "ready"; view: ProfileView };

export class PromptPage implements Page {
  readonly element: HTMLElement;
  readonly title: string;
  private readonly body: HTMLElement;
  private readonly account: AccountChoice;
  private readonly stop: () => void;
  private state: State = { kind: "none" };
  private shownLogin: Login | null = null;
  private draft: ProfileText | null = null;
  private text: HTMLTextAreaElement | null = null;
  private saving = false;
  private saidUntil = 0;
  private saidTimer = 0;
  private note: { text: string; detail: string } | null = null;

  constructor(private readonly options: PromptPageOptions) {
    const { words } = options;
    this.title = words.prompt.title(options.name, options.agent);
    this.account = new AccountChoice(words, (login) => void this.load(login));
    this.element = document.createElement("div");
    this.element.className = "prof-page prompt-page";
    this.element.innerHTML = `${options.head(`<h1 class="page-title" aria-label="${escape(this.title)}">${escape(words.prompt.named[options.agent])}</h1><span class="prof-account-place"></span>`)}
      <div class="prof-body"></div>`;
    this.element.querySelector(".prof-account-place")!.replaceWith(this.account.element);
    this.body = this.element.querySelector<HTMLElement>(".prof-body")!;
    this.body.addEventListener("input", (event) => {
      if (event.target !== this.text) return;
      this.keepDraft();
      this.drawFoot();
    });
    this.body.addEventListener("keydown", (event) => {
      if (event.target === this.text && (event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "s") {
        event.preventDefault();
        void this.save();
      }
    });
    this.body.addEventListener("click", (event) => {
      const target = event.target as HTMLElement;
      if (target.closest("[data-save]")) void this.save();
    });
    this.stop = effect(() => {
      const world = options.store.world.get();
      this.account.draw(world);
      const login = this.account.chosen();
      if (login !== this.shownLogin) void this.load(login);
    });
  }

  leave(): void {
    this.stop();
    clearTimeout(this.saidTimer);
    this.account.leave();
  }

  private async load(login: Login | null): Promise<void> {
    this.shownLogin = login;
    this.saving = false;
    this.saidUntil = 0;
    this.note = null;
    clearTimeout(this.saidTimer);
    this.draft = login ? new ProfileText(this.account, `prompt.${this.options.agent}`) : null;
    if (!login) return this.setState({ kind: "none" });
    this.setState({ kind: "reading" });
    try {
      const view = await readEditor(this.options.calls, login);
      if (!this.account.current(login)) return;
      this.setState(view.kept && view.families ? { kind: "ready", view } : { kind: "older" });
    } catch (error) {
      if (this.account.current(login)) this.setState({ kind: "failed", detail: detailOf(error) });
    }
  }

  private setState(state: State): void {
    this.state = state;
    const { words } = this.options;
    this.text = null;
    switch (state.kind) {
      case "none":
        this.body.innerHTML = "";
        return;
      case "reading":
        this.body.innerHTML = waiting({ label: words.reading, shape: "lines", rows: 6 });
        return;
      case "failed":
        this.body.innerHTML = `<p class="prof-quiet" title="${escape(state.detail)}">${escape(words.readFailed)}</p>`;
        return;
      case "older":
        this.body.innerHTML = `<div class="prof-empty">${glyph("server", 40)}<p class="prof-quiet">${escape(words.prompt.olderHub)}</p></div>`;
        return;
      case "ready": {
        const saved = this.saved();
        const { name } = this.options;
        this.body.innerHTML = `<div class="prompt-sheet">
            <div class="prompt-paper"><textarea class="prompt-text" spellcheck="false" placeholder="${escape(words.prompt.placeholder(name))}" aria-label="${escape(this.title)}"></textarea></div>
            <footer class="prompt-foot"><span class="prompt-size"></span><span class="prompt-note" role="status"></span><button class="sheet-go prompt-save" type="button" data-save title="${escape(words.prompt.reaches(name, this.options.agent))}">${escape(words.prompt.save)}</button></footer>
          </div>`;
        this.text = this.body.querySelector<HTMLTextAreaElement>(".prompt-text")!;
        this.text.value = this.draft?.read() ?? saved;
        this.drawFoot();
      }
    }
  }

  /** The saved prompt of the account shown, for this family. */
  private saved(): string {
    return this.state.kind === "ready" ? promptOf(this.state.view.profile, this.options.agent) : "";
  }

  private keepDraft(): void {
    if (this.text) this.draft?.keep(this.text.value, this.saved());
  }

  private bytes(): number {
    return new TextEncoder().encode(this.text?.value ?? "").length;
  }

  private drawFoot(): void {
    const { words } = this.options;
    const foot = this.body.querySelector<HTMLElement>(".prompt-foot");
    if (!foot || !this.text) return;
    const bytes = this.bytes();
    const over = bytes > PROMPT_MOST;
    const size = foot.querySelector<HTMLElement>(".prompt-size")!;
    size.textContent = bytes > PROMPT_MOST * SHOWN_FROM ? words.prompt.size(kilobytes(bytes), kilobytes(PROMPT_MOST)) : "";
    size.classList.toggle("over", over);
    const changed = this.text.value !== this.saved();
    const button = foot.querySelector<HTMLButtonElement>(".prompt-save")!;
    button.disabled = this.saving || over || !changed;
    button.textContent = this.saving ? words.saving : words.prompt.save;
    const note = foot.querySelector<HTMLElement>(".prompt-note")!;
    const html = this.note
      ? `<span class="prof-warn" title="${escape(this.note.detail)}">${escape(this.note.text)}</span>`
      : over
        ? `<span class="prof-warn">${escape(words.prompt.tooLong)}</span>`
        : !changed && Date.now() < this.saidUntil
          ? `<span class="prof-said" title="${escape(words.takesEffect)}">${escape(words.saved)}</span>`
          : "";
    if (note.innerHTML !== html) note.innerHTML = html;
  }

  private async save(): Promise<void> {
    const login = this.account.chosen();
    const draft = this.draft;
    if (this.saving || !login || this.state.kind !== "ready" || !this.text) return;
    const view = this.state.view;
    const prompt = this.text.value;
    if (prompt === this.saved() || new TextEncoder().encode(prompt).length > PROMPT_MOST) return;
    this.saving = true;
    this.note = null;
    this.drawFoot();
    try {
      const current = signedIn(this.options.store, login);
      const saved = await trackProfile(login, saveProfile(this.options.calls, login, view.profile, (base) => ({
        ...base, prompts: { ...base.prompts, [this.options.agent]: prompt },
      }), current));
      if (current()) draft?.clear(prompt);
      if (!this.account.current(login)) return;
      view.profile = saved;
      this.keepDraft();
      this.saidUntil = Date.now() + SAID_MS;
      clearTimeout(this.saidTimer);
      this.saidTimer = window.setTimeout(() => this.drawFoot(), SAID_MS + 50);
    } catch (error) {
      if (!this.account.current(login)) return;
      this.note = { text: this.options.words.saveFailed, detail: detailOf(error) };
    } finally {
      if (this.account.current(login)) {
        this.saving = false;
        this.drawFoot();
      }
    }
  }
}

function kilobytes(bytes: number): string {
  return `${(bytes / 1024).toFixed(1)} KB`;
}
