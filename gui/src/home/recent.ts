import type { WorldNow } from "../world/bridge";
import type { ResidentNow } from "../world/world";
import type { WorldSince } from "../world/since";
import type { Away, Happening } from "./model";
import { happeningsOf } from "./since";

type Finished = Extract<Happening, { kind: "turn_ended" }>;
type Read = (since: Date, hub: string | null, machines: string[]) => Promise<WorldSince>;
const keyOf = (machine: string, resident: string) => `${machine}\n${resident}`;

function ended(r: ResidentNow, after: Date): Finished | null {
  const now = r.now;
  const end = now?.last_end;
  if (!now || !end || Date.parse(end.at) <= after.getTime()) return null;
  return {
    kind: "turn_ended", who: { machine: r.about.machine, resident: r.about.id },
    at: end.at, town: r.town, how: end.how, reason: end.reason ?? null,
    said: now.last_said ?? "", compacted: !!end.compacted,
  };
}

/** Render the current status first. Only a turn settled by an older
 *  producer needs a history query. Cache it until its identity changes. */
export class Recent {
  private selected = new Map<string, string>();
  private latest = new Map<string, Finished>();
  private previous: Away | null = null;
  private epoch = 0;
  private active = false;
  private reading: number | null = null;
  private dirty = false;
  private pending: string[] = [];
  private hub: string | null = null;

  constructor(private readonly from: Date, private readonly read: Read, private readonly changed: () => void) {}

  get away(): Away {
    const happenings: Happening[] = [...this.latest.values()];
    for (const event of this.previous?.happenings ?? []) {
      if (event.kind === "turn_ended" && this.selected.has(keyOf(event.who.machine, event.who.resident))) happenings.push(event);
    }
    return {
      happenings, trouble: this.previous?.trouble ?? null,
      unasked: this.previous?.unasked ?? [], pending: this.pending.length > 0 && this.reading !== null,
    };
  }

  show(world: WorldNow, known: ResidentNow[]): void {
    const returning = !this.active;
    this.active = true;
    const hub = world.accounts.hubs[0]?.hub ?? null;
    const selected = new Map<string, string>();
    const machines = new Set<string>();
    this.latest.clear();
    for (const resident of known) {
      if (resident.removed || resident.about.origin.kind === "colleague") continue;
      const now = resident.now;
      const { id, machine } = resident.about;
      const key = keyOf(machine, id);
      const event = ended(resident, this.from);
      if (event) this.latest.set(key, event);
      if (!now || now.last_end || Date.parse(now.since) <= this.from.getTime()) continue;
      if (!now.last_turn && !now.last_said && !now.last_compacted && !now.trouble) continue;
      selected.set(key, now.last_turn ?? now.since);
      machines.add(machine);
    }
    if (hub === this.hub && selected.size === this.selected.size &&
        [...selected].every(([key, turn]) => this.selected.get(key) === turn)) {
      // A newer selection can be queued behind a read that finished while
      // this tab was hidden. Only an answer to the current selection counts.
      if (returning && this.reading !== this.epoch &&
          (!this.previous || this.previous.trouble || this.previous.unasked.some((entry) => !entry.offline))) {
        this.refresh();
      }
      return;
    }
    this.hub = hub;
    this.selected = selected;
    this.pending = [...machines];
    this.previous = null;
    this.epoch++;
    this.refresh();
  }

  hide(): void {
    this.active = false;
    this.dirty = false;
  }

  refresh(): void {
    if (!this.pending.length || !this.active) return;
    if (this.reading !== null) {
      this.dirty = true;
      return;
    }
    this.dirty = false;
    const epoch = this.epoch;
    this.reading = epoch;
    void this.read(this.from, this.hub, this.pending).then((answer) => {
      if (epoch !== this.epoch) return;
      this.previous = { ...happeningsOf(answer), trouble: null };
    }).catch((error: unknown) => {
      if (epoch !== this.epoch) return;
      this.previous = { happenings: this.previous?.happenings ?? [], unasked: [], trouble: String(error) };
    }).finally(() => {
      this.reading = null;
      if (!this.active) return;
      if (this.dirty) this.refresh();
      this.changed();
    });
  }
}
