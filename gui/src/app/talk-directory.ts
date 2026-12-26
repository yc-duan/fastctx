// One account-visible directory per snapshot. Neither time labels nor
// paging should rescan an entire team's conversation history.
import type { WorldNow } from "../world/bridge";
import { agentName, titleOf } from "../world/names";
import type { ResidentNow } from "../world/world";
import { assistedBy } from "./store";
import type { TalkActs } from "./talk-acts";
import { talksOf } from "./talk-row";

export const origins = ["all", "user", "colleague"] as const;
export type OriginFilter = (typeof origins)[number];

export interface Selection {
  query: string;
  origin: OriginFilter;
  counts: Record<OriginFilter, number>;
  rows: ResidentNow[];
  groups: { name: string | null; rows: ResidentNow[] }[];
}

export class TalkDirectory {
  readonly archived: number;
  readonly hasTeam: boolean;
  private readonly rows: ResidentNow[];
  private readonly towns: Map<string, string>;
  private selected: Selection | null = null;

  constructor(
    readonly world: WorldNow | null,
    readonly revision: number,
    acts: TalkActs,
    archived: boolean,
    private readonly town: string | null,
    private readonly outside: string,
  ) {
    const all = talksOf(world, acts);
    this.archived = all.archived.length;
    this.towns = new Map(world?.towns.map((t) => [t.town, t.record.name]));
    const source = archived ? all.archived : all.listed;
    this.rows = town === null ? source : source.filter((r) => r.town === town);
    if (archived) {
      this.rows = this.rows.map((r) => ({ r, at: Date.parse(r.removed ?? "") || 0 }))
        .sort((a, b) => b.at - a.at).map(({ r }) => r);
    }
    this.hasTeam = this.rows.some((r) => r.about.origin.kind === "colleague");
  }

  select(query: string, origin: OriginFilter): Selection {
    if (this.selected?.query === query && this.selected.origin === origin) return this.selected;
    const words = query.toLowerCase().trim().split(/\s+/).filter(Boolean);
    const counts = { all: 0, user: 0, colleague: 0 };
    const rows: ResidentNow[] = [];
    const byTown = new Map<string, ResidentNow[]>();
    for (const r of this.rows) {
      if (words.length) {
        const terms = this.searchable(r);
        if (!words.every((word) => terms.includes(word))) continue;
      }
      const kind = r.about.origin.kind;
      counts.all++;
      counts[kind]++;
      if (origin !== "all" && origin !== kind) continue;
      rows.push(r);
      if (this.town !== null) continue;
      const key = r.town ?? "";
      const group = byTown.get(key);
      if (group) group.push(r);
      else byTown.set(key, [r]);
    }
    // Preserve the most recent project's position, with loose chats last.
    const groups: Selection["groups"] = [];
    if (this.town !== null) groups.push({ name: null, rows });
    else {
      for (const [key, entries] of byTown) {
        if (key) groups.push({ name: this.towns.get(key) ?? key, rows: entries });
      }
      const loose = byTown.get("");
      if (loose) groups.push({ name: this.outside, rows: loose });
    }
    this.selected = { query, origin, counts, rows, groups };
    return this.selected;
  }

  private searchable(row: ResidentNow): string {
    const { origin, id, model, host, machine } = row.about;
    const task = origin.kind === "colleague" ? [origin.label, origin.asked_by.resident] : [];
    return [id, titleOf(row), ...task, model, agentName(host.agent), assistedBy(this.world, row) ?? machine,
      row.town, row.town && this.towns.get(row.town)].join(" ").toLowerCase();
  }
}
