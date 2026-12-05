// The application came to the front on this computer (`fastctx data
// copies`): its node is told, and for thirty days every account not pinned
// keeps all its copies of the conversations living on other machines here —
// a machine the application never came to the front on, a server, keeps
// only those read there. Told as the World comes while the window is in
// front, an hour apart at least; told only where the account is plain: the
// network shown has one login here. One the node did not take — not there
// yet, an earlier node, or a device with none — is told again a minute
// later at least.

import { data } from "../world/data";
import type { WorldNow } from "../world/bridge";
import { shownNetwork } from "./network";

/** When the node last took it, by hub, account and when it was opened. */
const told = new Map<string, number>();
const telling = new Set<string>();
const refused = new Map<string, number>();
const AGAIN_MS = 60_000;
/** How often it is told again while the window stays in front. */
const IN_FRONT_MS = 60 * 60_000;

export function noteOpened(now: WorldNow): void {
  const hub = shownNetwork(now);
  const seen = now.accounts.hubs.find((one) => one.hub === hub);
  if (!hub || !seen || seen.logins.length !== 1) return;
  const account = seen.logins[0];
  const opened = Date.parse(seen.accounts.find((one) => one.name === account)?.opened ?? "");
  if (!Number.isFinite(opened)) return;
  const key = `${hub}\n${account}\n${opened}`;
  const last = told.get(key);
  if (telling.has(key) || (last !== undefined && (Date.now() - last < IN_FRONT_MS || !document.hasFocus()))) return;
  const refusedAt = refused.get(key);
  if (refusedAt !== undefined && Date.now() - refusedAt < AGAIN_MS) return;
  telling.add(key);
  data({ do: "app_opened", hub, account, opened })
    .then(() => told.set(key, Date.now()))
    .catch(() => {
      // Not taken now: told again a while later as the World comes again.
      refused.set(key, Date.now());
    })
    .finally(() => telling.delete(key));
}
