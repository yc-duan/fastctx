// The settings page shows only work in flight for the selected account.
// Resolve the requester with the World's machine-qualified lookup, not a
// walk over every conversation for every visible colleague.
import { agentGlyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import { Roster } from "../teams/roster";
import { enTeam, zhTeam } from "../teams/words";
import { actsFor, type Login } from "../world/accounts";
import type { WorldNow } from "../world/bridge";
import { agentName, titleOf } from "../world/names";
import type { ResidentNow } from "../world/world";
import type { FeaturesWords } from "./features-words";
import { link } from "./places";
import { addressOf, assistedBy, residentAt, residentsOf } from "./store";
import { key } from "./talk-families";

export class WorkingList {
  private readonly roster: Roster<ResidentNow>;
  private world: WorldNow | null = null;

  constructor(private readonly words: FeaturesWords, english: boolean) {
    const labels = english ? enTeam : zhTeam;
    this.roster = new Roster<ResidentNow>({
      words: labels, label: words.now, filterAt: 8,
      key: (r) => key(addressOf(r)),
      state: (r) => r.now?.waiting_for_user || r.now?.asked ? "waiting" : r.turn_queued ? "queued" : "working",
      terms: (r) => [r.about.id, titleOf(r), r.about.origin.kind === "colleague" && r.about.origin.label,
        r.about.model, agentName(r.about.host.agent), this.info(r)].filter(Boolean).join(" "),
      render: (r) => {
        const task = titleOf(r) ?? r.about.id;
        const waiting = r.now?.waiting_for_user || r.now?.asked;
        const status = waiting ? labels.states.waiting : r.turn_queued ? labels.states.queued : labels.states.working;
        const info = status + "　" + this.info(r);
        return `<a class="${waiting ? "waiting" : ""}" href="${link({ kind: "talk", address: addressOf(r) })}" title="${escape(task + "\n" + info)}">
          ${agentGlyph(r.about.host.agent, 16)}<span>${escape(task)}</span><span class="feature-now-for">${escape(info)}</span></a>`;
      },
    });
  }

  private info(row: ResidentNow): string {
    const { origin } = row.about;
    const asker = origin.kind === "colleague" ? residentAt(this.world, origin.asked_by) : null;
    const name = asker ? titleOf(asker) ?? asker.about.id : origin.kind === "colleague" ? origin.asked_by.resident : "";
    const where = assistedBy(this.world, row) ?? row.about.machine;
    return [this.words.workingFor(name), where].filter(Boolean).join("　");
  }

  show(list: HTMLElement, world: WorldNow | null, login: Login | null): void {
    const rows = login ? residentsOf(world).filter((r) => r.about.origin.kind === "colleague"
      && actsFor(r.about.acting, login) && !r.sealed && !r.stopped && !r.benched
      && (r.turn_queued || r.now?.activity === "busy" || r.now?.waiting_for_user || r.now?.asked)) : [];
    this.world = world;
    if (!rows.length) {
      this.roster.reset();
      if (!list.querySelector(".feature-quiet")) list.innerHTML = `<p class="feature-quiet">${escape(this.words.nobodyNow)}</p>`;
      return;
    }
    if (this.roster.element.parentElement !== list) list.replaceChildren(this.roster.element);
    this.roster.show(rows);
  }

  leave(): void {
    this.roster.leave();
    this.world = null;
  }
}
