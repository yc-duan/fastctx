export interface Preferences {
  theme: "warm-white" | "warm-black" | "ink-black";
  lang: "zh" | "en";
  autoTheme: boolean;
  sendKey: "modified" | "enter";
  textSize: 15 | 16 | 17 | 18;
  motion: "always" | "system" | "off";
  notifications: boolean;
}

export interface ContextPiece {
  label: string;
  body: string;
  preview?: { file: string; code: string };
}

export interface Location {
  route: string;
  hub?: string;
}

/** The editor owns navigation. None of these messages is a shell command,
 * a URI handler, or an instruction to write to a local path. */
export type Destination =
  | { kind: "folder"; machine: string; path: string }
  | { kind: "file"; machine: string; path: string; line?: number; column?: number; last?: number; git?: boolean }
  | { kind: "attachment"; source: unknown }
  | { kind: "skill"; title: string; source: string; data: string }
  | { kind: "snapshot"; title: string; source: string; text: string }
  | { kind: "changes"; machine: string; path: string; before: string; after: string; at: number }
  | { kind: "unavailable"; machine: string; path: string; reason: "missing" | "large" }
  | { kind: "history"; machine: string; path: string; request: string; start: number; total: number;
      items: { at: number; added: number; removed: number; kept: boolean }[] };
