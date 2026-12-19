// Session-local data for the standalone interface preview.
import type { Login } from "../world/logins";
import type { PauseEvent, PauseState, Subject } from "../world/risk";

interface Sample { states: PauseState[]; off: boolean }
const examples = new Map<string, Sample>();
const home = "w-5be1fcee3751dc7a";
const holder = { hub: home, account: "me" };

function sample(machine: string, agent: string, dir: string): Sample {
  const key = JSON.stringify([machine, agent, dir]);
  let current = examples.get(key);
  if (!current) {
    current = { states: [], off: false };
    examples.set(key, current);
  }
  return current;
}

export function applyPauses(machine: string, agent: string, login: Login) {
  const current = sample(machine, agent, login.dir);
  login.pauses = structuredClone(current.states.filter((s) => s.paused));
  login.auto_off = current.off;
}

export async function examplePause(machine: string, agent: string, dir: string, person: string | null | PauseState) {
  const current = sample(machine, agent, dir);
  const prior = person && typeof person === "object" ? person : null;
  const subject: Subject = prior?.subject ?? (typeof person === "string" ?
    { kind: "account", hub: home, account: person } : { kind: "here" });
  const same = (s: PauseState) => JSON.stringify(subject) === JSON.stringify(s.subject);
  const version = current.states.find(same)?.version ?? 0;
  if (prior && version !== prior.version) throw new Error("Pause changed");
  current.states = current.states.filter((s) => !same(s));
  current.states.push({ subject, version: version + 1, paused: !prior, since: new Date().toISOString(),
    cause: { kind: "holder", ...holder, op: "example" } });
  return structuredClone(current.states);
}

export async function examplePolicy(machine: string, agent: string, dir: string, off: boolean) {
  const current = sample(machine, agent, dir);
  current.off = off;
  return structuredClone(current.states);
}

export async function exampleEvents(machine: string, agent: string): Promise<PauseEvent[]> {
  if (machine !== "desktop" || agent !== "claude") return [];
  const at = "2026-10-04T11:42:00Z";
  return [{ subject: { kind: "account", hub: home, account: "me" }, at,
    sealed: [{ resident: "claude-5ea1", at, archived: true }],
    let_go: { at: "2026-10-04T12:00:00Z", by: holder },
  }];
}
