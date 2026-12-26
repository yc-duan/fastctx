// A call can become a single row, several file or command cards, a
// member of a group, or a contributor to a file another call also wrote.
// Locate it in the layout actually drawn, not the ungrouped event list.

import type { Card } from "./cards";
import type { Bunch } from "./bunch";

type Line = Card | Bunch | { key: string; html(): string };

function trail(line: Line, key: string): string[] | null {
  if (line.key === key) return [key];
  if ("html" in line) return line.key.startsWith(key + "~") ? [line.key] : null;
  if (line.kind !== "bunch") {
    const from = line.sources.some(source => source.entry === key ||
      ("write" in source && `${source.entry}~${source.write}` === key) ||
      ("change" in source && source.change > 0 && `${source.entry}#${source.change}` === key));
    return from ? [line.key] : null;
  }
  for (const child of line.parts) {
    const keys = trail(child, key);
    if (keys) return [line.key, ...keys];
  }
  return null;
}

export function locateRow(lines: readonly Line[], key: string): { keys: string[]; fromEnd: number } | null {
  for (let i = 0; i < lines.length; i++) {
    const keys = trail(lines[i]!, key);
    if (keys) return { keys, fromEnd: lines.length - i };
  }
  return null;
}
