// The bounded timeline query, shared by the desktop and phone shells.
import type { ToolStatus } from "./events";

export type Interval = [number, number];
export type ToolOrder = "recent" | "duration" | "output" | "problems";
export interface UsageQuery {
  range: Interval | null;
  order: ToolOrder;
  tool: string | null;
  offset: number;
  search?: string;
  anchor?: {
    place: NonNullable<ToolCall["place"]>;
    at: number;
    value: number | null;
    direction: "at" | "before" | "after";
  } | null;
}
export interface TokenCounts { fresh: number; read: number; write: number; output: number }
export interface UsageBand {
  range: Interval;
  at: Interval;
  tokens: TokenCounts;
  input: Interval;
  hit: Interval | null;
  compactions: number;
}
export interface Measures { elapsed_ms: number; timed: number; text_bytes: number; sized: number }
export interface ToolGroup { name: string; count: number; problems: number; measures?: Measures }
export interface ToolCall {
  at: number;
  name: string;
  subject?: string | null;
  machine: string | null;
  status: ToolStatus;
  duration_ms: number | null;
  text_bytes: number | null;
  place: { order: string; item: string } | null;
  key?: string;
}
export interface UsageReport {
  requests: number;
  range: Interval;
  at: Interval | null;
  tokens: TokenCounts;
  latest: TokenCounts | null;
  latest_at?: number | null;
  previous_copy?: boolean;
  bands: UsageBand[];
  overview?: [number, number | null][];
  compactions: number;
  aggregate: number;
  missing: number;
  tools: number;
  filtered: number;
  problems: number;
  measures?: Measures;
  groups: ToolGroup[];
  matching: number;
  offset: number;
  calls: ToolCall[];
}
export type UsageReading = { state: "preparing"; examined: number } | { state: "ready"; report: UsageReport } | { state: "unsupported" };
