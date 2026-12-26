// The navigation list stays short even when a whole team needs attention.
// Browsing all colleagues is a view of the sidebar, never another chat.
import { glyph } from "../conversation/glyphs";
import { states } from "../teams/model";
import { escape } from "../conversation/prose";
import type { WorldNow } from "../world/bridge";
import { titleOf } from "../world/names";
import type { ResidentNow } from "../world/world";
import type { Place } from "./places";
import type { ShellWords } from "./words";
import { key, type Branch } from "./talk-families";
import { separateKey, teamFolders, type FolderIndex, type TeamFolder } from "./team-folders";
import "./sidebar-teams.css";

const PREVIEW = 5;
type Draw = (r: ResidentNow) => string;
interface Target {
  id: string;
  group: string | null;
  key: string;
}

function shortlist(children: Branch[]): Branch[] {
  const first: Branch[] = [];
  for (const state of states) {
    for (const child of children) {
      if (child.state === state) first.push(child);
      if (first.length === PREVIEW) return first;
    }
  }
  return first;
}

export class SidebarTeams {
  private readonly cache = new WeakMap<ResidentNow[], FolderIndex>();
  private readonly previews = new WeakMap<TeamFolder, Branch[]>();
  private readonly open = new Set<string>();
  private readonly folded = new Set<string>();
  private readonly targets = new Map<string, Target>();
  private network = "";
  private selected = "";
  private looking: Target | null = null;
  directory: TeamFolder | null = null;
  member: Branch | null = null;

  constructor(private readonly words: ShellWords) {}

  select(network: string, place: Place): void {
    this.directory = null;
    this.member = null;
    this.targets.clear();
    if (this.network !== network) {
      this.network = network;
      this.open.clear();
      this.folded.clear();
      this.close();
    }
    const next = place.kind === "talk" ? key(place.address) : "";
    if (this.selected !== next) {
      this.selected = next;
      this.folded.clear();
    }
  }

  close(): string | null {
    const id = this.looking?.id ?? null;
    this.looking = null;
    this.directory = null;
    this.member = null;
    return id;
  }

  press(target: Element): boolean {
    const button = target.closest<HTMLButtonElement>("[data-team]");
    if (!button) return false;
    const id = button.dataset.team!;
    if (button.hasAttribute("data-team-all")) {
      this.looking = this.targets.get(id) ?? null;
    } else if (button.getAttribute("aria-expanded") === "true") {
      this.open.delete(id);
      this.folded.add(id);
    } else {
      this.folded.delete(id);
      this.open.add(id);
    }
    return true;
  }

  rows(world: WorldNow | null, rows: ResidentNow[], group: string | null, limit: number, draw: Draw): { html: string; more: boolean } {
    let index = this.cache.get(rows);
    if (!index) {
      index = teamFolders(world, rows);
      this.cache.set(rows, index);
    }
    const selected = index.byAddress.get(this.selected);
    const current = new Map<TeamFolder, Branch>();
    let child: Branch | null = selected ?? null;
    while (child?.parent) {
      current.set(child.parent, child);
      child = child.parent;
    }
    if (child) {
      const folder = index.detached.get(separateKey(child) ?? "");
      if (folder) current.set(folder, child);
    }
    const wanted = this.looking?.group === group ? this.looking.key : null;
    const browsing = wanted ? index.byAddress.get(wanted) ?? index.detached.get(wanted) : null;
    if (browsing?.children.length) {
      this.directory = browsing;
      this.member = current.get(browsing) ?? null;
    }
    const render = (b: TeamFolder): string => {
      const row = b.row ? draw(b.row) : "";
      if (!b.children.length) return row;
      const id = JSON.stringify([group, b.key]);
      this.targets.set(id, { id, group, key: b.key });
      const child = current.get(b);
      const open = this.open.has(id) || (!!child && !this.folded.has(id));
      const { count, waiting, busy, queued } = b.team;
      const label = this.words.teamSize(count);
      const state = this.words.teamWork(waiting, busy, queued);
      const name = b.row === null ? this.words.colleagueFor(b.asker) : titleOf(b.row) ?? b.row.about.id;
      const hint = [name, label, state].filter(Boolean).join("　");
      const owner = b.row === null ? `<span class="team-source">${escape(b.asker)}</span>` : "";
      const tone = waiting ? " waiting" : busy ? " working" : "";
      const tag = escape(id);
      const large = b.children.length > PREVIEW;
      const all = escape(this.words.viewTeam(count));
      const find = large ? `<button type="button" class="team-find" data-team="${tag}" data-team-all aria-label="${all}" title="${all}">${glyph("search", 16)}</button>` : "";
      let body = "";
      if (open) {
        let shown = this.previews.get(b);
        if (!shown) {
          shown = shortlist(b.children);
          this.previews.set(b, shown);
        }
        if (child && !shown.includes(child)) shown = [...shown.slice(0, PREVIEW - 1), child];
        const next = large ? `<li><button type="button" class="team-more" data-team="${tag}" data-team-all><span>${all}</span>${glyph("chevron", 14)}</button></li>` : "";
        body = `<ul class="team-rows" aria-label="${escape(label)}">${shown.map(render).join("")}${next}</ul>`;
      }
      return row + `<li class="sidebar-team${b.row ? "" : " separate-team"}" data-key="team:${tag}">
        <div class="team-head"><button type="button" class="team-toggle${tone}${child && !open ? " current-team" : ""}" data-team="${tag}" aria-expanded="${open}" aria-label="${escape(hint)}" title="${escape(hint)}">
          ${glyph("chevron", 14)}<span class="team-label">${escape(label)}</span>${state ? `<span class="team-work">${escape(state)}</span>` : ""}${owner}
        </button>${find}</div>${body}</li>`;
    };
    const roots = index.roots.filter((b, i) => i < limit || b.waiting || b.team.waiting || current.has(b) || b === selected || b === browsing);
    return { html: roots.map(render).join(""), more: index.byAddress.size > limit };
  }
}
