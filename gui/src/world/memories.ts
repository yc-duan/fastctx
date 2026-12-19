import { invoke } from "@tauri-apps/api/core";
import { observe } from "./delivery";
import type { Address } from "./wire";

export interface Reader { hub: string; account: string }
export interface Runner { device: string; machine: string; dir: string; model: string | null; effort?: string | null }
export interface Choice { runner: Runner; name: string | null; models: string[]; efforts?: Record<string, string[]> }
export interface Settings { on: boolean; runner: Runner; daily: number; since: string; requested: string | null; import?: string | null }
export interface Intake { used_classic: boolean; notes: number; projects: number; plans: number }
export interface WorkSource { project: string | null; kind: "conversation" | "plan" | "note" }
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
  recent?: Activity[];
  waiting_source?: boolean;
  import_complete?: boolean;
  settings: number;
  stage: "ready" | "running" | "waiting" | "limited" | "failed";
  at: string | null;
  completed: string | null;
  requested: string | null;
  retry: string | null;
  problem: string | null;
  day: string;
  runs: number;
  input: number;
  output: number;
  unreported: number;
  cached: number;
  joined: number;
  requests: number;
  import: string | null;
  imported: number;
  remaining: number;
  skipped: number;
  model: string | null;
  changed: number;
  pending: number;
}
export interface Project { id: string; name: string }
export interface Overview {
  intake?: Intake | null;
  version: number | null;
  projects: Project[];
  settings: Settings | null;
  status: Status | null;
  collections: { key: string; at: string; version: number }[];
}

export interface Evidence {
  address?: Address;
  origin?: { kind: "conversation" | "note" } | { kind: "history"; name: string; version: string } | { kind: "plan"; version: number };
  turn: string | null;
  at: string;
  user: boolean;
  quote: string;
}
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
  expires: string | null;
  pinned: boolean;
  evidence: Evidence[];
}
export interface Collection { key: string; version: number | null; project: Project | null; entries: Entry[] }
export type Edit =
  | { action: "configure"; expected: number | null; runner: Runner; daily: number }
  | { action: "enable"; expected: number; on: boolean }
  | { action: "run"; expected: number }
  | { action: "migrate"; runner: Runner; daily: number }
  | { action: "save"; key: string; expected: number | null; id: number | null; title: string; text: string }
  | { action: "delete"; key: string; expected: number; id: number }
  | { action: "clear"; key: string; expected: number };
export type Action = Edit | { action: "overview" } | { action: "logins" }
  | { action: "directory"; key: string }
  | { action: "page"; key: string; ids: number[]; version: number };
export type Answer =
  | { kind: "overview"; view: Overview }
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
