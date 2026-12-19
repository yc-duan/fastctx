import { invoke } from "@tauri-apps/api/core";
import { observe } from "./delivery";
import type { Choice, Piece, Reader, Runner } from "./memories";
import type { Address } from "./wire";

export type Role = "plan" | "goal";
export interface Settings {
  on: boolean;
  runner: Runner;
  since: string;
  illustrate?: boolean;
}
export interface View {
  version: number | null;
  settings: Settings | null;
}

export type State = "done" | "focus" | "next" | "waiting";
export interface Brief {
  title: string;
  picture: string | null | { scene: string; strokes: import("../film/still").Mark[] | null };
  steps: { text: string; state: State }[];
}
export interface Publication {
  owner: Address;
  version: number;
  at: string;
  settings: number;
  brief: Brief | null;
}

export interface Edition extends Publication {
  published: string;
  revision: number;
}

export interface BriefPage {
  settings: number;
  cards: Edition[];
  before: number | null;
  latest_only?: boolean;
}

export interface CardDelivery {
  page: BriefPage;
  older?(before: number): Promise<BriefPage>;
}

export type Action =
  | { action: "brief_page"; owner: Address; before: number }
  | { action: "view"; role: Role }
  | { action: "logins" }
  | { action: "configure"; role: Role; expected: number | null; runner: Runner; illustrate?: boolean }
  | { action: "enable"; role: Role; expected: number; on: boolean };

export type Answer = { kind: "view"; view: View } | { kind: "logins"; choices: Choice[] } | { kind: "saved" } | { kind: "brief_page"; page: BriefPage };

export interface Tasks {
  ask(action: Action): Promise<Answer>;
  settings(take: (piece: Piece) => void): Promise<number>;
  brief(take: (card: BriefPage | null) => void): Promise<number>;
}

export function assignments(reader: Reader): Pick<Tasks, "ask" | "settings"> {
  return {
    ask: (action) => invoke("codex_task", { ...reader, action }),
    settings: (take) => observe<Piece, number>("codex_task_watch", { ...reader }, take),
  };
}

export function tasks(reader: Reader, owner: Address): Tasks {
  return {
    ...assignments(reader),
    brief: (take) =>
      observe<BriefPage | null, number>(
        "plan_brief_watch",
        { ...reader, owner },
        (piece) => take(piece && "kind" in piece ? null : piece),
        () => take(null),
      ),
  };
}
