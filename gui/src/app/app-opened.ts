// The application came to the front on this computer (`fastctx data
// copies`): its node is told, and for thirty days every account not pinned
// keeps all its copies of the conversations living on other machines here —
// a machine the application never came to the front on, a server, keeps
// only those read there. Told only while the window has the focus: as the
// World comes, as the window takes the focus, and every hour while it keeps
// it; for every account logged in here, an hour apart at least for each.
// One the node did not take — not there yet, an earlier node, or a device
// with none — is told again a minute later at least.

import { data } from "../world/data";
import type { WorldNow } from "../world/bridge";

/** When the node last took it, by hub, account and when it was opened. */
const told = new Map<string, number>();
const telling = new Set<string>();
const refused = new Map<string, number>();
const AGAIN_MS = 60_000;
/** How often it is told again while the window stays in front. */
const IN_FRONT_MS = 60 * 60_000;

let latest: WorldNow | null = null;
let listening = false;

export function noteOpened(now: WorldNow): void {
  latest = now;
  if (!listening) {
    listening = true;
    window.addEventListener("focus", () => {
      if (latest) tell(latest);
    });
    window.setInterval(() => {
      if (latest) tell(latest);
    }, IN_FRONT_MS);
  }
  tell(now);
}

function tell(now: WorldNow): void {
  if (!document.hasFocus() || document.visibilityState !== "visible") return;
  for (const seen of now.accounts.hubs) {
    for (const account of seen.logins) {
      const opened = Date.parse(seen.accounts.find((one) => one.name === account)?.opened ?? "");
      if (!Number.isFinite(opened)) continue;
      const key = `${seen.hub}\n${account}\n${opened}`;
      const last = told.get(key);
      if (telling.has(key) || (last !== undefined && Date.now() - last < IN_FRONT_MS)) continue;
      const refusedAt = refused.get(key);
      if (refusedAt !== undefined && Date.now() - refusedAt < AGAIN_MS) continue;
      telling.add(key);
      data({ do: "app_opened", hub: seen.hub, account, opened })
        .then(() => told.set(key, Date.now()))
        .catch(() => {
          // Not taken now: told again a while later.
          refused.set(key, Date.now());
        })
        .finally(() => telling.delete(key));
    }
  }
}
