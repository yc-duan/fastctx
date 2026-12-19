// The model and effort an account's preferences name for each agent, which a
// new conversation working for that account begins with (`world-user-
// config.md`, 偏好): read from the account's node the first time a page asks,
// kept a minute, and taken at once from whatever this device writes.

import { agentKind } from "./model-memory";
import type { ProfileCalls } from "./profile-account";
import type { Login } from "../world/accounts";
import type { Profile } from "../world/profile";

export interface AccountDefaults {
  model: string | null;
  effort: string | null;
}

const FRESH_MS = 60_000;
const MODEL = { claude: "model", codex: "model" } as const;
const EFFORT = { claude: "effortLevel", codex: "model_reasoning_effort" } as const;

export class ProfileDefaults {
  private readonly kept = new Map<string, { at: number; profile: Profile | null }>();
  private readonly redraws = new Set<() => void>();

  constructor(private readonly calls: ProfileCalls) {}

  clear(): void {
    this.kept.clear();
  }

  /** What `login`'s preferences name for `agent`, or null while they are
   *  read or where its node or hub keeps none. */
  of(login: Login | null, agent: string): AccountDefaults | null {
    if (!login) return null;
    const key = keyOf(login.hub, login.account);
    const held = this.kept.get(key);
    if (!held || Date.now() - held.at > FRESH_MS) {
      const target = { at: Date.now(), profile: held?.profile ?? null };
      this.kept.set(key, target);
      void this.read(login, key, target);
    }
    const kind = agentKind(agent);
    // An account's preferences name models for Claude Code and Codex alone.
    if (kind === "antigravity") return null;
    const table = held?.profile?.[kind];
    if (!table) return null;
    const model = table[MODEL[kind]];
    const effort = table[EFFORT[kind]];
    return { model: typeof model === "string" ? model : null, effort: typeof effort === "string" ? effort : null };
  }

  /** What this device just wrote for an account. */
  saved(hub: string, account: string, profile: Profile): void {
    const key = keyOf(hub, account);
    if ((this.kept.get(key)?.profile?.version ?? -1) > profile.version) return;
    this.kept.set(key, { at: Date.now(), profile });
    for (const redraw of this.redraws) redraw();
  }

  /** Draws `redraw` again once what was asked for arrives. */
  watch(redraw: () => void): () => void {
    this.redraws.add(redraw);
    return () => this.redraws.delete(redraw);
  }

  private async read(login: Login, key: string, target: object): Promise<void> {
    try {
      const view = await this.calls.read(login.hubName, login.account);
      // A preference saved while an old read was pending already won.
      if (this.kept.get(key) !== target) return;
      this.kept.set(key, { at: Date.now(), profile: view.kept ? view.profile : null });
    } catch {
      // An older node or hub keeps none: the device's own memory stands.
      return;
    }
    for (const redraw of this.redraws) redraw();
  }
}

/** Cache by stable hub id, independent of its display name. */
function keyOf(hub: string, account: string): string {
  return `${hub}/${account}`;
}
