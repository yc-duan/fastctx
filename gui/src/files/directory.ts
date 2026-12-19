import { folders } from "../world/focus";
import type { Listing, TreeEntry } from "./tree";

/** Cap simultaneous directory walks when expanding a path or restoring
 *  several conversation roots. A closed tree skips queued requests. */
const pending: (() => void)[] = [];
let active = 0;
const MAX_ACTIVE = 6;

async function slot(): Promise<void> {
  if (active < MAX_ACTIVE) active++;
  else await new Promise<void>((ready) => pending.push(ready));
}

export async function listDirectory(machine: string, path: string, cursor?: string, live?: () => boolean): Promise<Listing> {
  await slot();
  try {
    if (live && !live()) throw new DOMException("Folder closed", "AbortError");
    const page = await folders(machine, path, cursor, true);
    const entries: TreeEntry[] = page.folders.map((folder) => ({ ...folder, kind: "folder" }));
    for (const file of page.files ?? []) entries.push({ ...file, kind: "file" });
    return { path: page.path ?? path, parent: page.parent, entries, next: page.next_cursor ?? null, legacy: !page.files };
  } finally {
    const resume = pending.shift();
    if (resume) resume();
    else active--;
  }
}
