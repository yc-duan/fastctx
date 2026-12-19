// What was written on a history's sheet (`./sheet`) and not saved when its
// page was let go, kept while the app runs. A page is let go without the
// user leaving it: a conversation's is made anew as its project changes,
// and one out of view gives its place to another. The sheet made in its
// place opens its fields as they were left.

import { loginsOf, type Login } from "../world/accounts";
import type { WorldNow } from "../world/bridge";
import type { HistoryScope } from "../world/history";
import { belongs, loginIdentity } from "../app/account-id";

/** The same project name can occur on more than one network. */
export function historyKey(world: WorldNow | null, scope: HistoryScope): string {
  const hub = world?.accounts.hubs[0];
  const owners = world ? loginsOf(world.accounts).map((one) => loginIdentity(world, one)).sort() : [];
  const project = scope.kind === "project" ? hub?.projects.find((one) => one.name === scope.project)?.id : null;
  return JSON.stringify([hub?.hub, owners, scope, project]);
}

export function clearHistoryDrafts(login: Login): void {
  for (const key of drafts.keys()) {
    const prefix = key.slice(0, key.indexOf("\n"));
    if (!prefix.startsWith("[")) continue;
    const [hub, owners] = JSON.parse(prefix) as [string, string[]];
    if (hub === login.hub && owners.some((owner) => belongs(owner, login))) drafts.delete(key);
  }
}

/** The fields of a sheet as they were left. */
export interface Draft {
  /** A new document's name; empty for one that has its name already. */
  name: string;
  about: string;
  body: string;
}

const drafts = new Map<string, Draft>();

const keyOf = (history: string, name: string) => `${history}\n${name}`;

/** Keeps the fields of `name` in `history`, of a new document where the
 *  name is empty. */
export function keepDraft(history: string, name: string, draft: Draft): void {
  drafts.set(keyOf(history, name), draft);
}

/** Takes what was kept, which is kept no longer. */
export function takeDraft(history: string, name: string): Draft | null {
  const key = keyOf(history, name);
  const draft = drafts.get(key) ?? null;
  drafts.delete(key);
  return draft;
}

/** The documents of `history` with fields kept, a new one as the empty
 *  name. */
export function draftsOf(history: string): string[] {
  const prefix = `${history}\n`;
  return [...drafts.keys()].filter((key) => key.startsWith(prefix)).map((key) => key.slice(prefix.length));
}
