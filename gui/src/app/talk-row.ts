// One conversation as a line in a list: which agent, its name, whether it
// works or waits, and on what kind of device it lives. The marks stand in
// fixed columns, so a long name never moves them; the name is cut short and
// whole on hover, and the device says its name and system on hover or a
// long press (`world-gui.md`, 用词). On hover the marks give way to archiving
// it, or bringing it back, at once and a "⋯" for all that can be done to it
// (`talk-menu.ts`); a touch screen presses long for the same.

import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import type { Address } from "../world/events";
import type { WorldNow } from "../world/bridge";
import { agentName, osName, titleOf } from "../world/names";
import type { MachineFacts, ResidentNow } from "../world/world";
import type { TeamWords } from "../teams/words";
import { link, type Place } from "./places";
import { machinesOf } from "./reach";
import { isUnreached, residentsOf, unreachedOf } from "./store";
import type { TalkActs } from "./talk-acts";

export interface TalkRowWords {
  /** "Claude laptop". */
  someone(agent: string, machine: string): string;
  /** An agent assisting the user, as whose it is, never its machine. */
  someoneAssisting(agent: string, owner: string): string;
  busy(lasted: string): string;
  waiting: string;
  /** Its machine is away: the conversation is listed as it last was. */
  offline: string;
  span(ms: number): string;
  /** The kind of device, for a screen reader: "laptop". */
  device(form: "desktop" | "laptop" | "server"): string;
  /** It was forked from another conversation. */
  forked: string;
  colleagueFor(asker: string): string;
  team: TeamWords;
  /** Another account opened it, on a machine shared with the user. */
  openedBy(account: string): string;
  /** It was sealed for good, as Claude's safety classifier stopped it. */
  sealed: string;
}

/** What a row says of the user's own acts on it. */
export interface RowActs {
  more: string;
  archive: string;
  restore: string;
  /** Its machine is there to be asked now: archiving goes ahead. */
  reachable: boolean;
  deleting: string;
  /** It is being deleted. */
  isDeleting: boolean;
  /** Its name is a field now, holding this. */
  renaming: string | null;
  /** A line of context in the focused team directory. */
  detail?: string;
}

/** The conversations of the World a list shows, as the user's acts on them
 *  show them. Colleagues remain searchable even while folded under their
 *  requester in the sidebar. Native sessions and side forks stay separate. */
export function talksOf(world: WorldNow | null, acts: TalkActs): { listed: ResidentNow[]; archived: ResidentNow[] } {
  const every = byRecent(
    [...residentsOf(world, true), ...unreachedOf(world, true)]
      .filter((r) => !r.about.side && (r.about.world_started || r.about.native_resumed) && !r.benched)
      .map((r) => acts.view(r)),
  );
  return { listed: every.filter((r) => !r.removed), archived: every.filter((r) => r.removed) };
}

export function byRecent(residents: ResidentNow[]): ResidentNow[] {
  // Each one's moment is read once, not at every comparison.
  const stirred = residents.map((r) => ({ r, at: Date.parse(r.now?.since ?? r.about.born_at) }));
  return stirred.sort((a, b) => b.at - a.at).map(({ r }) => r);
}

/** Each machine's facts by name, for the device marks. */
export function factsByMachine(world: WorldNow | null): Map<string, MachineFacts> {
  const facts = new Map<string, MachineFacts>();
  for (const machine of machinesOf(world)) if ("Ok" in machine.facts) facts.set(machine.written, machine.facts.Ok);
  return facts;
}

export function talkRow(world: WorldNow | null, r: ResidentNow, place: Place, now: Date, facts: Map<string, MachineFacts>, words: TalkRowWords, acts?: RowActs, assisting: string | null = null, when: string | null = null): string {
  const address: Address = { resident: r.about.id, machine: r.about.machine };
  const current = place.kind === "talk" && place.address.resident === address.resident && place.address.machine === address.machine;
  const agent = agentName(r.about.host.agent);
  // An agent assisting the user is said as whose it is: its machine is not the user's to see.
  const someone = assisting !== null ? words.someoneAssisting(agent, assisting) : words.someone(agent, r.about.machine);
  const name = titleOf(r) ?? someone;
  // What a machine away last said of a conversation is not said as now.
  const away = isUnreached(world, r);
  const archived = !!r.removed;
  const deleting = !!acts?.isDeleting;
  // Sealed for good (`agent-pause-risk-control`), it stays where it was, a
  // warning's mark in its agent's place and its name gone quiet: nothing
  // else of how it stands is said.
  const sealed = !!r.sealed;
  const live = !away && !archived && !sealed && !r.stopped && !r.benched;
  const waiting = live && !!(r.now?.waiting_for_user || r.now?.asked);
  const queued = live && !waiting && !!r.turn_queued;
  const busy = live && !queued && r.now?.activity === "busy";
  const state = deleting ? acts.deleting : sealed ? words.sealed : away ? words.offline : waiting ? words.waiting
    : queued ? words.team.states.queued : busy ? words.busy(words.span(now.getTime() - Date.parse(r.now!.since))) : "";
  const kind = deleting ? "deleting" : sealed ? "mark-sealed" : away ? "mark-away" : waiting ? "mark-ask" : busy ? "mark-busy" : "";
  const agentKey = r.about.host.agent;
  const host = sealed ? glyph("warning", 16)
    : glyph(agentKey === "claude" || agentKey === "codex" || agentKey === "antigravity" ? agentKey : "agents", 16);
  const known = facts.get(r.about.machine);
  // A node too old to say what it is runs on a computer more often than not.
  const form = known?.form ?? "desktop";
  const device = assisting !== null ? someone : [r.about.machine, known ? osName(known.os) : ""].filter(Boolean).join(" ");
  const named =
    acts?.renaming !== null && acts?.renaming !== undefined
      ? `<input class="talk-rename" value="${escape(acts.renaming)}" aria-label="${escape(name)}" spellcheck="false" autocomplete="off">`
      : `<span class="talk-name" title="${escape([name, name === someone ? "" : someone].filter(Boolean).join("\n"))}">${escape(name)}</span>`;
  // A fork, or one another account opened on a shared machine, says so
  // beside its name, quietly; who opened it is said where the pointer rests.
  const parent = r.about.origin.kind === "colleague" ? words.colleagueFor(r.about.origin.asked_by.resident) : "";
  const marks = acts?.renaming
    ? ""
    : [
        parent ? `<span class="talk-forked talk-parent-mark" title="${escape(parent)}" aria-label="${escape(parent)}">${glyph("colleague", 14)}</span>` : "",
        r.about.forked_from ? `<span class="talk-forked" title="${escape(words.forked)}" aria-label="${escape(words.forked)}">${glyph("fork", 13)}</span>` : "",
        r.openedBy ? `<span class="talk-forked talk-shared" title="${escape(words.openedBy(r.openedBy.account))}" aria-label="${escape(words.openedBy(r.openedBy.account))}">${glyph("person", 13)}</span>` : "",
      ].join("");
  const titled = marks ? `<span class="talk-named">${named}${marks}</span>` : named;
  // How it stands is its family's mark, written as by hand while it works
  // and in clay while it waits on the user; said in words to a screen reader
  // and on a pointer's rest over the mark. Being deleted says so in its place.
  const stateCell = deleting ? `<span class="talk-state">${escape(state)}</span>` : state ? `<span class="spoken">${escape(state)}</span>` : "";
  const tag = acts?.detail ? "div" : "li";
  return `<${tag} class="talk-item"${acts ? ` data-own-press data-machine="${escape(address.machine)}" data-resident="${escape(address.resident)}" data-key="${escape(address.machine)}:${escape(address.resident)}"` : ""}><a class="talk-row${kind ? ` ${kind}` : ""}${archived ? " archived" : ""}${current ? " current" : ""}" href="${link({ kind: "talk", address })}"${current ? ' aria-current="page"' : ""}>
    <span class="talk-host" title="${escape([agent, state].filter(Boolean).join("\n"))}">${host}</span>
    ${titled}
    ${stateCell}
    ${
      when !== null
        ? `<span class="talk-when">${escape(when)}</span>`
        : queued
          ? `<span class="talk-device" title="${escape(state + "\n" + device)}">${glyph("clock", 16)}</span>`
          : `<span class="talk-device" title="${escape(device)}" aria-label="${escape(assisting !== null ? device : `${words.device(form)} ${r.about.machine}`)}">${glyph(assisting !== null ? "colleague" : form, 16)}</span>`
    }
    ${acts?.detail ? `<span class="team-detail" title="${escape(acts.detail)}">${escape(acts.detail)}</span>` : ""}
  </a>${acts && !deleting ? quick(acts, archived, name, sealed) : ""}</${tag}>`;
}

/** Puts each mark at work under `root` on the page's own clock, once its
 *  rows are in the page: a list drawn again never starts a mark's writing
 *  over, and each conversation writes a little apart from the others. */
export function keepWriting(root: ParentNode): void {
  for (const host of root.querySelectorAll<HTMLElement>(".talk-row.mark-busy .talk-host")) {
    const id = host.closest<HTMLElement>("[data-resident]")?.dataset.resident ?? "";
    let apart = 0;
    for (const character of id) apart = (apart * 31 + character.charCodeAt(0)) % 10_000;
    for (const animation of host.getAnimations({ subtree: true })) animation.startTime = -apart;
  }
}

/** What shows at the row's end on hover: archiving it at once, or bringing
 *  it back, where its machine is there and it is not sealed; and its "⋯". */
function quick(acts: RowActs, archived: boolean, name: string, sealed: boolean): string {
  const now = archived ? acts.restore : acts.archive;
  const act = acts.reachable && !sealed
    ? `<button class="talk-quick-act" type="button" data-quick="${archived ? "restore" : "archive"}" aria-label="${escape(`${now} ${name}`)}" title="${escape(now)}">${glyph(archived ? "unarchive" : "archive", 16)}</button>`
    : "";
  return `<span class="talk-quick">${act}<button class="talk-more" type="button" aria-haspopup="menu" aria-expanded="false" aria-label="${escape(`${acts.more} ${name}`)}">${glyph("more", 18)}</button></span>`;
}
