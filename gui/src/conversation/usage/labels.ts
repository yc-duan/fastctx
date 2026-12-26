import type { ComposerWords } from "../../app/words";
import type { TokenCounts } from "../../world/conversation-usage";
import { percentFine } from "../usage-badge";

export type UsageWords = ComposerWords["usage"];
export type Say = (zh: string, en: string) => string;

export const input = (t: TokenCounts) => t.fresh + t.write + t.read;
export const hit = (t: TokenCounts | null) => t && input(t) ? percentFine(t.read / input(t)) : "—";
export const number = (n: number) => n.toLocaleString("en-US");
const pad = (n: number) => String(n).padStart(2, "0");

export function clock(at: number, day = false): string {
  const d = new Date(at);
  return (day ? (d.getMonth() + 1) + "/" + d.getDate() + "  " : "") + [d.getHours(), d.getMinutes(), d.getSeconds()].map(pad).join(":");
}

export function bytes(n: number | null): string {
  if (n === null) return "—";
  if (n < 1024) return n + " B";
  const units = ["KB", "MB", "GB", "TB"];
  let i = 0, value = n / 1024;
  while (value >= 1024 && i < units.length - 1) { value /= 1024; i++; }
  return value.toFixed(value >= 100 ? 0 : 1) + " " + units[i];
}

export function elapsed(ms: number | null, say: Say): string {
  if (ms === null) return "—";
  if (ms < 1000) return ms + say(" 毫秒", " ms");
  if (ms < 60_000) return (ms / 1000).toFixed(1) + say(" 秒", " s");
  if (ms >= 3_600_000) return (ms / 3_600_000).toFixed(1) + say(" 小时", " h");
  return Math.floor(ms / 60_000) + ":" + pad(Math.floor(ms / 1000) % 60);
}
