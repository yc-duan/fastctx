// What the skills page shows, worked out from what the World says of the
// account's skills (`./skills-page`): its own, kept and taken down; and
// those found where hosts keep theirs, by the computer each is on and the
// place there. A skill found is on where the account uses its source whole
// and has not turned it off, or picked it of a source it does not use
// whole. A switch pressed is shown at once (`withPressed`) and said to the
// World as that one change: a skill's own, or its source set whole.

import type { GlyphName } from "../conversation/glyphs";
import type { SkillFound, SkillHead, SkillSource, SkillSources } from "../world/skills";
import type { Pickable } from "./agent-machines";

/** A skill the page shows: one of the account's own, kept (`own`) or taken
 *  down (`gone`), one found in a source, or one being begun. */
export type Chosen = { kind: "own"; name: string } | { kind: "gone"; name: string } | { kind: "found"; source: string; name: string } | { kind: "new" };

/** A skill's place in the address, and what tells rows apart. */
export function keyOf(chosen: Chosen): string {
  switch (chosen.kind) {
    case "own":
      return `my/${chosen.name}`;
    case "gone":
      return `gone/${chosen.name}`;
    case "found":
      return `at/${chosen.source}/${chosen.name}`;
    case "new":
      return "new";
  }
}

export function chosenOf(key: string | null): Chosen | null {
  if (!key) return null;
  if (key === "new") return { kind: "new" };
  if (key.startsWith("my/")) return { kind: "own", name: key.slice(3) };
  if (key.startsWith("gone/")) return { kind: "gone", name: key.slice(5) };
  const found = /^at\/([^/]+)\/(.+)$/s.exec(key);
  return found ? { kind: "found", source: found[1]!, name: found[2]! } : null;
}

/** A skill found in a source, and whether the account's conversations are
 *  given it. */
export interface FoundSkill {
  key: string;
  item: SkillFound;
  on: boolean;
}

/** A source and its skills, by their names: those shown, where the box
 *  finds only some. */
export interface SourceShelf {
  source: SkillSource;
  items: FoundSkill[];
  /** How many skills it holds, and how many of them are on. */
  all: number;
  on: number;
}

/** A computer and the sources on it that hold skills. */
export interface MachineShelf {
  /** As the sources write it. */
  name: string;
  /** As it is asked for a file: with its network where another network
   *  has a computer of the name. */
  written: string;
  form: Pickable["form"];
  here: boolean;
  online: boolean;
  sources: SourceShelf[];
}

export interface Shelf {
  own: SkillHead[];
  gone: SkillHead[];
  machines: MachineShelf[];
}

/** The order a computer's sources stand in. */
const KINDS = ["claude", "claude-plugin", "codex", "folder"];

const byName = (a: string, b: string) => a.localeCompare(b, undefined, { numeric: true, sensitivity: "base" });

/** The shelf: the account's own by name, those taken down after them; then
 *  each computer with skills found on it, this one first and those offline
 *  last, a source that holds none left out. `machines` are the computers of
 *  the account's network; with `here`, this computer stands among them
 *  though nothing was found on it, for a folder of it to be named. */
export function shelfOf(heads: SkillHead[], sources: SkillSources | null, machines: Pickable[], here = false): Shelf {
  const own = heads.filter((head) => !head.retired).sort((a, b) => byName(a.name, b.name));
  const gone = heads.filter((head) => head.retired).sort((a, b) => byName(a.name, b.name));
  const off = new Set(sources?.off ?? []);
  const picks = new Set(sources?.picks ?? []);
  const grouped = new Map<string, SourceShelf[]>();
  for (const source of sources?.sources ?? []) {
    const items = source.items
      .filter((item) => inside(item.path))
      .map((item) => {
        const key = `${source.id}/${item.name}`;
        return { key: keyOf({ kind: "found", source: source.id, name: item.name }), item, on: source.enabled ? !off.has(key) : picks.has(key) };
      })
      .sort((a, b) => byName(a.item.name, b.item.name));
    if (!items.length) continue;
    const shelf = { source, items, all: items.length, on: items.filter((one) => one.on).length };
    grouped.set(source.machine, [...(grouped.get(source.machine) ?? []), shelf]);
  }
  const shelves: MachineShelf[] = [...grouped].map(([name, found]) => {
    const machine = machines.find((one) => one.name === name);
    return {
      name,
      written: machine?.written ?? name,
      form: machine?.form ?? "desktop",
      here: !!machine?.here,
      online: !!machine?.here || machine?.online === true,
      sources: found.sort((a, b) => KINDS.indexOf(a.source.kind) - KINDS.indexOf(b.source.kind) || byName(a.source.label, b.source.label)),
    };
  });
  const local = here ? machines.find((one) => one.here) : undefined;
  if (local && !shelves.some((one) => one.here)) shelves.push({ name: local.name, written: local.written, form: local.form, here: true, online: true, sources: [] });
  shelves.sort((a, b) => Number(b.here) - Number(a.here) || Number(b.online) - Number(a.online) || byName(a.name, b.name));
  return { own, gone, machines: shelves };
}

/** Whether `said` holds every word of `query`, case aside; an empty query
 *  finds anything. */
export function finds(query: string, ...said: string[]): boolean {
  const lower = said.join(" ").toLowerCase();
  return query.toLowerCase().split(/\s+/).filter(Boolean).every((word) => lower.includes(word));
}

/** The shelf with only what `query` finds, by a skill's name and when it
 *  applies: a group none of whose skills is found is left out. */
export function found(shelf: Shelf, query: string): Shelf {
  if (!query.trim()) return shelf;
  const heads = (all: SkillHead[]) => all.filter((head) => finds(query, head.name, head.title, head.description));
  const machines = shelf.machines
    .map((machine) => ({
      ...machine,
      sources: machine.sources.map((source) => ({ ...source, items: source.items.filter((one) => finds(query, one.item.name, one.item.description)) })).filter((source) => source.items.length),
    }))
    .filter((machine) => machine.sources.length);
  return { own: heads(shelf.own), gone: heads(shelf.gone), machines };
}

/** The source a key of a found skill names, with that skill, on the shelf. */
export function foundAt(shelf: Shelf, chosen: { source: string; name: string }): { machine: MachineShelf; source: SourceShelf; skill: FoundSkill } | null {
  for (const machine of shelf.machines) {
    for (const source of machine.sources) {
      if (source.source.id !== chosen.source) continue;
      const skill = source.items.find((one) => one.item.name === chosen.name);
      return skill ? { machine, source, skill } : null;
    }
  }
  return null;
}

/** A switch pressed and not yet answered: one skill of a source, or, with
 *  no name, every skill of it. */
export interface Pressed {
  source: string;
  name: string | null;
  on: boolean;
}

/** What a source is set to so that every skill of it is on, or none is:
 *  used whole with nothing turned off, or used no longer. A folder the
 *  account named stays a source while it is named, so each of its skills
 *  is turned off instead. */
export function wholeSet(source: SkillSource, on: boolean): { enabled: boolean; off: string[] } {
  if (on) return { enabled: true, off: [] };
  return source.kind === "folder" ? { enabled: true, off: source.items.map((item) => item.name) } : { enabled: false, off: [] };
}

/** `shelf` as it will stand once the switches `pressed` are answered, each
 *  in the order pressed. */
export function withPressed(shelf: Shelf, pressed: readonly Pressed[]): Shelf {
  if (!pressed.length) return shelf;
  const sources = (found: SourceShelf[]) =>
    found.map((source) => {
      const mine = pressed.filter((one) => one.source === source.source.id);
      if (!mine.length) return source;
      let items = source.items;
      for (const one of mine) items = items.map((item) => (one.name === null || one.name === item.item.name ? { ...item, on: one.on } : item));
      return { ...source, items, on: items.filter((item) => item.on).length };
    });
  return { ...shelf, machines: shelf.machines.map((machine) => ({ ...machine, sources: sources(machine.sources) })) };
}

/** How a source is named on the shelf: its host's mark, the host or the
 *  plugin or the folder, and where under it. */
export interface SourceSaid {
  glyph: GlyphName;
  name: string;
  place: string;
}

const parts = (path: string) => path.split(/[\\/]+/).filter(Boolean);

export function sourceSaid(source: SkillSource, plugin: (name: string) => string): SourceSaid {
  const at = parts(source.location);
  switch (source.kind) {
    case "claude":
      return { glyph: "claude", name: "Claude Code", place: at.at(-1) ?? "" };
    case "claude-plugin":
      return { glyph: "plug", name: plugin(source.label.replace(/^Claude Code plugin\s+/, "")), place: "" };
    case "codex":
      return { glyph: "codex", name: "Codex", place: at.slice(-2).join("/") };
    default:
      return { glyph: "folder", name: at.at(-1) ?? source.location, place: "" };
  }
}

/** A found skill's name as its row says it under its source: a plugin's
 *  without the plugin before it, which the source's line says already. */
export function shortName(source: SkillSource, name: string): string {
  if (source.kind !== "claude-plugin") return name;
  const at = name.indexOf(":");
  return at > 0 ? name.slice(at + 1) : name;
}

/** Whether `path` stays within its source's place: relative, and never
 *  going up out of it. A conversation is told of no other
 *  (`fastctx-node`, `skills/sources.rs`), and none is listed. */
export function inside(path: string): boolean {
  if (!path || /^([\\/]|[A-Za-z]:)/.test(path)) return false;
  return path.split(/[\\/]/).every((part) => part !== "..");
}

/** Where a found skill's file is, as its computer writes paths. */
export function fileOf(source: SkillSource, item: SkillFound): string {
  return `${source.location.replace(/[\\/]+$/, "")}/${item.path}`;
}

/** The folder a found skill is: its file's, a command's file being alone
 *  in none of its own. */
export function folderOf(source: SkillSource, item: SkillFound): string {
  const file = fileOf(source, item);
  return file.slice(0, Math.max(0, file.lastIndexOf("/")));
}

/** How many skills a source lists before it is folded until opened. */
export const FOLD_OVER = 8;
