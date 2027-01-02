import type { Destination } from "./editor-api";
import type { FileChange } from "../files/model";

type Open = (target: Destination) => void;
let send: Open | undefined;
let local: (() => string) | undefined;
export function editorFiles(open: Open, machine: () => string): void {
  send = open;
  local = machine;
}

export function editorHere(machine: string): boolean {
  return !!machine && local?.() === machine;
}

export function inEditor(): boolean {
  return typeof document !== "undefined" && document.documentElement.dataset.fastctxClient === "studio";
}

export function nativeDocument(target: Destination): boolean {
  if (!send) return false;
  send(target);
  return true;
}

/** In either editor surface prefer the committed bytes over a local text excerpt. */
export function receivedFile(source: unknown): (() => void) | undefined {
  const open = send;
  if (!open || !source || typeof source !== "object" || !("id" in source) || !("sha256" in source)) return;
  return () => open({ kind: "attachment", source });
}

const pageSize = 80;
let waiting: AbortController | undefined;

/** An explicit choice when several edits exist. Only the requested
 * hunks are read, never an unbounded concatenation of distinct edits. */
export function recordedChanges(machine: string, path: string, changes: readonly FileChange[]): boolean {
  const open = send;
  if (!open || !changes.length) return false;
  waiting?.abort();
  const current = new AbortController();
  waiting = current;
  const cancel = () => current.abort();
  const expiry = window.setTimeout(cancel, 120_000);
  current.signal.addEventListener("abort", () => {
    if (waiting === current) waiting = undefined;
    clearTimeout(expiry);
  });
  window.addEventListener("fastctx-locked", cancel, { once: true, signal: current.signal });
  const show = async (step: FileChange) => {
    const rows = await step.rows?.().catch(() => null);
    if (current.signal.aborted) return;
    cancel();
    if (!rows?.length) {
      open({ kind: "unavailable", machine, path, reason: "missing" });
      return;
    }
    const before: string[] = [];
    const after: string[] = [];
    let units = 0;
    for (const row of rows) {
      const text = row.kind === "gap" ? "⋯" : row.text;
      units += (text.length + 1) * (row.kind === "add" || row.kind === "del" ? 1 : 2);
      if (units > (12 << 20)) {
        open({ kind: "unavailable", machine, path, reason: "large" });
        return;
      }
      if (row.kind !== "add") before.push(text);
      if (row.kind !== "del") after.push(text);
    }
    open({ kind: "changes", machine, path, before: before.join("\n"), after: after.join("\n"), at: step.at });
  };
  if (changes.length === 1) {
    void show(changes[0]!);
    return true;
  }
  const listed = changes.slice();
  let start = 0;
  let request = "";
  const choose = () => {
    request = crypto.randomUUID();
    const items = listed.slice(start, start + pageSize).map(({ at, added, removed, rows }) => ({
      at, added, removed, kept: Boolean(rows),
    }));
    open({ kind: "history", request, machine, path, start, items, total: listed.length });
  };
  window.addEventListener("message", ({ data }) => {
    if (data?.event !== "selectChange" || data.request !== request || !request) return;
    request = "";
    if (data.offset === "older" && start + pageSize < listed.length) {
      start += pageSize;
      choose();
    } else if (data.offset === "newer" && start >= pageSize) {
      start -= pageSize;
      choose();
    } else if (Number.isInteger(data.offset) && data.offset >= 0 && data.offset < pageSize && listed[start + data.offset]) {
      void show(listed[start + data.offset]!);
    } else {
      cancel();
      if (data.offset === "current") open({ kind: "file", machine, path });
    }
  }, { signal: current.signal });
  choose();
  return true;
}
