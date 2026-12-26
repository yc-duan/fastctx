// The World already pushes each visible conversation and its current
// activity. A roster never opens every colleague's host or subagent history.
import { effect } from "../app/signals";
import { assistedBy, isUnreached, residentsOf, sameAddress, unreachedOf, type Store } from "../app/store";
import { families, key } from "../app/talk-families";
import { modelName } from "../conversation/view";
import type { WorldNow } from "../world/bridge";
import { agentName, titleOf } from "../world/names";
import type { Address } from "../world/wire";
import type { ResidentNow } from "../world/world";
import type { CollabNode, NodeState } from "./types";
import type { SideWords } from "./words";

type Groups = Map<string, ResidentNow[]>;
const grouped = new WeakMap<WorldNow, Groups>();

/** One index per World, shared across split panes. Moving a colleague to
 *  another project changes its sidebar folder but not who requested it. */
function groups(world: WorldNow): Groups {
  const found = grouped.get(world);
  if (found) return found;
  const rows = [...residentsOf(world), ...unreachedOf(world)];
  const groups: Groups = new Map();
  const index = families(world, rows, false);
  for (const b of index.byAddress.values()) {
    if (b.children.length) groups.set(b.key, b.children.map((item) => item.row));
  }
  for (const row of rows) {
    if (!row.about.side || !row.about.forked_from) continue;
    const id = key(row.about.forked_from);
    const list = groups.get(id);
    if (list) list.push(row);
    else groups.set(id, [row]);
  }
  grouped.set(world, groups);
  return groups;
}

function item(world: WorldNow, r: ResidentNow, words: SideWords): CollabNode {
  const { about, now } = r;
  const side = !!about.side;
  const agent = about.host.agent === "antigravity" ? "antigravity" : /claude/i.test(about.host.agent) ? "claude" : "codex";
  const offline = isUnreached(world, r);
  const goal = !offline ? r.team_goal : undefined;
  const state: NodeState = offline || !now ? "unknown" : r.sealed || r.stopped ? "stopped"
    : now.waiting_for_user || now.asked ? "waiting" : r.turn_queued ? "queued"
    : now.activity === "busy" ? "working" : now.last_end?.how === "interrupted" ? "stopped"
    : now.trouble || now.last_end?.how === "failed" ? "failed"
    : side || (goal && goal.status !== "complete") || !now.last_turn ? "idle" : "done";
  const start = Date.parse(about.born_at);
  const since = now?.since ? Date.parse(now.since) : start;
  const ended = state === "working" || state === "waiting" || !Number.isFinite(since) ? null : since;
  const owner = assistedBy(world, r);
  return {
    id: about.id, kind: side ? "side" : "colleague", agent, machine: about.machine,
    name: about.model ? modelName(about.model) : agentName(about.host.agent),
    model: about.model,
    task: titleOf(r) ?? (side ? words.sideTalk : about.id),
    assignment: about.origin.kind === "colleague" ? about.origin.label : "",
    location: owner !== null ? words.where.from(owner) : about.machine,
    state, why: offline ? words.collab.team.states.offline : now?.trouble?.text ?? null,
    goal: goal?.status ?? null, branchOf: goal?.parent ?? null,
    began: Number.isFinite(start) ? start : null,
    ended, took: ended !== null && Number.isFinite(start) ? Math.max(0, ended - start) : 0,
    steps: null,
  };
}

interface Viewer {
  address: Address;
  close(): void;
}
const viewers = new WeakMap<Store, Set<Viewer>>();

export function forgetCollaborations(store: Store, address?: Address): void {
  for (const view of viewers.get(store) ?? []) {
    if (!address || sameAddress(view.address, address)) view.close();
  }
}

export function followCollaboration(store: Store, address: Address, words: SideWords, show: (nodes: CollabNode[]) => void): () => void {
  const list = viewers.get(store) ?? new Set<Viewer>();
  viewers.set(store, list);
  const id = key(address);
  const release = effect(() => {
    const world = store.world.get();
    show(world ? (groups(world).get(id) ?? []).map((row) => item(world, row, words)) : []);
  });
  const stop = () => {
    release();
    list.delete(viewer);
  };
  const viewer: Viewer = { address, close: () => { stop(); show([]); } };
  list.add(viewer);
  return stop;
}
