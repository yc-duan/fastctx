import { onLine, sourceName } from "./runner-place";
import { route, hostName } from "./runner";
//! A private organizer is an account correspondent. The workspace owns
//! rendering and input; this adapter supplies only the permitted messages.
import { pageHead } from "../app/shell";
import { enShell, zhShell } from "../app/words";
import { Conversation } from "../conversation/conversation";
import { glyph } from "../conversation/glyphs";
import { ConversationPage, type Sent } from "../conversation/page";
import { escape } from "../conversation/prose";
import { en, zh } from "../words";
import type { Ask, Reader, Dialogue } from "../world/memories";
import { activeScope, allowed, events, statusLine, working } from "./dialogue-view";
import { gathered } from "./pictures";
import { menu, nameOf, reason, type NamedOverview, type Words } from "./shared";
import "./dialogue.css";

interface Draft { text: string; id?: string; sending?: boolean; error?: string }

function identity(): string {
  return Array.from(crypto.getRandomValues(new Uint8Array(16)), n => n.toString(16).padStart(2, "0")).join("");
}

export class OrganizerChat {
  private view: NamedOverview | null = null;
  private online: string[] = [];
  private get offline(): boolean {
    const runner = this.view && route(this.view, this.key);
    return !!runner && !onLine(runner, this.online);
  }
  private key = "";
  private generation = 0;
  private drafts = new Map<string, Draft>();
  private dialogue: Dialogue | null = null;
  private seen = -1;
  private loading = false;
  private again = false;
  private problem = "";
  private page: ConversationPage | null = null;
  private conversation = new Conversation();
  private displayed = "";

  constructor(private readonly root: HTMLElement, private readonly reader: Reader, private readonly ask: Ask,
    private readonly t: Words, private readonly refresh: () => void) {}

  update(view: NamedOverview | null, online: string[]): void {
    this.view = view;
    this.online = online;
    if (!view?.settings) { this.clear(); return; }
    for (const key of this.drafts.keys()) if (!allowed(view, key)) this.drafts.delete(key);
    if (!this.key) return;
    if (!allowed(view, this.key)) { this.close(); return; }
    this.paint();
    const version = view.dialogues?.find(c => c.key === this.key)?.version ?? 0;
    if (version !== this.seen) { this.seen = version; void this.load(); }
  }

  changed(key: string): void {
    if (this.key && key === `dialogue/${this.key}`) void this.load();
  }

  open(fallback: string): void {
    const view = this.view;
    if (!view?.settings) return;
    const scope = view.settings.import ? "personal" : fallback;
    this.select(allowed(view, scope) ? scope : "personal");
  }

  private select(scope: string): void {
    const { view, t } = this;
    if (!view?.settings || !allowed(view, scope) || scope === this.key) return;
    this.unmount();
    this.key = scope;
    this.seen = view.dialogues?.find(c => c.key === scope)?.version ?? 0;
    const draft: Draft = this.drafts.get(scope) ?? { text: "" };
    this.drafts.set(scope, draft);
    const words = t("zh", "en") === "en" ? en : zh;
    const runner = route(view, scope)!;
    const agent = view.settings.import ? t("笔记整理器", "Note organizer") : t("记忆智能体", "Memory agent");
    const host = this.root.closest<HTMLElement>(".features-page") ?? this.root.parentElement!;
    const page = this.page = new ConversationPage({
      words: { ...words, took: () => "", tally: counts => [{ kind:"done", said: t(`${counts.other} 次记忆改动`,
        counts.other === 1 ? "1 archive change" : `${counts.other} archive changes`) }] },
      here: "", conversation: this.conversation,
      someone: { agent, machine: sourceName(runner, t), model: runner.model, project: null, heldByWorld: true },
      listedTitle: () => this.view?.settings?.import ? agent : `${nameOf(this.view ?? view,scope,t)}　${t("记忆智能体", "Memory agent")}`,
      head: (title, actions) => pageHead(words.english ? enShell : zhShell, title, actions, t("记忆", "Memory")),
      direct: {
        draft: () => draft.text,
        enabled: () => this.ready() && !draft.sending,
        keep: text => {
          if (draft.text !== text) { draft.text = text; delete draft.id; delete draft.error; }
        },
      },
      send: text => this.submit(scope, draft, text),
      stop: () => {},
    });
    const element = page.element;
    element.classList.add("mc-talk");
    element.querySelector(".page-back")!.addEventListener("click", event => {
      event.stopPropagation();
      this.close();
    });
    const switcher = document.createElement("button");
    switcher.className = "mc-pick";
    switcher.type = "button";
    switcher.setAttribute("aria-haspopup", "menu");
    switcher.onclick = () => this.pick(switcher);
    element.querySelector(".composer-tools")!.append(switcher);
    const state = document.createElement("div");
    state.className = "mc-readout";
    state.setAttribute("role","status");
    element.querySelector(".page-head")!.after(state);
    element.querySelector(".talk-scroller")!.insertAdjacentHTML("afterbegin",
      `<div class="mc-welcome" hidden><div class="mem-scene" aria-hidden="true">${gathered}</div><p>${t("可以问我正在整理什么，也可以告诉我哪些内容应该放在一起。",
        "Ask what I’m organizing, or tell me which material belongs together.")}</p></div>`);
    state.onclick = () => { if (this.problem) void this.load(); };
    host.append(element);
    this.paint();
    void this.load();
  }

  private pick(button: HTMLElement): void {
    const view = this.view!;
    const active = activeScope(view, this.offline);
    const last = new Map<string, string>();
    const seen = (id: string, at: string) => {
      if (allowed(view, id) && (last.get(id) ?? "") < at) last.set(id, at);
    };
    for (const c of view.dialogues ?? []) seen(c.key, c.at);
    for (const a of view.status?.recent ?? []) seen(a.source.project ?? "personal", a.at);
    const keys = new Set([...(active ? [active] : []),
      ...Array.from(last).sort((a,b) => b[1].localeCompare(a[1])).map(([k]) => k),
      "personal", ...view.projects.map(p => p.id)]);
    menu.open(button, this.t("整理智能体", "Organizer"), Array.from(keys, key => ({
      act: key, label: nameOf(view, key, this.t) + (active === key ? this.t("　正在整理", " (active)") : ""), checked: key === this.key,
    })), key => this.select(key));
  }

  private ready(): boolean {
    const s = this.view?.status;
    return !!this.view?.settings?.on && !!s?.can_message && s.settings === this.view.version;
  }

  private paint(): void {
    const { view, page, t, key, dialogue } = this;
    if (!page || !view || !key) return;
    const element = page.element;
    const active = working(view, key, this.offline);
    const title = view.settings?.import ? t("笔记迁移", "Note migration") : nameOf(view, key, t);
    const button = element.querySelector<HTMLButtonElement>(".mc-pick")!;
    button.innerHTML = `${glyph(key === "personal" ? "person" : "folder", 16)}<span>${escape(title)}</span>${view.settings?.import ? "" : glyph("chevron", 14)}`;
    button.disabled = !!view.settings?.import;
    button.title = title;
    const state = element.querySelector<HTMLElement>(".mc-readout")!;
    state.classList.toggle("mc-live", active);
    state.innerHTML = this.problem ? `${escape(this.problem)} <button class="text-button" type="button">${t("重新读取", "Reload")}</button>`
      : escape(statusLine(view, key, this.offline, t));
    const draft = this.drafts.get(key);
    const pending = dialogue?.letters.find(l => !l.reply);
    const notice = pending ? pending.received ? t("已送达，等待回复", "Delivered, awaiting reply") : t("等待送达", "Queued") : "";
    const note = draft?.error || (draft?.sending ? t("正在发送…", "Sending…") : notice || route(view,key)?.model || hostName(route(view,key)));
    page.notify(note, !!draft?.error);
    const empty = element.querySelector<HTMLElement>(".mc-welcome")!;
    empty.hidden = !dialogue || dialogue.letters.length > 0;
    empty.classList.toggle("mem-running", active);
    if (dialogue) {
      const timeline = events(dialogue, view, key, t, active);
      const content = JSON.stringify(timeline);
      if (this.displayed !== content) {
        this.displayed = content;
        this.conversation.open({ events:timeline, generation:this.generation, start:0, turns_before:0, carry:[] }, null);
      }
    }
    page.update({read:true});
  }

  private async load(): Promise<void> {
    if (!this.key) return;
    if (this.loading) { this.again = true; return; }
    this.loading = true;
    const { key, generation } = this;
    try {
      const answer = await this.ask(this.reader, {action:"dialogue", key});
      if (this.generation !== generation) return;
      if (answer.kind !== "dialogue" || answer.key !== key) throw new Error("Missing organizer conversation");
      this.problem = "";
      this.dialogue = answer.dialogue;
      const draft = this.drafts.get(key);
      if (draft?.id && answer.dialogue.letters.some(l => l.id === draft.id)) this.sent(draft);
    } catch (error) {
      if (this.generation !== generation) return;
      this.problem = reason(error, this.t);
      if (/refused|private device|no longer|not allowed|sign in/i.test(String(error))) {
        this.drafts.delete(key);
        this.close();
        return;
      }
    } finally {
      if (generation === this.generation) {
        this.loading = false;
        this.paint();
        if (this.again) { this.again = false; void this.load(); }
      }
    }
  }

  private sent(draft: Draft): void {
    draft.text = "";
    delete draft.id;
    delete draft.error;
    if (this.drafts.get(this.key) === draft) {
      const input = this.page?.element.querySelector("textarea");
      if (input?.value) { input.value = ""; input.dispatchEvent(new Event("input", {bubbles:true})); }
    }
  }

  private async submit(key: string, draft: Draft, text: string): Promise<Sent> {
    const expected = this.view?.version;
    if (!this.ready() || !expected || draft.sending || key !== this.key) return "failed";
    if (new TextEncoder().encode(text).length > 12288) {
      draft.error = this.t("消息超过 12 KiB，请分开发送。", "Message exceeds 12 KiB. Send in shorter parts.");
      this.paint();
      return "failed";
    }
    const id = draft.id ??= identity();
    draft.sending = true;
    delete draft.error;
    this.paint();
    try {
      const reply = await this.ask(this.reader, {action:"tell", key, expected, id, text});
      if (reply.kind !== "saved") throw new Error(this.t("尚未确认送达", "Delivery not yet confirmed"));
      if (draft.id === id) this.sent(draft);
      return "unseen";
    } catch (error) {
      if (draft.id === id) draft.error = reason(error, this.t);
      return "failed";
    } finally {
      draft.sending = false;
      if (this.drafts.get(key) === draft) {
        if (this.key === key) { this.paint(); void this.load(); }
        this.refresh();
      }
    }
  }

  private unmount(): void {
    this.generation++;
    this.loading = this.again = false;
    this.key = this.displayed = this.problem = "";
    this.dialogue = null;
    const page = this.page;
    this.page = null;
    page?.leave();
    page?.element.remove();
    this.conversation = new Conversation();
  }

  private close(): void {
    if (!this.key) return;
    const scope = this.key;
    this.unmount();
    const buttons = [...this.root.querySelectorAll<HTMLElement>("[data-mem=organizer]")];
    (buttons.find(b=>b.dataset.go === scope) ?? buttons[0])?.focus({preventScroll:true});
  }

  clear(): void {
    this.unmount();
    this.drafts.clear();
    this.view = null;
  }
}
