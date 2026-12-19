// What a terminal or Codex finds first on its PATH when it is not this
// computer's World program: a line to read, its paths and why on hover, and
// whether it is the old release whose unapply deletes the whole .fastctx.

import type { PathCommand } from "../world/renewal";
import { buildLabel } from "../world/renewal";
import type { SettingsWords } from "./words";

export interface PathFact {
  lookup: PathCommand["lookup"];
  text: string;
  heading: string;
  detail: string;
  legacy: boolean;
}

export function pathFacts(commands: PathCommand[] | undefined, words: SettingsWords): PathFact[] {
  return (commands ?? [])
    .filter((command) => !command.is_world || command.legacy_unapply)
    .map((command) => {
      const where = words.pathLookup[command.lookup];
      const missing = command.lookup === "codex" && command.is_world === null && command.path === "fastctx";
      const text = missing ? words.pathMissing
        : command.is_world === null || !command.build ? words.pathUnknown(where)
        : words.pathDifferent(where, command.build.version);
      const detail = [command.path, command.executable && command.executable !== command.path ? `→ ${command.executable}` : "", command.build ? buildLabel(command.build) : "", command.error ?? ""]
        .filter(Boolean)
        .join("\n");
      const heading = command.legacy_unapply && command.build ? `${where} ${command.build.version}` : text;
      return { lookup: command.lookup, text, heading, detail, legacy: command.legacy_unapply };
    });
}

/** The same situation, written once, so the notice is not shown again for it. */
export function pathSignature(facts: PathFact[]): string {
  return JSON.stringify(facts.map(({ lookup, detail, legacy }) => [lookup, detail, legacy]));
}
