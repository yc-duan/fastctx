// What the side of a conversation needs from the World: its plan, its goal
// and the colleagues it asked, followed as they change, and what the user
// does to them. Each `watch` returns how to stop following.

import type { ListDirectory } from "../files/tree";
import type { FilesWords } from "../files/words";
import type { PageSeams, PlanShown } from "../plan/panel";
import type { BrowserOptions } from "../history/browser";
import type { PlanWords } from "../plan/words";
import type { Address } from "../world/wire";
import type { CollabNode, GoalShown, PastGoal, WhereShown } from "./types";
import type { SideWords } from "./words";
import type { ReportIssue } from "./record-watch";

/** The colleagues followed: stopped, or asked for more or less of them. */
export interface Following {
  stop(): void;
  /** Whether a page shows the colleagues' goals now. */
  detail(shown: boolean): void;
}

export interface SideSeams {
  words: SideWords;
  /** The conversation the side belongs to. */
  self: Address;
  /** No goal is set here: a Codex conversation the user opened in Codex's
   *  own app, editor or command line, whose turns the World neither sees
   *  nor starts (`world-goal.md`). */
  noGoal?: boolean;
  tasks?: import("./task-source").SourceOf;
  plan: {
    words: PlanWords;
    /** The plan's seams but its answers, which go in as the user's words. */
    seams: Omit<PageSeams, "answer">;
    watch(show: (plan: PlanShown | null) => void, report?: ReportIssue): () => void;
  };
  goal: {
    watch(show: (goal: GoalShown | null, revoked?: boolean) => void, report?: ReportIssue): () => void;
    /** Sets the goal or its words anew, opening one done again. `seen` is
     *  the version the user began from; each resolves false when the goal
     *  changed elsewhere first. */
    set(objective: string, seen?: number, standing?: boolean): Promise<boolean>;
    /** The conversation's earlier goals, oldest first. */
    past(): Promise<PastGoal[]>;
    pause(seen?: number): Promise<boolean>;
    resume(seen?: number): Promise<boolean>;
    clear(seen?: number): Promise<boolean>;
  };
  /** The colleagues the conversation asked: who each is and how it
   *  stands, as the World is pushed; with `detail`, each one's goal too,
   *  read only while a page shows them. */
  colleagues(show: (nodes: CollabNode[]) => void): Following;
  /** Where it works, followed as the World changes. */
  where(show: (where: WhereShown | null) => void): () => void;
  /** The account's MCP servers, each turned off or on for this
   *  conversation from its next start (`Management::Mcp`). */
  mcp?: {
    servers(): Promise<string[]>;
    set(off: string[]): Promise<void>;
  };
  /** Shows a folder of this computer in the system's own window, where this
   *  is a computer. */
  reveal?: (path: string) => void;
  /** The files the conversation changed and the folders it works in
   *  (`files-page.ts`): their words, and how a machine's folders are read. */
  files?: {
    words: FilesWords;
    list: ListDirectory | null;
    home(machine: string): Promise<string | null>;
    /** Goes to a machine's own page of files, at one of its folders. */
    browse?(machine: string, folder: string | null): void;
  };
  /** The histories its model works with (`world-history.md`): its project's,
   *  with its own from before it joined after it; or, in no project, its
   *  own. They are shown as `../history/browser` shows them. */
  history?: {
    browser: BrowserOptions;
    /** The project whose history the first is, for one in a project. */
    project?: string;
  };
}
