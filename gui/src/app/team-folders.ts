// Archiving the requester or moving a whole batch must not turn thousands
// of colleagues into top-level conversations. A folder has no conversation
// of its own and never grants a way to open a missing requester.
import type { WorldNow } from "../world/bridge";
import type { ResidentNow } from "../world/world";
import { countBranch, families, type Branch } from "./talk-families";

interface Detached {
  row: null;
  key: string;
  asker: string;
  children: Branch[];
  team: Branch["team"];
  waiting: false;
}

export type TeamFolder = Branch | Detached;

export interface FolderIndex {
  roots: TeamFolder[];
  byAddress: Map<string, Branch>;
  detached: Map<string, Detached>;
}

export function separateKey(branch: Branch): string | null {
  const { origin } = branch.row.about;
  if (origin.kind !== "colleague" || branch.parent) return null;
  const { machine, resident } = origin.asked_by;
  return JSON.stringify([branch.row.town, machine, resident]);
}

export function teamFolders(world: WorldNow | null, rows: ResidentNow[]): FolderIndex {
  const { roots, byAddress } = families(world, rows);
  const detached = new Map<string, Detached>();
  const heads: TeamFolder[] = [];
  for (const branch of roots) {
    const { origin } = branch.row.about;
    const id = separateKey(branch);
    if (!id || origin.kind !== "colleague") {
      heads.push(branch);
      continue;
    }
    let folder = detached.get(id);
    if (!folder) {
      folder = {
        key: id, row: null, asker: origin.asked_by.resident, children: [], waiting: false,
        team: { count: 0, busy: 0, waiting: 0, queued: 0 },
      };
      heads.push(folder);
      detached.set(id, folder);
    }
    folder.children.push(branch);
    countBranch(folder.team, branch);
  }
  for (const [i, head] of heads.entries()) {
    if (head.row === null && head.children.length === 1) {
      heads[i] = head.children[0];
      detached.delete(head.key);
    }
  }
  return { roots: heads, byAddress, detached };
}
