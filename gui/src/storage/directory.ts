import type { AskData, Conversation, Directory, FileEntry } from "../world/storage";
import { storage } from "../world/storage";
import type { Login } from "../world/accounts";
import { escape } from "../conversation/prose";
import { glyph } from "../conversation/glyphs";
import type { Words } from "./shared";

/** The first page is usable immediately. Continue one bounded request at
 *  a time, rejecting loops and retaining only one entry per identity. */
async function collect<T>(
  page: (after: string | null) => Promise<Directory<T>>,
  key: (item: T) => string,
  active: () => boolean,
  first?: (entries: T[]) => void
): Promise<T[]> {
  const entries = new Map<string, T>();
  const visited = new Set<string>();
  let after: string | null = null;
  let initial = true;
  do {
    const answer = await page(after);
    if (!active()) return [];
    for (const item of answer.entries) entries.set(key(item), item);
    if (answer.after != null) {
      if (visited.has(answer.after)) throw new Error("the directory did not advance");
      visited.add(answer.after);
    }
    if (initial && answer.after != null && entries.size) {
      first?.([...entries.values()]);
      initial = false;
    }
    after = answer.after ?? null;
  } while (after !== null && active());
  return [...entries.values()];
}

export function files(ask: AskData, login: Login, active: () => boolean, first?: (entries: FileEntry[]) => void) {
  return collect<FileEntry>(
    async (after) => {
      const reply = await storage(ask, login, { action: "files", after });
      if (reply.result !== "files") throw new Error("expected files");
      return reply.page;
    },
    (e) => e.file.original.id,
    active,
    first
  );
}

export function histories(ask: AskData, login: Login, active: () => boolean, first?: (entries: Conversation[]) => void) {
  return collect<Conversation>(
    async (after) => {
      const reply = await ask({ do: "histories", hub: login.hubName, account: login.account, after });
      if (reply.data !== "histories") throw new Error("expected conversations");
      return reply.page;
    },
    historyKey,
    active,
    first
  );
}

export const historyKey = (row: Conversation) => `${row.resident}@${row.machine}`;
export const byName = (name: string, query: string) => name.toLocaleLowerCase().includes(query.trim().toLocaleLowerCase());

export class Pages {
  offset = 0;
  constructor(private readonly size = 60) {}
  slice<T>(items: T[]): T[] {
    if (this.offset >= items.length) this.offset = Math.max(0, Math.floor((items.length - 1) / this.size) * this.size);
    return items.slice(this.offset, this.offset + this.size);
  }
  reveal(index: number): void {
    this.offset = Math.floor(Math.max(0,index)/this.size)*this.size;
  }
  move(key: string, total: number): boolean {
    if (!["prev", "next"].includes(key)) return false;
    const at = this.offset + (key === "prev" ? -this.size : this.size);
    if (at >= 0 && at < total) this.offset = at;
    return true;
  }
  footer(total: number, t: Words): string {
    if (total <= this.size) return "";
    const end = Math.min(total, this.offset + this.size);
    return `<div class="stg-pages">
      <button type="button" class="icon-button" data-stg="prev" aria-label="${t("上一页", "Previous page")}" ${this.offset ? "" : "disabled"}>${glyph("back", 16)}</button>
      <span>${this.offset + 1}–${end} / ${total}</span>
      <button type="button" class="icon-button" data-stg="next" aria-label="${t("下一页", "Next page")}" ${end === total ? "disabled" : ""}>${glyph("chevron", 16)}</button>
    </div>`;
  }
}

export function flag(on: boolean, label: string): string {
  return `<svg class="stg-flag${on ? " stg-kept" : ""}" viewBox="0 0 20 20" aria-hidden="true"><title>${escape(label)}</title><path d="M5 4 Q5 2.9 6.6 3 H13.4 Q15 3 15 4.5 V17 L10 13.9 5 17 Z" fill="${on ? "currentColor" : "none"}" stroke="currentColor" stroke-linejoin="round" stroke-width="1.4"/></svg>`;
}
