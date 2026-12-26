// Inspect one large team without replacing the conversation, its draft or
// its split panes. The regular sidebar keeps its place behind this view.
import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import { Roster } from "../teams/roster";
import { composing } from "../typing";
import { agentName, titleOf } from "../world/names";
import type { MachineFacts } from "../world/world";
import { layerOpened, type Layer } from "./back";
import { link, type Place } from "./places";
import type { SidebarOptions } from "./sidebar";
import { addressOf, assistedBy, isUnreached } from "./store";
import { key, type Branch } from "./talk-families";
import type { TeamFolder } from "./team-folders";
import { TalkList } from "./talk-list";
import { keepWriting, talkRow } from "./talk-row";
import "./team-shelf.css";

export class TeamShelf {
  readonly element = document.createElement("section");
  private readonly roster: Roster<Branch>;
  private readonly talks: TalkList;
  private readonly parent: HTMLAnchorElement;
  private readonly locate: HTMLButtonElement;
  private readonly back: HTMLButtonElement;
  private readonly count: HTMLElement;
  private readonly layer: Layer = {
    isOpen: () => this.open && !this.element.closest("[inert]") && !!this.element.closest(".drawer-open"),
    close: () => this.close(),
  };
  private member = "";
  private route = "";
  private facts = new Map<string, MachineFacts>();

  constructor(private readonly opts: SidebarOptions, private readonly close: () => void) {
    const { words } = opts;
    const { back, current } = words.team;
    this.element.hidden = true;
    this.element.className = "team-shelf";
    this.element.innerHTML = `<div class="team-shelf-head">
      <button type="button" class="text-button team-return" title="${escape(back)}">${glyph("back",18)}${escape(back)}</button>
      <span class="team-total"></span>
    </div><div class="team-context">
      <a class="team-parent"></a><button type="button" class="icon-button team-locate" title="${escape(current)}" aria-label="${escape(current)}">${glyph("scan",18)}</button>
    </div>`;
    this.back = this.element.querySelector<HTMLButtonElement>(".team-return")!;
    this.parent = this.element.querySelector<HTMLAnchorElement>(".team-parent")!;
    this.count = this.element.querySelector<HTMLElement>(".team-total")!;
    this.locate = this.element.querySelector<HTMLButtonElement>(".team-locate")!;
    this.back.onclick = close;
    this.locate.onclick = () => this.reveal(true);
    this.roster = new Roster<Branch>({
      words: words.team, label: words.collaboration, filterAt: 0,
      key: (b) => b.key,
      state: (b) => b.state,
      terms: (b) => {
        const { row } = b;
        const { origin, host, model, machine, id } = row.about;
        const owner = assistedBy(opts.store.world.peek(), row);
        return [titleOf(row), origin.kind === "colleague" && origin.label, id, agentName(host.agent), model,
          owner ?? machine, words.team.states[b.state], row.team_goal && words.team.goals[row.team_goal.status]].filter(Boolean).join(" ");
      },
      held: () => this.talks.held,
      render: (b) => this.entry(b),
      painted: () => keepWriting(this.element),
    });
    this.element.append(this.roster.element);
    this.talks = new TalkList(this.element, {
      acts: opts.acts, menu: opts.menu, menuWords: opts.menuWords,
      reachable: (r) => !isUnreached(opts.store.world.peek(), r),
      redraw: () => this.roster.repaint(),
    });
    this.element.addEventListener("keydown", (event) => {
      if (event.key !== "Escape" || composing(event) || event.defaultPrevented) return;
      event.preventDefault();
      event.stopPropagation();
      close();
    });
  }

  get open(): boolean { return !this.element.hidden; }
  get held(): boolean { return this.talks.held; }

  private entry(b: Branch): string {
    const { store, words } = this.opts;
    const { row } = b;
    const world = store.world.peek();
    const owner = assistedBy(world, row);
    const goal = b.state === "offline" ? null : row.team_goal?.status;
    const place = owner !== null ? words.someoneAssisting(agentName(row.about.host.agent), owner) : row.about.machine;
    const detail = [words.team.states[b.state], goal && words.team.goals[goal], place].filter(Boolean).join("　");
    return talkRow(world, row, this.opts.place(), store.clock.peek(), this.facts, words, { ...this.talks.rowActs(row), detail }, owner);
  }

  private rows: Branch[] | null = null;

  show(group: TeamFolder, member: Branch | null, place: Place, facts: Map<string, MachineFacts>): boolean {
    const route = link(place);
    const opening = !this.open;
    if (!opening && this.route !== route && !member && (place.kind !== "talk" || key(place.address) !== group.key)) return false;
    const { words } = this.opts;
    this.route = route;
    this.facts = facts;
    this.element.hidden = false;
    const title = group.row === null ? words.colleagueFor(group.asker) : titleOf(group.row) ?? group.row.about.id;
    this.count.textContent = words.teamSize(group.children.length);
    this.parent.textContent = title;
    if (group.row) {
      this.parent.href = link({ kind: "talk", address: addressOf(group.row) });
      this.parent.setAttribute("aria-label", words.team.parent + ": " + title);
    } else {
      this.parent.removeAttribute("href");
      this.parent.removeAttribute("aria-label");
    }
    this.parent.title = title;
    this.locate.hidden = !member;
    if (this.rows !== group.children) {
      this.rows = group.children;
      this.talks.drawing(this.rows.map((one) => one.row));
    }
    this.roster.show(group.children);
    const selected = member?.key ?? "";
    if (this.member !== selected && selected) this.roster.reveal(selected);
    this.member = selected;
    if (opening) {
      layerOpened(this.layer);
      if (matchMedia("(pointer: fine)").matches) this.roster.focusSearch();
      else this.back.focus({ preventScroll: true });
    }
    return true;
  }

  reveal(focus = false): void {
    if (!this.open) return;
    if (this.layer.isOpen()) layerOpened(this.layer);
    if (this.member) this.roster.reveal(this.member, focus);
  }

  hide(): void {
    if (!this.open) return;
    this.element.hidden = true;
    this.member = "";
    this.rows = null;
    this.facts = new Map();
    this.parent.textContent = "";
    this.parent.removeAttribute("href");
    this.parent.removeAttribute("aria-label");
    this.parent.removeAttribute("title");
    this.talks.drawing([]);
    this.roster.reset();
  }
}
