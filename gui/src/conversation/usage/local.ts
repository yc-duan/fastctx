// Specimens and older nodes can only describe the events already here.
// Never pull transcript pages or expand tool results to fill this view.

import type { Conversation } from "../conversation";
import type { Measures, TokenCounts, ToolCall, ToolGroup, UsageBand, UsageQuery, UsageReport } from "../../world/conversation-usage";
import type { Tool, ToolStatus } from "../../world/events";
import { contextOf, hitOf } from "../requests";

function outcome(tool: Tool): ToolStatus {
  if (tool.status !== "done" && tool.status !== "unknown") return tool.status;
  const run = tool.run?.state;
  switch (run?.kind) {
    case "running": return "running";
    case "failed": return "failed";
    case "stopped": case "interrupted": return "cut";
    case "ended": case "exited": return "code" in run.status && run.status.code === 0 ? "done" : "failed";
    default: return tool.does.as === "command" && tool.does.exit ? "failed" : tool.status;
  }
}

const zero = (): TokenCounts => ({ fresh: 0, read: 0, write: 0, output: 0 });
const add = (a: TokenCounts, b: TokenCounts) => {
  a.read += b.read; a.write += b.write; a.fresh += b.fresh; a.output += b.output;
};

const empty = (): Measures => ({ timed: 0, elapsed_ms: 0, sized: 0, text_bytes: 0 });
function measure(totals: Measures, duration: number | null, bytes: number | null): void {
  if (duration !== null) { totals.timed++; totals.elapsed_ms += duration; }
  if (bytes !== null) { totals.sized++; totals.text_bytes += bytes; }
}

export function localUsage(conversation: Conversation, query: UsageQuery): UsageReport {
  const requests = conversation.requests;
  const start = Math.min(query.range?.[0] ?? 0, Math.max(0, requests.length - 1));
  const end = Math.min(query.range?.[1] ?? requests.length, requests.length);
  const from = requests[start - 1]?.at ?? -Infinity;
  const to = end === requests.length ? Infinity : requests[end - 1]!.at;
  const calls: ToolCall[] = [];
  const compactions: number[] = [];
  const groups = new Map<string, ToolGroup & { measures: Measures }>();
  const measures = empty();
  const encoder = new TextEncoder();
  const search = query.search?.trim().toLowerCase();
  let tools = 0, filtered = 0, problems = 0;
  for (const part of conversation.held()) {
    for (const entry of part.fold.entries) {
      if (entry.kind === "compaction" && entry.startedAt !== undefined && entry.startedAt > from && entry.startedAt <= to) compactions.push(entry.startedAt);
      if (entry.kind !== "tool" || !entry.ended || entry.ended.at <= from || entry.ended.at > to) continue;
      const { tool, ended } = entry;
      const name = tool.server && !["fastctx", "mcp__fastctx"].includes(tool.server) ? tool.server + "/" + tool.name : tool.name;
      const status = outcome(tool);
      const issue = ["failed", "declined", "cut"].includes(status);
      tools += 1;
      const media = ["read_media","prepare_media","computer_use"].includes(tool.name)
        ? tool.input as { path?: unknown; machine?: unknown; action?: unknown; attachment_id?: unknown } | null : null;
      const detail = media?.path ?? media?.attachment_id ?? media?.action;
      const machine = tool.machine ?? (typeof media?.machine === "string" ? media.machine : null);
      const subject = (tool.does.as === "command" ? tool.does.command.trim().split("\n")[0] :
        tool.does.as === "edit" ? tool.does.changes[0]?.path : tool.does.as === "search" ? tool.does.query :
        tool.does.as === "image" ? tool.does.path : tool.does.as === "agent" || tool.does.as === "colleague" ? tool.does.task :
        typeof detail === "string" ? detail : null)?.slice(0, 100) ?? null;
      if (search && ![name, subject, machine].some(value => value?.toLowerCase().includes(search))) continue;
      const group = groups.get(name) ?? { name, count: 0, problems: 0, measures: empty() };
      group.count += 1;
      filtered++;
      if (issue) { group.problems += 1; problems += 1; }
      groups.set(name, group);
      const duration = tool.duration_ms ?? (entry.began < ended.at ? ended.at - entry.began : null);
      const bytes = conversation.deferred(entry.key) ? null :
        tool.output.reduce((n, part) => {
          const block = part.type === "other" ? part.block : part;
          return n + (block && typeof block === "object" && !Array.isArray(block) && block.type === "text" && typeof block.text === "string"
            ? encoder.encode(block.text).length : 0);
        }, 0);
      measure(measures, duration, bytes);
      measure(group.measures, duration, bytes);
      if ((query.tool && query.tool !== name) || (query.order === "problems" && !issue)) continue;
      calls.push({ at: ended.at, name, subject, machine, duration_ms: duration,
        text_bytes: bytes, status, place: null, key: entry.key });
    }
  }
  const rank = (call: ToolCall) => query.order === "duration" ? call.duration_ms ?? -1 : query.order === "output" ? call.text_bytes ?? -1 : call.at;
  calls.sort((a, b) => rank(b) - rank(a) || b.at - a.at);
  compactions.sort((a, b) => a - b);
  const tokens = zero();
  const bands: UsageBand[] = [];
  const count = Math.min(200, end - start);
  let marked = 0;
  for (let i = 0; i < count; i++) {
    const lo = start + Math.floor(i * (end - start) / count), hi = start + Math.floor((i + 1) * (end - start) / count);
    const band: UsageBand = { range: [lo, hi], at: [requests[lo]!.at, requests[hi - 1]!.at], tokens: zero(), input: [Infinity, 0], hit: null, compactions: 0 };
    for (let j = lo; j < hi; j++) {
      const row = requests[j]!;
      const n = contextOf(row);
      band.input[0] = Math.min(band.input[0], n);
      band.input[1] = Math.max(band.input[1], n);
      add(band.tokens, row);
      if (n) {
        const hit = Math.round(hitOf(row) * 10_000);
        band.hit = [Math.min(band.hit?.[0] ?? hit, hit), Math.max(band.hit?.[1] ?? hit, hit)];
      }
    }
    while (marked < compactions.length && (i === count - 1 || compactions[marked]! <= band.at[1])) {
      band.compactions++; marked++;
    }
    add(tokens, band.tokens);
    bands.push(band);
  }
  const overview: [number, number | null][] = [];
  if (start || end !== requests.length) {
    const n = Math.min(200, requests.length);
    for (let i = 0; i < n; ++i) {
      const lo = Math.floor(i * requests.length / n), hi = Math.floor((i + 1) * requests.length / n);
      let sum = 0, least = Infinity;
      for (let j = lo; j < hi; ++j) {
        const row = requests[j]!;
        sum += contextOf(row);
        if (contextOf(row)) least = Math.min(least, hitOf(row));
      }
      overview.push([Math.floor(sum / (hi - lo)), isFinite(least) ? Math.round(least * 10000) : null]);
    }
  }
  const offset = Math.min(query.offset, Math.floor(Math.max(0, calls.length - 1) / 30) * 30);
  const weight = (g: ToolGroup & { measures: Measures }) => {
    const m = g.measures;
    if (query.order === "duration") return m.timed ? m.elapsed_ms : -1;
    if (query.order === "output") return m.sized ? m.text_bytes : -1;
    return query.order === "problems" ? g.problems : g.count;
  };
  const largest = [...groups.values()].sort((a,b) => weight(b) - weight(a) || b.count - a.count || a.name.localeCompare(b.name)).slice(0,24);
  const picked = query.tool && groups.get(query.tool);
  if (picked && !largest.includes(picked)) largest.splice(-1, 1, picked);
  return {
    requests: requests.length, range: [start, end], tokens, bands, overview, compactions: compactions.length,
    at: count ? [requests[start]!.at, requests[end - 1]!.at] : null, latest: requests.at(-1) ?? null, missing: 0, aggregate: 0,
    tools, filtered, problems, groups: largest, measures,
    offset, matching: calls.length, calls: calls.slice(offset, offset + 30),
  };
}
