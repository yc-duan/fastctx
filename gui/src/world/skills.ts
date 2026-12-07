// The account's skills (`world-user-config.md`, 技能), as the node keeps
// them at the account's hub: each a folder, called by the folder's name, its
// SKILL.md saying when it applies, beside the files it uses. A folder is read
// whole with the version it is at and changed against that version, so a
// change made elsewhere meanwhile is not lost; every version is kept, and an
// earlier one can be made the newest again.

import { invoke } from "@tauri-apps/api/core";
import { onComputer } from "./bridge";
import { openLocal } from "./files";

/** A skill's name and when it applies, as the list shows it. */
export interface SkillListed {
  name: string;
  description: string;
}

/** One file of a skill's folder: its path in the folder, written with `/`,
 *  and its bytes in base64; no bytes is an empty folder. */
export interface SkillFile {
  path: string;
  data: string | null;
  executable?: boolean;
}

/** A skill as it is kept, at `version`. */
export interface SkillFolder extends SkillListed {
  version: number;
  files: SkillFile[];
}

/** One change to a kept skill's folder: a file put in, whole, or taken
 *  out. */
export type SkillChange = { change: "put"; file: SkillFile } | { change: "delete"; path: string };

/** A folder picked on this device, read as a skill's files. */
export interface PickedFolder {
  /** The folder's own name, for a skill whose SKILL.md names none. */
  folder: string;
  files: SkillFile[];
}

/** The most characters of a skill's name (`fastctx_types::skill_tree`). */
const NAME_MOST = 128;

/** Whether `name` can name a skill, the folder it is kept in
 *  (`fastctx_types::skill_tree::valid_name`): letters and digits of any
 *  script and - _ . within, at most 128 characters, and a name every
 *  computer can give a folder. */
export function skillNameOk(name: string): boolean {
  if (!name || name.startsWith(".") || !/^[\p{Alphabetic}\p{N}_.-]+$/u.test(name) || [...name].length > NAME_MOST) return false;
  const normal = name.normalize("NFKC");
  return portable(name) && (normal === name || portable(normal));
}

const encoder = new TextEncoder();

/** Whether every computer can give a file this path
 *  (`fastctx_types::skill_files::validate_path`). */
function portable(path: string): boolean {
  if (/[\\:*?"<>|\u0000-\u001f\u007f-\u009f]/.test(path) || encoder.encode(path).length > 1024) return false;
  return path.split("/").every((part) => {
    const stem = (part.split(".")[0] ?? "").replace(/[a-z]/g, (letter) => letter.toUpperCase());
    return part !== "" && part !== "." && part !== ".." && encoder.encode(part).length <= 255 && !/[. ]$/.test(part) && !/^(CON|PRN|AUX|NUL)$/.test(stem) && !/^(COM|LPT)[1-9]$/.test(stem);
  });
}

/** What two names of skills are told apart by: alike where it is the same
 *  (near enough to `fastctx_types::skill_files::path_key`). */
export const skillKey = (name: string): string => name.normalize("NFKC").toLowerCase();

/** The file every skill has. */
export const SKILL_FILE = "SKILL.md";

/** A version of a skill as the hub keeps it: a deletion is one too. */
export interface SkillVersion {
  version: number;
  deleted: boolean;
}

/** What became of a change: written; or it met another version than the one
 *  it was made at, the one standing now, none where none was ever kept. */
export type SkillWritten = true | { current: SkillVersion | null };

/** Skills found where a host keeps its own, on one of the account's
 *  computers, used where they are (`fastctx_types::skill_sources`). */
export interface SkillSource {
  id: string;
  machine: string;
  /** `claude`, `claude-plugin`, `codex` or `folder`. */
  kind: string;
  location: string;
  label: string;
  items: { name: string; description: string; path: string; by_name?: boolean }[];
  /** The account uses it. */
  enabled: boolean;
}

/** The sources found, and the skills of those in use turned off, as
 *  `<source>/<name>`. */
export interface SkillSources {
  sources: SkillSource[];
  off: string[];
  /** That the account's skills are kept as folders on its computers; none
   *  where its hub keeps them otherwise, or the node is of an earlier
   *  release. */
  folders: SkillFolders | null;
}

/** The account's skills kept as folders (`fastctx_types::skill_files::Folders`):
 *  the folder on the computer whose node answered, where it keeps them. */
export interface SkillFolders {
  here: string | null;
}

/** One version of a skill, as its history lists it. */
export interface SkillVersionSaid {
  version: number;
  /** When it was written, in milliseconds since the epoch. */
  at: number;
  /** The computer it was written on, where the hub says. */
  by: string | null;
  /** Taken down at this version. */
  retired: boolean;
}

export interface SkillCalls {
  list(hub: string, account: string): Promise<SkillListed[]>;
  /** The skill `name`, or null where there is none. */
  read(hub: string, account: string, name: string): Promise<SkillFolder | null>;
  /** Writes a skill's folder whole as `name` over the version `expected`,
   *  none for a skill there is none of. */
  write(hub: string, account: string, name: string, expected: number | null, files: SkillFile[]): Promise<SkillWritten>;
  /** Changes the kept skill `name` at the version `expected`, a new name in
   *  its SKILL.md renaming it at once. */
  edit(hub: string, account: string, name: string, expected: number, changes: SkillChange[]): Promise<SkillWritten>;
  remove(hub: string, account: string, name: string, expected: number): Promise<SkillWritten>;
  /** Calls the kept skill `name` by `to` from now on. */
  rename(hub: string, account: string, name: string, to: string): Promise<SkillWritten>;
  /** Every version of the skill `name`, the newest first. */
  versions(hub: string, account: string, name: string): Promise<SkillVersionSaid[]>;
  /** Makes the version `version` of the skill `name` its newest again. */
  restore(hub: string, account: string, name: string, version: number): Promise<SkillWritten>;
  /** The sources of skills found on the account's computers. */
  sources(hub: string, account: string): Promise<SkillSources>;
  /** Uses the source `source`, or no longer. */
  useSource(hub: string, account: string, source: string, enabled: boolean): Promise<SkillSources>;
  /** Picks a folder on this device and reads it; null when the user changed
   *  their mind. Absent where this device has no folders to pick. */
  pick?: (() => Promise<PickedFolder | null>) | undefined;
  /** Opens a folder of this computer in its file manager. Absent where this
   *  device has no folders to open. */
  open?: ((path: string) => Promise<void>) | undefined;
}

/** A version of a skill kept as a folder (`fastctx_types::skill_tree::Head`). */
interface Head {
  version: number;
  at: string;
  by?: string;
  retired?: boolean;
}

type Reply =
  | { result: "listed"; skills: SkillListed[] }
  | { result: "read"; snapshot: { metadata: { version: number; deleted: boolean } | null; skill: (SkillListed & { instructions: string; files?: SkillFile[] }) | null } }
  | { result: "written" }
  | { result: "conflict"; current?: SkillVersion | null }
  | { result: "committed"; head: Head }
  | { result: "behind"; head?: Head | null }
  | { result: "log"; versions: Head[] }
  | {
      result: "sources";
      sources: SkillSource[];
      settings: { off?: string[] };
      folders?: { here?: string };
    };

const foldersOf = (folders: Extract<Reply, { result: "sources" }>["folders"]): SkillFolders | null => (folders ? { here: folders.here ?? null } : null);

const sourcesOf = (reply: Reply): SkillSources =>
  reply.result === "sources"
    ? { sources: reply.sources, off: reply.settings.off ?? [], folders: foldersOf(reply.folders) }
    : { sources: [], off: [], folders: null };

const ask = (hub: string, account: string, request: Record<string, unknown>) => invoke<Reply>("skill_files", { hub, account, request });

/** A change's answer, from a hub keeping skills as folders or as records. */
function written(reply: Reply): SkillWritten {
  switch (reply.result) {
    case "written":
    case "committed":
      return true;
    case "conflict":
      return { current: reply.current ? { version: reply.current.version, deleted: reply.current.deleted } : null };
    case "behind":
      return { current: reply.head ? { version: reply.head.version, deleted: !!reply.head.retired } : null };
    default:
      return { current: null };
  }
}

export const skillCalls: SkillCalls = {
  list: async (hub, account) => {
    const reply = await ask(hub, account, { operation: "list" });
    return reply.result === "listed" ? reply.skills : [];
  },
  read: async (hub, account, name) => {
    const reply = await ask(hub, account, { operation: "read", name });
    if (reply.result !== "read") return null;
    const { metadata, skill } = reply.snapshot;
    if (!metadata || metadata.deleted || !skill) return null;
    return { name: skill.name, description: skill.description, version: metadata.version, files: skill.files ?? [textFile(SKILL_FILE, skillText(skill.name, skill.description, skill.instructions))] };
  },
  write: async (hub, account, name, expected, files) => written(await ask(hub, account, { operation: "write", name, expected, files })),
  edit: async (hub, account, name, expected, changes) => written(await ask(hub, account, { operation: "edit", name, expected, changes })),
  remove: async (hub, account, name, expected) => written(await ask(hub, account, { operation: "delete", name, expected })),
  rename: async (hub, account, name, to) => written(await ask(hub, account, { operation: "rename", name, to })),
  versions: async (hub, account, name) => {
    const reply = await ask(hub, account, { operation: "log", name });
    if (reply.result !== "log") return [];
    return reply.versions.map((head) => ({ version: head.version, at: Date.parse(head.at), by: head.by ?? null, retired: !!head.retired })).sort((a, b) => b.version - a.version);
  },
  restore: async (hub, account, name, version) => written(await ask(hub, account, { operation: "restore", name, version })),
  sources: async (hub, account) => sourcesOf(await ask(hub, account, { operation: "sources" })),
  useSource: async (hub, account, source, enabled) => sourcesOf(await ask(hub, account, { operation: "use_source", source, enabled })),
  // A phone has no folder of its own to take in, nor to open.
  ...(onComputer()
    ? {
        pick: () => invoke<PickedFolder | null>("skill_folder_pick"),
        open: async (path: string) => {
          await openLocal(path);
        },
      }
    : {}),
};

/** What makes `before` into `after`: each file new or changed put in, each
 *  gone taken out. */
export function folderChanges(before: SkillFile[], after: SkillFile[]): SkillChange[] {
  const was = new Map(before.map((file) => [file.path, file]));
  const changes: SkillChange[] = after
    .filter((file) => {
      const old = was.get(file.path);
      return !old || old.data !== file.data || !!old.executable !== !!file.executable;
    })
    .map((file) => ({ change: "put", file }));
  const kept = new Set(after.map((file) => file.path));
  for (const file of before) if (!kept.has(file.path)) changes.push({ change: "delete", path: file.path });
  return changes;
}

/** A SKILL.md as hosts write one: its name and description in the front
 *  matter, its instructions after it. */
export function skillText(name: string, description: string, instructions: string): string {
  return `---\nname: ${JSON.stringify(name)}\ndescription: ${JSON.stringify(description)}\n---\n\n${instructions.replace(/\s+$/, "")}\n`;
}

/** A SKILL.md taken apart as `fastctx_types::skill_tree` reads one: a byte
 *  order mark; the line opening its front matter, the lines of it and the
 *  line closing it, each with its ending, none where it has no front
 *  matter; and what follows. */
interface SkillParts {
  bom: string;
  open: string;
  lines: string[];
  close: string;
  rest: string;
  newline: string;
}

function skillParts(text: string): SkillParts {
  const bom = text.startsWith("\ufeff") ? "\ufeff" : "";
  const body = text.slice(bom.length);
  const newline = body.includes("\r\n") ? "\r\n" : "\n";
  const all: string[] = [];
  for (let start = 0; start < body.length; ) {
    const end = body.indexOf("\n", start);
    const stop = end < 0 ? body.length : end + 1;
    all.push(body.slice(start, stop));
    start = stop;
  }
  if (all[0]?.trimEnd() === "---") {
    for (let at = 1; at < all.length; at += 1) {
      const bare = all[at]!.trimEnd();
      if (bare === "---" || bare === "...") {
        return { bom, open: all[0], lines: all.slice(1, at).map((line) => line.replace(/\r?\n$/, "")), close: all[at]!, rest: all.slice(at + 1).join(""), newline };
      }
    }
  }
  return { bom, open: "", lines: [], close: "", rest: body, newline };
}

/** `text`, a SKILL.md, with the front matter's `fields` each set to the
 *  value given, every other line of it kept as written; a front matter is
 *  begun where it has none. A value written over several lines is replaced
 *  whole. */
export function withFields(text: string, fields: Record<string, string>): string {
  if (!Object.keys(fields).length) return text;
  const { bom, open, lines, close, rest, newline } = skillParts(text);
  for (const [key, value] of Object.entries(fields)) {
    const line = `${key}: ${JSON.stringify(value)}`;
    const at = lines.findIndex((one) => one.startsWith(`${key}:`));
    if (at < 0) {
      // The name first, then when it applies, before the rest.
      lines.splice(key === "name" ? 0 : lines.findIndex((one) => one.startsWith("name:")) + 1, 0, line);
      continue;
    }
    let end = at + 1;
    while (end < lines.length && (/^[ \t]/.test(lines[end]!) || (lines[end] === "" && /^[ \t]/.test(lines[end + 1] ?? "")))) end += 1;
    lines.splice(at, end - at, line);
  }
  const said = lines.map((line) => line + newline).join("");
  if (open) return `${bom}${open}${said}${/\n$/.test(close) ? close : close + newline}${rest}`;
  return `${bom}---${newline}${said}---${newline}${newline}${rest}`;
}

/** `text`, a SKILL.md, its instructions after the front matter made
 *  `instructions`. */
export function withInstructions(text: string, instructions: string): string {
  const { bom, open, lines, close, newline } = skillParts(text);
  const said = instructions.replace(/\s+$/, "");
  if (!open) return `${bom}${said}${newline}`;
  const matter = `${open}${lines.map((line) => line + newline).join("")}${/\n$/.test(close) ? close : close + newline}`;
  return `${bom}${matter}${newline}${said}${newline}`;
}

/** What a SKILL.md says: its name and description, from the front matter,
 *  and its instructions after it; a plain Markdown file is all
 *  instructions. */
export function readSkillText(text: string): { name?: string; description?: string; instructions: string } {
  const { lines, rest } = skillParts(text);
  const field = (name: string) => {
    const at = lines.findIndex((one) => one.startsWith(`${name}:`));
    if (at < 0) return undefined;
    const value = lines[at]!.slice(name.length + 1).trim();
    // A value written over the lines after it, indented.
    const more: string[] = [];
    for (let next = at + 1; next < lines.length && (/^[ \t]/.test(lines[next]!) || (lines[next] === "" && /^[ \t]/.test(lines[next + 1] ?? ""))); next += 1) more.push(lines[next]!.trim());
    if (/^[|>][-+0-9]*$/.test(value)) return (value.startsWith(">") ? more.join(" ") : more.join("\n")).trim();
    if (more.length && !/^["']/.test(value)) return [value, ...more].join(" ").trim();
    if (value.startsWith('"')) {
      try {
        return String(JSON.parse(value));
      } catch {
        // Quoted another way: taken as it is written.
      }
    }
    return value.replace(/^["']|["']$/g, "");
  };
  const name = field("name");
  const description = field("description");
  return { ...(name !== undefined ? { name } : {}), ...(description !== undefined ? { description } : {}), instructions: rest.trim() };
}

/** `text` as a file of a skill's folder. */
export function textFile(path: string, text: string): SkillFile {
  const bytes = new TextEncoder().encode(text);
  let binary = "";
  for (let at = 0; at < bytes.length; at += 0x8000) binary += String.fromCharCode(...bytes.subarray(at, at + 0x8000));
  return { path, data: btoa(binary) };
}

/** A file's text, or null where its bytes are not text. */
export function fileText(file: SkillFile): string | null {
  if (file.data === null) return null;
  try {
    const binary = atob(file.data);
    const bytes = Uint8Array.from(binary, (char) => char.charCodeAt(0));
    if (bytes.includes(0)) return null;
    return new TextDecoder("utf-8", { fatal: true }).decode(bytes);
  } catch {
    return null;
  }
}

/** How many bytes a file holds. */
export function fileSize(file: SkillFile): number {
  if (!file.data) return 0;
  const padding = file.data.endsWith("==") ? 2 : file.data.endsWith("=") ? 1 : 0;
  return (file.data.length * 3) / 4 - padding;
}
