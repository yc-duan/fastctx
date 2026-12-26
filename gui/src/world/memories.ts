import { invoke } from "@tauri-apps/api/core";
import { observe } from "./delivery";

export interface Reader { hub: string; account: string }
interface Handoff {
  owner: string;
  grant?: string;
  keeper: { machine: string; device: string } | null;
  default_login?: boolean;
}
export interface Runner { via?: Handoff; host?: "codex" | "antigravity"; device: string; machine: string; dir: string; model: string | null; effort?: string | null }
export interface Choice { runner: Runner; name: string | null; models: string[]; efforts?: Record<string, string[]> }
export interface Settings { by_project?: Record<string, Runner>; on: boolean; runner: Runner; since: string; requested: string | null; import?: string | null }
export interface Intake { used_classic: boolean; notes: number; projects: number }
export interface WorkSource { direct?: boolean; project: string | null; kind: "conversation" | "plan" | "note" }
export interface Activity {
  at: string;
  source: WorkSource;
  added: number;
  updated: number;
  removed: number;
  topics: number[];
}
export interface Status {
  active?: WorkSource | null;
  active_agents?: WorkSource[];
  can_message?: boolean;
  work?: { revisions: number } | null;
  recent?: Activity[];
  awaiting_completion?: boolean;
  import_complete?: boolean;
  settings: number;
  stage: "ready" | "running" | "waiting" | "failed";
  at: string | null;
  completed: string | null;
  requested: string | null;
  retry: string | null;
  problem: string | null;
  day: string;
  input: number;
  output: number;
  cached: number;
  requests: number;
  import: string | null;
  model: string | null;
  changed: number;
  pending: number;
}
export interface Project { id: string; name: string }
export interface Calendar { every_days: number; minute: number; zone: string }
export interface Schedule {
  on: boolean;
  runner: Runner;
  calendar: Calendar;
  next: string;
  requested: string | null;
  skipped: number;
  active: { started: string; until: string; accepted: boolean; revised: number; removed: number } | null;
  last: { at: string; end: "completed" | "cancelled" | "interrupted" | "failed"; revised: number; removed: number } | null;
}
export type DreamChange =
  | { action: "configure"; runner: Runner; calendar: Calendar }
  | { action: "enable"; on: boolean }
  | { action: "request" | "cancel" };
export interface Overview {
  dream?: { version: number | null; schedule: Schedule | null } | null;
  routing?: boolean;
  intake?: Intake | null;
  version: number | null;
  projects: Project[];
  settings: Settings | null;
  status: Status | null;
  dialogues?: { key: string; at: string; version: number }[];
  collections: { key: string; at: string; version: number }[];
}

export interface Letter {
  id: string;
  text: string;
  sent: string;
  received: string | null;
  reply: { text: string; at: string } | null;
}
export interface Dialogue { letters: Letter[]; earlier: boolean }

export interface Entry {
  id: number;
  category: "preference" | "decision" | "lesson" | "handoff";
  title: string;
  text: string;
  description?: string;
  section?: string;
  reference?: { digest: string; bytes: number };
  terms: string[];
  changed: string;
  pinned: boolean;
}
export interface Collection { key: string; version: number | null; project: Project | null; entries: Entry[] }
export type Edit =
  | { action: "dream"; expected: number | null; change: DreamChange }
  | { action: "project_runner"; expected: number; project: string; runner: Runner | null }
  | { action: "configure"; expected: number | null; runner: Runner }
  | { action: "enable"; expected: number; on: boolean }
  | { action: "run"; expected: number }
  | { action: "migrate"; runner: Runner }
  | { action: "save"; key: string; expected: number | null; id: number | null; title: string; description?: string; text: string }
  | { action: "delete"; key: string; expected: number; id: number }
  | { action: "clear"; key: string; expected: number };
export type Action = Edit | { action: "overview" } | { action: "logins" }
  | { action: "dialogue"; key: string }
  | { action: "tell"; key: string; expected: number; id: string; text: string }
  | { action: "directory"; key: string }
  | { action: "page"; key: string; ids: number[]; version: number };
export type Answer =
  | { kind: "overview"; view: Overview }
  | { kind: "dialogue"; key: string; dialogue: Dialogue }
  | { kind: "collection"; collection: Collection }
  | { kind: "logins"; choices: Choice[] }
  | { kind: "saved" };
export type Piece =
  | { kind: "reload" }
  | { kind: "changed"; key: string; version: number }
  | { kind: "interrupted"; error: string; terminal?: boolean };

export type Ask = (reader: Reader, action: Action) => Promise<Answer>;

export const ask: Ask = (reader, action) => invoke("personal_memories", { ...reader, action });

export function watch(reader: Reader, take: (piece: Piece) => void): Promise<number> {
  return observe<Piece, number>("memories_watch", { ...reader }, take);
}
