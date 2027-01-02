// Beginning a conversation (`world-gui.md`, 界面的结构): a page of its own,
// for a project's new conversation and for one outside any, each keeping
// what was being written there until it is sent, however often the user
// goes elsewhere and comes back.
//
// Its input stands where a conversation's does, the same box, so the
// conversation it begins grows above the words without the page moving.
// Above them, small labels say what the words go to, and each opens what it
// can be: which agent, as one of its logins, chosen among those the user
// holds, grouped as they hold them (on their own machines, on machines of
// others they may work on, assisting them from another account), each with who
// is logged in and how much of its usage is spent, as its machine says; the
// project; and the machines and folders the conversation is about, among
// those its account may use, told to the agent as where its work is and
// never a limit (`focus-panel.ts`). In a project those start as its
// machines and the places its record lists on them. The model and how hard
// it thinks are the conversation's own chip and panel. Above the input, the
// chosen agent's mark and the place's name; nothing more.
//
// File placement follows the account, independent of where the agent
// runs. Which agents may call which models is the model
// collaboration feature's, never a conversation's.
//
// Every machine is asked what agents it has each time the page is shown.
// Files wait in the input while the agent and project are still being
// chosen, and go when the conversation is begun: the first makes a place on
// the agent's machine for the agent about to be asked in, the rest join it
// there, and the agent starts in that place with all of them.

import { pickFiles } from "../conversation/file-picker";
import { pickStored } from "../storage/picker";
import type { AskData, PickedFile } from "../world/storage";
import { authors, remembered, remember, type NewDraft } from "./new-drafts";
import { NewStage } from "./new-stage";
import type { OpeningDraft, OpeningOffer } from "./opening-draft";
import { openingMessage, unconfirmed } from "../conversation/opening";
import { NewAgents, type Option, type Line } from "./new-agents";
import { NewUploads } from "./new-uploads";
import { AttachTray, type NewFile, type AttachWords } from "../conversation/attach";
import { wireAttach } from "../conversation/attach-way";
import { layerOpened } from "./back";
import { glyph } from "../conversation/glyphs";
import { ModelPanel, type ModelPanelWords } from "../conversation/model-panel";
import { FocusPanel, focusSummary, type FocusPlace, type FocusServers } from "./focus-panel";
import { noFocus, type Focus, type Folders } from "../world/focus";
import { escape } from "../conversation/prose";
import { Starting, type Seed } from "../conversation/starting";
import { departureOf } from "../conversation/flight";
import type { Words } from "../words";
import type { HubAccount, Login } from "../world/accounts";
import type { WorldAgents } from "../world/agents";
import { followStates, LOGINS, LOGINS_ELSEWHERE, type Following } from "../world/topics";
import type { Attachment, FilePlace, UploadTarget } from "../world/attachments";
import type { WorldNow } from "../world/bridge";
import type { Offers } from "../world/control";
import type { Address } from "../world/events";
import { homeChoice, homeLabel, type HomeWords } from "./agent-homes";
import { markOf, programName, type PickerMachine } from "./agent-picker";
import { AgentPanel } from "./agent-panel";
import { resizeUpward } from "./resize-upward";
import { keepChoice, keptEffort, keptModel } from "./model-memory";
import type { ProfileDefaults } from "./profile-defaults";
import { focusPlace } from "./focus-places";
import type { ConsentHome } from "./claude-consent";
import {
  filePlaces,
  groupsOf,
  loginLabel,
  machineNamed,
  sameLogin,
  workPlaces,
  type Machine,
} from "./reach";
import { DraftFit } from "../conversation/fit-draft";
import { Steady } from "./steady";
import type { Store } from "./store";
import type { FocusWords, NewTalkWords } from "./words";
import { composing } from "../typing";
import { sends } from "../send-key";
import { insertExcerpt } from "../conversation/composer/excerpt";
import { limitComposerInput } from "../conversation/composer/limit";
import { attachText, showTextNotice } from "../conversation/text-attachment";
import { enText, zhText } from "../conversation/text-words";

export interface Begun {
  agent: string;
  machine: string;
  town: string | null;
  text: string;
  /** The program's own model and effort names; its defaults where null. */
  model: string | null;
  effort: string | null;
  /** What was attached, already on the machine, for the agent to start with. */
  attachments: Attachment[];
  /** The account it works for, where the user chose among several or the
   *  agent assists one. */
  account: HubAccount | null;
  /** The machines and folders it is pointed at. */
  focus: Focus;
  /** The agent's login on the machine it lives on, as its home's
   *  directory; null for the default one. */
  home: string | null;
  /** The account's MCP servers it starts without. */
  mcpOff: string[];
  privateChat: boolean;
}

export interface NewTalkOptions {
  draft: NewDraft;
  switchAuthor(login: Login): void;
  /** The MCP servers of the account a conversation would work for, as its
   *  switches list them. */
  servers?: ((login: () => Login | null) => Omit<FocusServers, "off" | "changed">) | undefined;
  /** The model and effort the preferences of the account a conversation
   *  would work for name, before the device's own memory. */
  defaults?: ProfileDefaults | undefined;
  store: Store;
  words: NewTalkWords;
  focusWords: FocusWords;
  homeWords: HomeWords;
  modelWords: ModelPanelWords;
  /** The head every page has. */
  head(title: string): string;
  /** The project the page begins conversations in; null outside any. */
  town: string | null;
  /** What the machines' own programs say of the agents on them: one, or
   *  with null every machine reached. */
  agents(machine: string | null): Promise<WorldAgents>;
  /** The folders in a folder of a machine, for pointing it at some. */
  folders(machine: string, path: string | null, cursor?: string | null): Promise<Folders>;
  /** The conversation opened, and the id its first words were kept under
   *  there where the machine said it. */
  begin(begun: Begun, waiting: () => void): Promise<{ to: Address; delivery: string | null }>;
  /** The conversation began: its page opens, with the first words as they
   *  were shown here, when this page is still the one `shown`; begun while
   *  the user was elsewhere, it is left where it is listed. */
  opened(address: Address, seed: Seed | null, shown: boolean): void;
  /** The conversation's own words, and this device's name, for showing it
   *  begin (`conversation/starting.ts`). */
  starting?: { words: Words; here(): string };
  /** Asks the user to let Claude work without asking in one of its logins
   *  on a machine, where it has not yet; true once Claude Code there
   *  records it. */
  allowClaude?(machine: string, go: string, home: ConsentHome): Promise<boolean>;
  /** Attaching files to the first words, where the World can carry them. */
  attach?: {
    words: AttachWords;
    library:AskData;
    english:boolean;
    upload(machine: string, target: UploadTarget, source: NewFile, progress: (sent: number) => void, place: FilePlace | null): Promise<Attachment>;
    /** Files dropped onto the window, by path, where the shell gives
     *  them so; returns how to stop listening. */
    drops?(on: { over(over: boolean): void; dropped(paths: string[]): void }): () => void;
  };
}

interface Choice {
  value: string;
  label: string;
  note?: string | undefined;
  disabled?: boolean;
}

/** What a label above the input opens. */
type Pop = "agent" | "town" | "focus";

const coarse = () => matchMedia("(pointer: coarse)").matches;

export class NewTalk {
  readonly element: HTMLElement;
  private readonly form: HTMLFormElement;
  private readonly input: HTMLTextAreaElement;
  private readonly note: HTMLElement;
  private readonly textNote: HTMLElement;
  private readonly start: HTMLButtonElement;
  private readonly context: HTMLElement;
  private readonly pop: HTMLElement;
  private readonly chip: HTMLButtonElement;
  private readonly models: ModelPanel;
  private readonly choices: NewAgents;
  /** The login chosen, by its key: the one this page's kind of new
  *  conversation (outside any project, or in its project) began with last,
  *  else the one used last anywhere. */
  private pick: string | null;
  /** A machine whose logins come first, when the page was opened from it. */
  private machine: string | null = null;
  private town: string | null;
  private model: string | null = null;
  private effort: string | null = null;
  /** The model and effort were chosen on this page, not taken as they
   *  were kept. */
  private chosenHere = false;
  /** The machines and folders it is pointed at. */
  private focus: Focus = noFocus();
  /** The account's MCP servers switched off for the conversation begun. */
  private mcpOff: string[] = [];
  private privateChat = false;
  /** The project the machines and folders were last set from; changed by
   *  the user since, they are theirs. */
  private focusFrom: { town: string | null } | null = null;
  private focusTouched = false;
  private readonly focusPanel: FocusPanel;
  private storedPicker?:ReturnType<typeof pickStored>;
  /** What the machines say of their agents is read again as the logins
   *  topic moves, while the page is shown. */
  private following: Following | null = null;
  /** The label whose choices are open. */
  private opened: Pop | null = null;
  private busy = false;
  /** Whether this is the page shown; a conversation begun from it is
   *  followed only while it is. */
  private shown = false;
  private tray: AttachTray | null = null;
  /** The place on a machine the files sent so far went to, and for which
   *  machine, agent and project; another choice needs another place. */
  private uploads: NewUploads | null = null;
  private stopDrops: (() => void) | null = null;
  private readonly stage: NewStage;
  private retired = false;
  private pinned = false;
  /** The conversation being begun, shown in place of the stage. */
  private readonly starting: Starting | null = null;

  constructor(private readonly options: NewTalkOptions) {
    const { words } = options;
    this.town = options.town;
    this.choices = new NewAgents(options, () => this.draw());
    this.pick = options.draft.agent();
    this.element = document.createElement("div");
    this.element.className = "new-talk-page";
    this.element.innerHTML = `
      ${options.head("")}
      <div class="new-talk-stage"></div>
      <footer class="composer-dock new-talk-dock">
        <form class="composer new-talk-composer">
          <div class="composer-menus"><div class="talk-pop" role="dialog" hidden></div></div>
          <div class="talk-context"></div>
          <div class="composer-tray"></div>
          <textarea rows="1" enterkeyhint="enter"></textarea>
          <p class="composer-text-note" role="status" hidden></p>
          <div class="composer-row">
            <div class="composer-tools"><button class="icon-button composer-attach" type="button" hidden></button><input class="composer-pick" type="file" multiple hidden><input class="composer-shot" type="file" accept="image/*" capture="environment" hidden><button class="composer-chip" type="button" hidden></button></div>
            <span class="composer-note" aria-live="polite"></span>
            <button class="composer-action" type="submit" aria-label="${escape(words.start)}" title="${escape(words.start)}">${glyph("send", 18)}</button>
          </div>
        </form>
      </footer>`;
    this.stage = new NewStage(this.element.querySelector(".new-talk-stage")!, words, () => {
      if (!this.busy) this.choose(this.opened === "agent" ? null : "agent");
    });
    if (options.starting) {
      this.starting = new Starting(options.starting.words, options.starting.here, () => departureOf(this.input));
      this.element.querySelector(".new-talk-stage")!.after(this.starting.element);
    }
    this.form = this.element.querySelector("form")!;
    this.input = this.element.querySelector("textarea")!;
    this.note = this.element.querySelector<HTMLElement>(".composer-note")!;
    this.textNote = this.element.querySelector<HTMLElement>(".composer-text-note")!;
    this.start = this.element.querySelector<HTMLButtonElement>(".composer-action")!;
    this.context = this.element.querySelector<HTMLElement>(".talk-context")!;
    this.pop = this.element.querySelector<HTMLElement>(".talk-pop")!;
    this.chip = this.element.querySelector<HTMLButtonElement>(".composer-chip")!;
    this.models = new ModelPanel(this.chip, options.modelWords, words.english, {
      model: async (model, effort) => {
        this.model = model;
        this.effort = effort;
        this.chosenHere = true;
        // Chosen here, it is what the next new conversation begins with.
        const agent = this.chosenOption()?.agent;
        if (agent) keepChoice(agent, model, effort);
        this.drawModel();
      },
      tier: async () => {},
    });
    this.element.querySelector(".composer-menus")!.append(this.models.element);
    this.focusPanel = new FocusPanel(
      {
        words: options.focusWords,
        places: () => this.focusPlaces(),
        folders: options.folders,
        changed: (focus) => {
          this.focus = focus;
          this.focusTouched = true;
          this.draw();
        },
        marks: (machine) => this.projectMarks(machine),
        resize: (change) => resizeUpward(this.pop, this.popSteady, change),
        servers: options.servers ? this.serversOf(options.servers) : undefined,
      },
      this.focus,
    );
    this.input.value = options.draft.read(options.store.whole.peek());
    this.element.addEventListener("click", (event) => this.click(event));
    this.form.addEventListener("submit", (event) => {
      event.preventDefault();
      void this.submit();
    });
    limitComposerInput(this.input, (text, typing) => {
      const words = this.options.words.english ? enText : zhText;
      if (typing) showTextNotice(this.textNote, words.limit);
      else void attachText(text, words, async (file) => {
        if (!this.tray) throw new Error("the conversation cannot receive attachments");
        await this.tray.addText(file);
      }, this.textNote).catch(() => {});
    });
    this.input.addEventListener("input", () => {
      this.options.draft.keep(this.input.value);
      this.pinned = !!this.pick && (!!this.input.value || !!this.tray?.count);
      this.fit();
      this.drawStart();
    });
    this.input.addEventListener("keydown", (event) => {
      if (sends(event)) {
        event.preventDefault();
        if (!event.repeat) void this.submit();
      }
    });
    if (options.attach) this.attaching(options.attach);
    this.draw();
  }

  private unwatchDefaults: (() => void) | undefined;
  private readonly escape = (event: KeyboardEvent): void => {
    if (event.key !== "Escape" || event.defaultPrevented || !this.opened || composing(event)) return;
    if ((event.target as Element | null)?.closest?.("dialog")) return;
    event.preventDefault();
    const pop = this.opened;
    this.choose(null);
    this.context.querySelector<HTMLElement>(`[data-pop="${pop}"]`)?.focus({ preventScroll: true });
  };

  private readonly dismiss = (event: PointerEvent): void => {
    if (!this.opened || !this.element.isConnected) return;
    const target = event.target as HTMLElement;
    if (!this.pop.contains(target) && !target.closest("[data-pop], .new-talk-mark, .new-talk-about, dialog")) this.choose(null);
  };

  /** The page's name: the project's, or a new conversation's. */
  get title(): string {
    const { words, store } = this.options;
    const town = this.options.town ? store.world.peek()?.towns.find((one) => one.town === this.options.town) : null;
    return town ? `${words.title} ${town.record.name}` : words.title;
  }

  get draft(): NewDraft {
    return this.options.draft;
  }

  /** The page is shown again: what each machine has is asked again, as a
   *  program may have been installed, logged in or updated since; `pick`
   *  is a login to begin with, `machine` one whose logins come first. */
  show(pick: string | null, machine: string | null, initial: PickedFile | null, chooseAgent: boolean): void {
    this.shown = true;
    this.unwatchDefaults ??= this.options.defaults?.watch(() => this.drawModel());
    document.addEventListener("pointerdown", this.dismiss);
    document.addEventListener("keydown", this.escape);
    if (!this.busy) {
      this.town = this.options.town;
      if (pick) {
        this.pick = pick;
        this.pinned = true;
      }
      if (pick || machine) this.machine = machine;
    }
    this.note.textContent = "";
    // What each machine said before is shown at once, and replaced as it
    // answers again: the node answers with what stands, asks only the
    // machines whose logins moved, and the topic moves once they answered.
    this.following?.();
    this.following = followStates([LOGINS, LOGINS_ELSEWHERE], () => this.choices.askAll(), () => false);
    this.stopDrops?.();
    this.stopDrops = this.listen();
    this.draw();
    if (initial) this.tray?.addStored(initial);
    if (chooseAgent && !this.busy) this.choose("agent");
    queueMicrotask(() => {
      if (!this.shown) return;
      this.starting?.resume();
      this.fit();
      if (this.opened && chooseAgent) this.pop.querySelector<HTMLElement>('[data-choice="account"].chosen')?.focus({ preventScroll: true });
      else if (!this.opened && !coarse()) this.input.focus({ preventScroll: true });
    });
  }

  /** The page is left: it stops listening for files dropped on the window;
   *  what was written and attached stays for when it is shown again. */
  leave(): void {
    this.shown = false;
    this.unwatchDefaults?.();
    this.unwatchDefaults = undefined;
    document.removeEventListener("pointerdown", this.dismiss);
    document.removeEventListener("keydown", this.escape);
    this.following?.();
    this.following = null;
    this.choices.leave();
    // A conversation begun from here opened on its own page; the next is
    // begun on an empty stage. One still beginning keeps the stage until it
    // has begun or failed (`submit`).
    if (!this.busy) this.unstage();
    this.storedPicker?.close();
    this.stopDrops?.();
    this.stopDrops = null;
    this.opened = null;
    this.pop.hidden = true;
    this.popSteady?.free();
    this.focusPanel.leave();
    this.models.hide();
    this.releaseAgents();
  }

  /** Disposes a signed-out account or an empty page evicted from the cache. */
  dispose(): void {
    this.retired = true;
    this.options.draft.forget();
    if (this.shown) this.leave();
    this.input.value = "";
    this.starting?.destroy();
    this.models.dispose();
    this.tray?.close();
    this.fitter?.stop();
  }

  addExcerpt(text: string): boolean {
    return this.shown && !this.retired && !this.busy && insertExcerpt(this.input, text);
  }

  /** A fresh conversation is local to its window until the first send. */
  offerOpening(): OpeningOffer {
    const world = this.options.store.world.peek();
    if (!this.shown || !world || !this.draft.matches(world)) return null;
    if (this.busy) return "busy";
    if (this.tray?.count) return "attachments";
    if (this.empty && !this.pinned && this.town === this.draft.town) return null;
    return {
      key: this.draft.key, text: this.input.value, pick: this.pick, model: this.model, effort: this.effort,
      focus: structuredClone(this.focus), privateChat: this.privateChat, town: this.town, mcpOff: [...this.mcpOff],
    };
  }

  async takeOpening(words: OpeningDraft): Promise<boolean> {
    if (this.draft.key !== words.key || !(await this.choices.ready(words.pick, words.model))) return false;
    const world = this.options.store.world.peek();
    if (!this.shown || this.retired || !world || !this.draft.matches(world) ||
        !this.empty || this.pinned || this.town !== this.draft.town || this.opened) return false;
    const login = this.draft.login;
    if (words.town && (!login || !authors(world, words.town).some((one) => sameLogin(one, login)))) return false;
    const selected = this.choices.lookup(words.pick);
    if (words.pick && (!selected || !this.choices.startable(selected.option, selected.line))) return false;
    if (words.model) {
      const model = this.choices.modelsOf(selected?.option ?? null).find((one) => one.model === words.model);
      if (!model || (words.effort && !model.reasoning_efforts.some((item) => item.effort === words.effort))) return false;
    }
    const places = this.focusPlaces(selected?.option ?? null);
    if (words.focus.machines.some((machine) => !places.some((place) => place.written === machine.machine))) return false;
    if (!this.draft.keep(words.text)) return false;
    this.pick = words.pick;
    this.model = words.model;
    this.effort = words.effort;
    this.chosenHere = !!words.model;
    this.town = words.town;
    this.focus = words.focus;
    this.focusTouched = true;
    this.focusPanel.set(this.focus);
    this.privateChat = words.privateChat;
    this.mcpOff = words.mcpOff;
    this.input.value = words.text;
    this.input.dispatchEvent(new Event("input"));
    this.pinned = !!words.pick;
    this.draw();
    this.input.focus({ preventScroll: true });
    return this.input.value === words.text;
  }

  releaseOpening(words: OpeningDraft): void {
    if (JSON.stringify(this.offerOpening()) !== JSON.stringify(words)) return;
    this.input.value = "";
    this.input.dispatchEvent(new Event("input"));
    this.town = this.draft.town;
    this.focusTouched = false;
    this.focusFrom = null;
    this.mcpOff = [];
    this.privateChat = false;
    this.chosenHere = false;
    this.draw();
  }

  openingNotice(message: string): void {
    showTextNotice(this.textNote, message);
  }

  get empty(): boolean {
    return !this.busy && !this.input.value && !this.tray?.count && !this.focusTouched && !this.chosenHere && !this.mcpOff.length && !this.privateChat;
  }

  /** Called when the current account's view changes without opening a new page. */
  refresh(): void {
    if (this.shown && !this.busy) this.draw();
  }

  /** The stage as it is before anything is begun. */
  private unstage(): void {
    this.starting?.clear();
    this.element.classList.remove("begun");
  }

  private fitter: DraftFit | null = null;
  /** The choices open over the input keep the size they opened at, as
   *  more answers come only growing (`steady.ts`). */
  private popSteady: Steady | null = null;
  private agentPanel: AgentPanel | null = null;

  /** The account's MCP servers for the panel, for the login the conversation
   *  begins in: the one chosen, not the tab being looked at. */
  private serversOf(servers: NonNullable<NewTalkOptions["servers"]>): FocusServers {
    const shown = servers(() => this.options.draft.login);
    return {
      ...shown,
      off: () => this.mcpOff,
      changed: (off) => {
        this.mcpOff = off;
      },
    };
  }

  private fit(): void {
    this.fitter ??= new DraftFit(this.input);
    this.fitter.fit();
  }

  /** Files come with the first words: picked with the paperclip, pasted,
   *  or dropped onto the page. */
  private attaching(attach: NonNullable<NewTalkOptions["attach"]>): void {
    const tray = new AttachTray(
      attach.words,
      {
        upload: async (source, _name, progress) => {
          if (!this.uploads) throw new Error(attach.words.accountMismatch);
          return this.uploads.upload(source, progress);
        },
      },
      () => {
        if (this.tray?.count && this.pick) this.pinned = true;
        this.drawStart();
      },
      true,
    );
    this.tray = tray;
    this.element.querySelector(".composer-tray")!.replaceWith(tray.element);
    const pick = this.element.querySelector<HTMLInputElement>(".composer-pick")!;
    const shot = this.element.querySelector<HTMLInputElement>(".composer-shot")!;
    // As in a conversation: the camera in the paperclip's menu on a phone.
    wireAttach(this.element, this.element.querySelector<HTMLButtonElement>(".composer-attach")!, this.element.querySelector<HTMLElement>(".composer-menus")!, attach.words, {
      files: () => pickFiles(pick, (files) => tray.addFiles(files), (why) => this.refuseFile(why)),
      photo: () => shot.click(),
      stored:()=>{this.storedPicker=pickStored(attach.library,attach.english,()=>this.options.draft.login,file=>tray.addStored(file));},
    });
    for (const input of [pick, shot]) {
      input.addEventListener("change", () => {
        if (input.files) tray.addFiles(input.files);
        input.value = "";
        this.input.focus();
      });
    }
    this.input.addEventListener("paste", (event) => {
      const files = [...(event.clipboardData?.files ?? [])];
      if (!files.length) return;
      // Pasted files are attached; pasted words still go into the words.
      if (!event.clipboardData?.getData("text/plain")) event.preventDefault();
      tray.addFiles(files);
    });
    const veil = document.createElement("div");
    veil.className = "drop-veil";
    veil.hidden = true;
    veil.innerHTML = `<div class="drop-card">${glyph("attach", 22)}<span>${escape(this.options.words.dropHere)}</span></div>`;
    this.element.append(veil);
    // In a browser, files dragged over the page; in the shell, the window
    // takes the drop and gives their paths, heard while the page is shown.
    let depth = 0;
    this.element.addEventListener("dragenter", (event) => {
      if (!event.dataTransfer?.types.includes("Files")) return;
      depth += 1;
      veil.hidden = false;
    });
    this.element.addEventListener("dragleave", () => {
      depth = Math.max(0, depth - 1);
      if (!depth) veil.hidden = true;
    });
    this.element.addEventListener("dragover", (event) => {
      if (event.dataTransfer?.types.includes("Files")) event.preventDefault();
    });
    this.element.addEventListener("drop", (event) => {
      depth = 0;
      veil.hidden = true;
      if (!event.dataTransfer?.files.length) return;
      event.preventDefault();
      if (!this.busy) tray.addFiles(event.dataTransfer.files);
    });
    this.listen = () =>
      attach.drops?.({
        over: (over) => {
          if (this.element.isConnected) veil.hidden = !over;
        },
        dropped: (paths) => {
          veil.hidden = true;
          if (this.element.isConnected && !this.busy) tray.addPaths(paths);
        },
      }) ?? null;
  }

  private listen: () => (() => void) | null = () => null;

  private routeFiles(option: Option | null): void {
    const { attach, draft, store } = this.options;
    if (!attach || this.busy) return;
    const route = option && { ...option, town: this.town, login: draft.login };
    if (route && this.uploads?.same(route)) return;
    if (this.uploads) this.tray?.reset();
    this.uploads = route && new NewUploads(attach, route, () => draft.active(store.whole.peek()));
  }

  /** The option chosen, as it stands now. */
  private chosenOption(): Option | null {
    return this.choices.lookup(this.pick)?.option ?? null;
  }

  private openers(world: WorldNow | null): { all: Login[]; chosen: Login | null } {
    return { all: world ? authors(world, this.options.town) : [], chosen: this.options.draft.login };
  }

  /** The machine an option's agent lives on, where the user may work on
   *  it. */
  private lives(world: WorldNow | null, option: Option | null): Machine | null {
    if (!option || option.assistant) return null;
    return machineNamed(world, option.machine);
  }

  /** The agents the user may begin with: the machines as the user holds
   *  them, a row a login, in one table (`./agent-picker`). */
  private picker(lines: Line[]): PickerMachine[] {
    const { words } = this.options;
    const now = this.options.store.clock.peek();
    return lines.map((line) => {
      const assistant = line.options.find((option) => option.assistant)?.assistant ?? null;
      const notes =
        line.hold === "assist"
          ? [words.assistFrom(line.owner ?? ""), assistant?.until ? words.assistUntil(new Date(assistant.until), now) : ""]
          : [line.here ? words.here : "", line.owner && line.hold !== "mine" ? words.ownedBy(line.owner) : ""];
      const facts = this.choices.machineOf(line);
      const form = facts?.form === "laptop" ? "laptop" : facts?.form === "server" ? "server" : "desktop";
      return {
        hold: line.hold === "others" ? (line.shared ? "shared" : "others") : line.hold,
        // Agents assisting the user are listed as whose, never by their machine.
        written: line.hold === "assist" ? words.assistAgents(line.owner ?? "") : line.written,
        owner: line.owner,
        form,
        online: line.online,
        notes: [...notes, line.online === false ? words.offline : ""].filter(Boolean),
        rows: line.options.map((option) => this.choices.row(option, line, this.pick)),
      };
    });
  }

  /** A short list to choose one from, the chosen one marked. */
  private list(kind: Pop, label: string, choices: Choice[], chosen: string): string {
    return `<div class="pop-list" role="radiogroup" aria-label="${escape(label)}">${choices
      .map((choice) => {
        const on = choice.value === chosen;
        return `<button type="button" class="pop-row${on ? " chosen" : ""}" role="radio" aria-checked="${on}" data-choice="${kind}" data-value="${escape(choice.value)}"${choice.disabled ? " disabled" : ""}><span class="pop-label">${escape(choice.label)}</span>${choice.note ? `<span class="choice-note">${escape(choice.note)}</span>` : ""}</button>`;
      })
      .join("")}</div>`;
  }

  /** A few answers as pills, the chosen one washed in clay. */
  private pills(kind: "account", label: string, choices: Choice[], chosen: string): string {
    return `<div class="choice-options" role="radiogroup" aria-label="${escape(label)}">${choices
      .map((choice) => {
        const on = choice.value === chosen;
        return `<button type="button" class="choice${on ? " chosen" : ""}" role="radio" aria-checked="${on}" data-choice="${kind}" data-value="${escape(choice.value)}"${choice.disabled ? " disabled" : ""}>${escape(choice.label)}${choice.note ? `<span class="choice-note">${escape(choice.note)}</span>` : ""}</button>`;
      })
      .join("")}</div>`;
  }

  /** Opens one label's choices, or with null closes what is open. */
  private choose(pop: Pop | null): void {
    // The machines and folders open at their list, wherever they were left.
    if (this.opened === "focus" && pop !== "focus") this.focusPanel.reset();
    if (pop) {
      this.models.hide();
      layerOpened({ isOpen: () => this.opened === pop && this.element.isConnected, close: () => this.choose(null) });
    }
    const opening = pop !== null && pop !== this.opened;
    this.opened = pop;
    this.popSteady ??= new Steady(this.pop, true);
    this.popSteady.free();
    this.draw();
    if (opening && pop !== "agent") this.popSteady.hold();
  }

  private click(event: Event): void {
    const target = (event.target as HTMLElement).closest<HTMLButtonElement>("button[data-pop], [data-choice]");
    if (!target || target.disabled || this.busy) return;
    if (target.dataset.pop) {
      const pop = target.dataset.pop as Pop;
      this.choose(this.opened === pop ? null : pop);
      return;
    }
    const value = target.dataset.value ?? "";
    switch (target.dataset.choice) {
      case "privacy":
        this.choose(null);
        this.privateChat = !this.privateChat;
        this.draw();
        this.context.querySelector<HTMLElement>(".talk-privacy")?.focus({preventScroll:true});
        return;
      case "pick": {
        const selected = this.choices.lookup(value);
        if (!selected || !this.choices.startable(selected.option, selected.line)) return;
        remember("agent", selected.option.agent);
        this.pick = value;
        this.pinned = true;
        this.model = null;
        this.effort = null;
        this.chosenHere = false;
        this.opened = null;
        break;
      }
      case "account": {
        const { all, chosen } = this.openers(this.options.store.world.peek());
        const login = all.find((one) => `${one.hub}/${one.account}` === value);
        if (login && (!chosen || !sameLogin(chosen, login))) this.options.switchAuthor(login);
        return;
      }
      case "town":
        this.town = value || null;
        // Another project: its machines and places, whatever was chosen.
        this.focusTouched = false;
        this.opened = null;
        break;
      default:
        return;
    }
    this.draw();
    if (!this.opened && !coarse()) this.input.focus({ preventScroll: true });
  }

  private draw(): void {
    const { words, store } = this.options;
    const world = store.world.peek();
    const lines = this.choices.lines(world);
    const picked = this.choices.lookup(this.pick);
    if (!this.busy && !this.pinned && (!picked || !this.choices.startable(picked.option, picked.line))) {
      const agent = remembered("agent");
      const available = (line: Line, kind: string | null = null) =>
        line.options.find((option) => (!kind || option.agent === kind) && this.choices.startable(option, line));
      const here = lines.find((line) => line.here);
      const there = this.machine && lines.find((line) => line.written === this.machine);
      if (!this.choices.askingAll || !picked) {
        let chosen = there ? available(there) : undefined;
        if (!chosen && here) chosen = available(here, agent) ?? available(here);
        for (const line of lines) {
          if (chosen) break;
          chosen = available(line);
        }
        if (chosen) this.pick = chosen.key;
      }
    }
    const selected = this.choices.lookup(this.pick);
    const option = selected?.option ?? null;
    const line = selected?.line ?? null;
    const logins = this.openers(world);
    const login = logins.chosen;
    // The projects of the account it works for, wherever the agent lives: a
    // project's machines are where it works, not where its agents may be.
    const group = login ? groupsOf(world).find((one) => sameLogin(one.login, login)) : null;
    const towns: Choice[] = [
      { value: "", label: words.outsideProject },
      ...(world?.towns ?? [])
        .filter((town) => !!option && (!group || group.towns.includes(town.town)))
        .map((town) => ({ value: town.town, label: town.record.name })),
    ];
    if (!this.busy) this.settleFocus(world);
    const ready = !!selected && this.choices.startable(selected.option, selected.line);
    const title = this.town ? world?.towns.find((one) => one.town === this.town)?.record.name : null;
    this.stage.draw(title ?? this.town ?? words.title, option, line, line ? this.choices.machineOf(line)?.form : undefined, {
      author: login && logins.all.length > 1 ? loginLabel(login) : null,
      checking: this.choices.askingAll,
      ready,
      alternatives: !ready && lines.some((one) => one.options.some((item) => this.choices.startable(item, one))),
      choosing: this.opened === "agent",
    });
    this.drawContext(option, line, towns, world);
    this.drawPop(lines, logins, towns);
    this.drawModel();
    this.routeFiles(option);
    this.input.placeholder = this.privateChat
      ? words.english ? "Private chat. Read memory only" : "隐私会话，可查阅已有记忆"
      : words.say(option ? programName(option.agent) : null);
    this.input.setAttribute("aria-label", this.input.placeholder);
    this.drawStart();
  }

  /** The labels over the input: the agent, as its program and the machine
   *  it lives on; the project; the machines and folders it is pointed at.
   *  Each opens its choices. */
  private drawContext(option: Option | null, line: Line | null, towns: Choice[], world: WorldNow | null): void {
    const { words, focusWords } = this.options;
    const label = (pop: Pop, mark: Parameters<typeof glyph>[0], body: string, title: string, extra = "") =>
      `<button type="button" class="talk-chip${extra}" data-pop="${pop}" aria-haspopup="dialog" aria-expanded="${this.opened === pop}" aria-label="${escape(title)}" title="${escape(title)}">${glyph(mark, 16)}${body}${glyph("chevron", 12)}</button>`;
    const chips: string[] = [];
    if (option && line) {
      const who = this.choices.who(option, line);
      const asking = !this.choices.factsOf(option) && this.choices.askingAll;
      const assistant = option.assistant;
      const sub = assistant ? [words.assistFrom(assistant.owner ?? ""), assistant.until ? words.assistUntil(new Date(assistant.until), this.options.store.clock.peek()) : ""].filter(Boolean).join(" ") : option.written;
      const said = [programName(option.agent), sub, who].filter(Boolean).join(" ");
      chips.push(
        label(
          "agent",
          markOf(option.agent),
          `<span class="talk-chip-name">${escape(sub)}</span>${who ? `<span class="talk-chip-sub who">${escape(who)}</span>` : ""}${asking ? `<span class="talk-chip-sub">${escape(words.asking)}</span>` : ""}`,
          option.assistant ? `${said}
${words.assistantWorks(option.assistant.owner ?? "")}` : said,
          option.assistant ? " assist" : "",
        ),
      );
    } else {
      chips.push(label("agent", "agents", `<span class="talk-chip-name">${escape(this.choices.askingAll ? words.asking : words.agent)}</span>`, words.agent, " empty"));
    }
    if (towns.length > 1 || this.town) {
      const name = this.town ? (world?.towns.find((one) => one.town === this.town)?.record.name ?? this.town) : words.outsideProject;
      chips.push(label("town", "folder", `<span class="talk-chip-name">${escape(name)}</span>`, `${words.project}\n${name}`, this.town ? "" : " quiet"));
    }
    if (option) {
      const summary = focusSummary(this.focus, focusWords);
      chips.push(
        summary
          ? label("focus", "machine", summary.html, `${focusWords.title}\n${summary.said}`)
          : label("focus", "machine", `<span class="talk-chip-name">${escape(focusWords.none)}</span>`, focusWords.title, " quiet"),
      );
    }
    const privacy = words.english ? "Private chat" : "隐私会话";
    const hint = words.english ? "This chat can read memories without contributing to them." : "本次对话不交给记忆智能体，仍可读取已有记忆。";
    chips.push(`<button type="button" data-choice="privacy" class="talk-chip talk-privacy" aria-label="${privacy}" title="${hint}" aria-pressed="${this.privateChat}">
      ${glyph(this.privateChat ? "lock" : "shield", 17)}<span>${privacy}</span></button>`);
    const html = chips.join("");
    if (this.context.innerHTML !== html) this.context.innerHTML = html;
  }

  /** The choices of the label open, risen over the input; on a phone, a
   *  sheet from the bottom. */
  private drawPop(lines: Line[], logins: { all: Login[]; chosen: Login | null }, towns: Choice[]): void {
    const { words } = this.options;
    const pop = this.pop;
    if (this.opened !== "agent") this.releaseAgents();
    pop.hidden = !this.opened;
    pop.dataset.pop = this.opened ?? "";
    // The machines and folders draw themselves, and keep where the user
    // has walked to while the rest of the page is drawn again.
    if (this.opened === "focus") {
      if (pop.firstElementChild !== this.focusPanel.element || pop.childElementCount !== 1) pop.replaceChildren(this.focusPanel.element);
      this.focusPanel.refresh();
      return;
    }
    let html = "";
    if (this.opened === "agent") {
      if (!this.agentPanel) {
        this.agentPanel = new AgentPanel(words, this.chosenOption()?.agent ?? null);
        pop.replaceChildren(this.agentPanel.element);
        pop.setAttribute("aria-label", words.agent);
      }
      this.agentPanel.update(this.picker(lines), this.options.store.clock.peek().getTime(), this.authorChoices(logins));
      return;
    } else if (this.opened === "town") {
      html = `<h3 class="picker-title">${escape(words.project)}</h3>${this.list("town", words.project, towns, this.town ?? "")}`;
    }
    if (pop.innerHTML !== html) {
      const scroll = pop.scrollTop;
      pop.innerHTML = html;
      pop.scrollTop = scroll;
    }
    this.popSteady?.settle();
  }

  private releaseAgents(): void {
    if (!this.agentPanel) return;
    this.agentPanel.destroy();
    this.agentPanel = null;
    this.pop.removeAttribute("aria-label");
  }

  private authorChoices(logins: { all: Login[]; chosen: Login | null }): string {
    const { words } = this.options;
    return logins.all.length > 1
        ? `<div class="pop-section"><h3 class="picker-title">${escape(words.account)}</h3>${this.pills(
            "account",
            words.account,
            logins.all.map((one) => ({ value: `${one.hub}/${one.account}`, label: loginLabel(one) })),
            logins.chosen ? `${logins.chosen.hub}/${logins.chosen.account}` : "",
          )}</div>`
        : "";
  }

  /** The machines its account may use: where it lives and those the
   *  account may work on; for an assisting agent, the account's own. */
  private focusPlaces(option = this.chosenOption()): FocusPlace[] {
    const world = this.options.store.world.peek();
    const login = this.options.draft.login;
    const lives = this.lives(world, option);
    const machines = option?.assistant ? (login ? filePlaces(world, login) : []) : lives ? workPlaces(world, lives, login) : [];
    return machines.map((machine) => focusPlace(world, machine));
  }

  /** The places the project chosen names on a machine. */
  private projectMarks(machine: string): { name: string; path: string }[] {
    const record = this.town ? this.options.store.world.peek()?.towns.find((one) => one.town === this.town)?.record : null;
    const name = machine.split(".")[0];
    return (record?.places ?? []).filter((place) => place.machine === name || place.machine === machine).map((place) => ({ name: place.what, path: place.path }));
  }

  /** The machines and folders, kept to those its account may use; in a
   *  project, until the user changes them, its machines and the places
   *  its record lists on them. */
  private settleFocus(world: WorldNow | null): void {
    const places = this.focusPlaces();
    if (!places.length) return;
    let focus = this.focus;
    if (!this.focusTouched && this.focusFrom?.town !== this.town) {
      focus = this.projectFocus(world, places);
      this.focusFrom = { town: this.town };
    } else {
      focus = { machines: focus.machines.filter((one) => places.some((place) => place.written === one.machine)) };
    }
    if (JSON.stringify(focus) === JSON.stringify(this.focus)) return;
    this.focus = focus;
    if (this.opened !== "focus") this.focusPanel.set(focus);
  }

  private projectFocus(world: WorldNow | null, places: FocusPlace[]): Focus {
    const record = this.town ? world?.towns.find((one) => one.town === this.town)?.record : null;
    if (!record) return noFocus();
    return {
      machines: record.machines.flatMap((name) => {
        const place = places.find((one) => one.name === name);
        const folders = [...new Set(record.places.filter((listed) => listed.machine === name).map((listed) => listed.path))];
        return place ? [{ machine: place.written, folders }] : [];
      }),
    };
  }

  /** The model and effort, as the conversation's own chip and panel show
   *  them: the chosen login's models, the one chosen here, else the one
   *  the account's preferences name, else the one chosen last on this
   *  device for this agent, else the program's default. */
  private drawModel(): void {
    const option = this.chosenOption();
    const models = this.choices.modelsOf(option);
    const agent = option?.agent ?? "";
    const account = option ? (this.options.defaults?.of(this.options.draft.login, agent) ?? null) : null;
    const here = this.chosenHere ? this.model : null;
    const model =
      models.find((m) => m.model === here) ??
      models.find((m) => m.model === account?.model) ??
      models.find((m) => m.model === keptModel(agent)) ??
      models.find((m) => m.is_default) ??
      models[0] ??
      null;
    this.model = model?.model ?? null;
    const efforts = model?.reasoning_efforts.map((e) => e.effort) ?? [];
    this.effort =
      [this.chosenHere ? this.effort : null, account?.effort, keptEffort(agent, this.model), model?.default_reasoning_effort].find((e) => e && efforts.includes(e)) ?? null;
    const offers: Offers = {
      controls: models.length ? ["model"] : [],
      commands: [],
      models: models.map((m) => ({
        id: m.model,
        name: m.display_name,
        description: m.description || null,
        efforts: m.reasoning_efforts.map((e) => e.effort),
        default_effort: m.default_reasoning_effort || null,
        default: m.is_default,
        service_tiers: [],
        default_service_tier: null,
      })),
      model: this.model,
      effort: this.effort,
      service_tier: null,
      usage: null,
    };
    this.models.update(offers);
  }

  /** A file offered that cannot be taken, said under the words. */
  private refuseFile(why: string): void {
    this.note.textContent = why;
    this.note.classList.add("refused");
  }

  private drawStart(): void {
    const selected = this.choices.lookup(this.pick);
    const said = this.input.value.trim() !== "" || (this.tray?.count ?? 0) > 0;
    const world = this.options.store.world.peek();
    const townExists = !this.town || world?.towns.some((one) => one.town === this.town);
    this.start.disabled = this.busy || this.retired || !!this.tray?.sending || !selected || !this.choices.startable(selected.option, selected.line) || !townExists || !said;
  }

  /** Claude starts on a machine only once the user has let it work
   *  without asking there: asked now, when it is needed. Not knowing is
   *  not a no; Claude Code then says for itself. */
  private async allowed(option: Option): Promise<boolean> {
    const facts = this.choices.factsOf(option);
    if (facts?.unattended?.kind !== "known" || facts.unattended.value) return true;
    const several = this.choices.several(option.written, "claude");
    const home: ConsentHome = { dir: homeChoice(facts), label: several ? homeLabel(facts, this.options.homeWords) : null };
    if (!this.options.allowClaude || !(await this.options.allowClaude(option.machine, this.options.words.allowAndStart, home))) return false;
    facts.unattended = { kind: "known", value: true };
    this.draw();
    return true;
  }

  private async submit(): Promise<void> {
    const raw = this.input.value;
    const text = raw.trim();
    const option = this.chosenOption();
    const { draft, store, words } = this.options;
    const world = store.world.peek();
    if (this.busy || !option || this.start.disabled || (!text && !this.tray?.count) || !world || !draft.matches(world)) return;
    const { login } = draft;
    const selection = {
      agent: option.agent, machine: option.written, home: option.home,
      town: this.town, model: this.model, effort: this.effort,
      account: login ? { hub: login.hub, account: login.account } : null,
      focus: structuredClone(this.focus), mcpOff: [...this.mcpOff], privateChat:this.privateChat,
    };
    const going = [...(this.tray?.held ?? [])];
    // The permission sheet and the uploads are part of the same submission.
    // No later change of agent or account can take over between files.
    this.busy = true;
    this.choose(null);
    this.models.hide();
    this.drawStart();
    this.note.classList.remove("refused");
    this.note.title = "";
    let staged = false;
    try {
      if (option.agent === "claude" && !(await this.allowed(option))) return;
      if (!draft.active(store.whole.peek()) || this.retired) return;
      if (raw !== this.input.value || going.some((file) => !this.tray?.held.includes(file))) return;
      draft.selected(option.key);
      remember("agent", option.agent);
      keepChoice(option.agent, selection.model, selection.effort);
      if (this.starting) {
        this.starting.begin({
          text,
          attached: going.map(({ name, size, image, preview }) => ({ name, size, image, preview })),
        });
        draft.begin(raw);
        staged = true;
        this.tray?.setAside(going);
        this.element.classList.add("begun");
        this.input.value = "";
        this.fit();
      }
      if (going.length && this.tray) {
        if (!this.starting) this.note.textContent = words.sendingFiles;
        try {
          await this.tray.sendAll(going);
        } catch (error) {
          throw new NotSent(String(error));
        }
      }
      if (!draft.active(store.whole.peek())) return;
      if (!this.starting) this.note.textContent = words.starting;
      const { to: address, delivery } = await this.options.begin({
        ...selection, text, attachments: going.map((item) => item.ref as Attachment),
      }, () => {
        if (this.retired || !draft.active(store.whole.peek())) return;
        if (this.starting) this.starting.status("", "waiting");
        else this.note.textContent = openingMessage("waiting", words.english);
      });
      if (this.retired) return;
      if (!staged && this.input.value === raw) this.input.value = "";
      this.input.value = draft.finish(true, this.input.value);
      this.fit();
      this.tray?.went(going);
      this.uploads = null;
      this.pinned = !!this.input.value || !!this.tray?.count;
      this.town = this.options.town;
      this.focusTouched = false;
      this.focusFrom = null;
      this.focus = noFocus();
      this.mcpOff = [];
      this.privateChat = false;
      this.focusPanel.set(this.focus);
      this.note.textContent = "";
      const shownSeed = this.starting?.seed() ?? null;
      const seed = shownSeed && { ...shownSeed, delivery };
      seed?.attached.forEach((item, index) => {
        const file = going[index]?.ref as Attachment | undefined;
        if (item.image && file?.sha256) { item.kept = file; item.digest = file.sha256; }
      });
      if (!this.shown) this.unstage();
      this.busy = false;
      this.options.opened(address, seed, this.shown);
    } catch (error) {
      if (this.retired) return;
      this.tray?.putBack(going);
      const unknown = unconfirmed(error);
      const why = error instanceof Error || unknown ? error.message : String(error);
      if (this.starting && staged) {
        this.starting.status(error instanceof NotSent ? `${words.filesNotSent}: ${why}` : why, unknown ? "unconfirmed" : undefined);
        this.input.value = draft.finish(false, this.input.value);
        this.fit();
      } else {
        this.note.textContent = unknown ? openingMessage("unconfirmed", words.english)
          : error instanceof NotSent ? words.filesNotSent : words.notOpened(why);
        this.note.title = error instanceof NotSent ? "" : why;
        this.note.classList.add("refused");
      }
    } finally {
      this.busy = false;
      if (!this.retired && this.shown) this.draw();
    }
  }
}

/** A file attached to the first words did not reach the machine; the tray
 *  says which, and why. */
class NotSent extends Error {}
