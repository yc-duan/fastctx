// What each machine's node keeps of its agents' logins: the JSON form of
// `fastctx_types::logins` (`world-agent-logins.md`). Reading it starts no
// process; a scan, a folder's search, a change or a fresh read of limits
// happens only when asked. A login is a directory; the World lists exactly
// the logins its tools are put into.

import type { InventoryObservation } from "./world";
import type { PauseState } from "./risk";
import type { AgentLimits, AgentModel, Fact, Integration } from "./agents";
import type { DiffLine } from "./run-facts";
import type { AgentName, MachineName, Timestamp } from "./wire";
import type { HubAccount } from "./accounts";

/** Every machine asked: this one, or each the user may look at. */
export interface WorldLogins {
  machine: MachineName;
  machines: MachineLoginsHeard[];
}

export type MachineLoginsHeard = { observation?: InventoryObservation } & (
  | { kind: "answered"; logins: MachineLogins }
  | { kind: "offline"; machine: MachineName; since: Timestamp | null }
  | { kind: "no_answer"; machine: MachineName; reason: string }
  /** Not heard from lately and asked now, told so to a reader that takes
   *  what is known at once: the logins topic moves once it answered. */
  | { kind: "asking"; machine: MachineName });

/** One machine's record. */
export interface MachineLogins {
  machine: MachineName;
  /** The scan running now, or the last one; absent before the first. */
  scan?: Scan;
  codex: AgentLogins;
  claude: AgentLogins;
  /** Whether its node keeps the workbench by login (`Login.workbench`);
   *  an earlier one keeps it by account alone. */
  by_login?: boolean;
  /** The other agents found there, connected through their configuration
   *  alone (`world-layers.md`, 支持尽可能多的智能体), by name. */
  others?: Record<string, AgentLogins>;
  /** The folders the user chose there for logins kept below them. */
  folders?: Folder[];
}

/** One agent on a machine: its programs, and its logins in three groups. */
export interface AgentLogins {
  /** How an agent of `MachineLogins.others` is named, as its description
   *  names it; Codex and Claude Code are named by the interface. */
  title?: string;
  /** Its programs found here without running any; empty before a scan. */
  programs: FoundProgram[];
  /** The logins the World lists and uses: those its tools are put into. */
  listed: Login[];
  /** The others the usual places or the user gave; each can be put in. */
  candidates: Login[];
  /** Always empty: what a folder's search found is in the machine's
   *  `folders`. Kept for interfaces from before folders. */
  elsewhere: LooksLike[];
}

export interface Login {
  dir: string;
  /** The one the agent's programs use when nothing names another. */
  default: boolean;
  found: Found;
  /** Who is logged in, as the agent said when last asked; absent before. */
  identity?: Identified;
  /** Its usage windows as last read, with when; never read is unavailable. */
  limits: Fact<AgentLimits>;
  /** Indexes into the agent's `programs` of those that use this login:
   *  putting the World's tools in gives each of them `run`. */
  programs: number[];
  /** `in` for every listed login; a candidate is `out`, `old` where an old
   *  fastctx put its own in, `absent` where the program is not here. */
  integration: Integration;
  /** Claude Code: whether the World's conversations start without asking
   *  for approvals; granted with the tools. Read for listed logins only. */
  unattended?: boolean;
  /** Codex: whether the World names new conversations in it the way the
   *  official client does. On unless turned off. */
  auto_title?: boolean;
  /** Whether a week the vendor cleared before its reset counts anew from
   *  then, as its owner chose; off unless turned on. */
  reset_in_place?: boolean;
  /** The login's week in quota dollars as its owner set it, in millionths;
   *  absent is the World's default. A node of before keeps none. */
  week?: number;
  /** How far a week's own figure may stand from that, in percent either
   *  way, as its owner set it; absent is the World's default. */
  swing?: number;
  /** The program the World starts for it. */
  launcher?: Launcher;
  /** The models a conversation in it can start on, as last read. */
  models?: AgentModel[];
  /** Claude Code: what those who hold the machine changed in the models it
   *  offers; absent from a node that cannot change them. */
  model_edits?: ModelEdits;
  model_discovery?: ModelDiscovery;
  /** Codex and Claude Code: compacting a conversation idle a while, as the
   *  reader set it for this login; absent where they never set it, and
   *  from a node that cannot. */
  idle_compaction?: IdleCompaction;
  /** The change running in it now, or the last since the node started. */
  change?: LoginChange;
  /** Claude Code: the login's week as its ledger reckons it, for one who
   *  sees the login whole; absent from a node of before, and where its node
   *  leaves it out. */
  ledger?: LedgerWeek;
  /** Claude Code: what the reader used of the login's week, where an
   *  assistance holds them to a part of it. */
  mine?: MyWeek;
  /** The pauses in force on it: every one for a holder of the machine, the
   *  reader's own for one it assists; absent from a node of before. */
  pauses?: PauseState[];
  /** A holder of the machine turned off the automatic pausing Claude's
   *  safety classifier sets on it; told to those who hold the machine. */
  auto_off?: boolean;
  refresh_pending?: "inventory" | "usage";
  /** What bringing the World's tools in it up to date waits for: none
   *  when they are as this fastctx writes them. */
  drift?: Drift;
  /** The workbench is open in it (`world-layers.md`, 工作台：在一个登录上
   *  打开). */
  workbench?: boolean;
}

/** Why the World's tools in a listed login were not brought up to date by
 *  themselves: something of theirs the user changed, or Codex's shared
 *  output limit, which only the user raises. */
export type Drift = { kind: "changed"; location: string; reason: string } | { kind: "asks"; limit: OutputLimit };

/** A Claude Code login's models as changed from the World's own table: rows
 *  taken out, then model ids added, offered after the rows. */
export interface ModelEdits {
  removed?: string[];
  added?: string[];
}

/** One change of a login's models: offer one, no longer offer one, or the
 *  World's own table again. */
/** Compacting a conversation once it has been idle `after_minutes`, when it
 *  holds at least `min_tokens` of context (Issue #57). */
export interface IdleCompaction {
  on: boolean;
  after_minutes: number;
  min_tokens: number;
}

/** What the user set for one conversation alone: each part absent follows
 *  its agent's setting for the account it works for. */
export interface IdleChoice {
  on?: boolean;
  after_minutes?: number;
  min_tokens?: number;
}

/** What a setting never changed holds, once turned on, and its bounds. */
export const IDLE_DEFAULT: IdleCompaction = { on: false, after_minutes: 50, min_tokens: 100_000 };
export const IDLE_MINUTES = { least: 5, most: 240 };
export const IDLE_TOKENS_MOST = 2_000_000;

export interface ModelDiscovery {
  last_success?: Timestamp;
  issue?: "missing" | "timeout" | "unsupported" | "invalid" | "denied" | "unavailable";
}

export type ModelChange = { do: "add"; model: string } | { do: "remove"; model: string } | { do: "reset" } | { do: "refresh" };

export type Found = "default" | "home" | "added" | "elsewhere";

export interface Identified {
  at: Timestamp;
  who: Fact<Identity>;
}

/** Who is logged in, as the agent says without its credentials read. */
export interface Identity {
  logged_in: boolean;
  /** Codex "chatgpt", "apiKey" or "apiProvider"; Claude Code "claude.ai" (a /login
   *  subscription login) or "oauth_token" (a long-lived token from the
   *  environment, which names no account and no plan); others as named. */
  method?: string;
  email?: string;
  organization?: string;
  /** The plan as the agent names it: "plus", "pro", "max", …. */
  plan?: string;
}

export interface Launcher {
  path: string;
  /** As the program said when last started (Codex), or as its own records
   *  say (Claude Code). */
  version?: string;
  desktop_app: boolean;
}

/** A program found without running it. */
export interface FoundProgram {
  /** The command-line program; absent where its container holds none yet. */
  path?: string;
  how: Installed;
  /** The command-line program's own version, when its records say. */
  version?: string;
  /** The extension or desktop app it comes inside, with that one's own
   *  version, which is not the program's. */
  within?: Within;
  /** Whether typing the agent's command in a terminal here runs it. */
  on_path: boolean;
}

export type Installed =
  | "npm"
  | "pnpm"
  | "yarn"
  | "bun"
  | "official"
  | "winget"
  | "scoop"
  | "chocolatey"
  | "homebrew"
  | "desktop_app"
  | "extension"
  | "path";

export interface Within {
  /** "VS Code", "Cursor", "ChatGPT", "Claude", …. */
  name: string;
  /** The extension's or package's identifier: "openai.chatgpt". */
  id: string;
  version?: string;
  path: string;
}

export interface LooksLike {
  dir: string;
  /** The names in it that make it look like a login. */
  traces: string[];
}

export interface Scan {
  started_at: Timestamp;
  /** The usual places, each login there asked who it is, and the programs. */
  usual: Stage;
  /** Places that could not be looked into, and why. */
  unreadable?: string[];
}

/** A folder the user chose, for the logins kept below it. */
export interface Folder {
  dir: string;
  /** Its search, running or the last one; absent before the first. */
  search?: FolderSearch;
}

/** A search of everything below a folder, by the names in it. */
export interface FolderSearch {
  stage: Stage;
  /** Directories listed so far. */
  directories: number;
  /** Directories that could not be listed. */
  unreadable: number;
  /** What looks like a login below it that the World does not know yet;
   *  no one has asked who is logged in there. */
  found: FoundIn[];
}

export interface FoundIn {
  agent: AgentName;
  /** Relative to the folder. */
  path: string;
  /** The names in it that make it look like a login. */
  traces: string[];
}

/** What the user does with a folder: choose it (a folder that is a login
 *  becomes a candidate), stop its search, or no longer search it. */
export type FolderChange = { change: "choose" } | { change: "stop" } | { change: "forget" };

export type Stage =
  | { state: "running" }
  | { state: "done"; at: Timestamp }
  | { state: "stopped"; at: Timestamp }
  | { state: "failed"; at: Timestamp; reason: string };

/** A step of signing a login in through its own program
 *  (`fastctx_types::sign_in::SignInStep`): a finish or a cancel names the
 *  attempt its begin answered with. */
export type SignInStep = { step: "begin" } | { step: "finish"; code: string; attempt?: string } | { step: "cancel"; attempt?: string };

/** Where a sign-in stands after a step (`fastctx_types::sign_in::SignIn`). */
export type SignIn = { state: "waiting"; url: string; minutes: number; attempt: string } | { state: "done"; said: string } | { state: "ended" };

/** Putting the World's tools into a login (`into`), or taking them out. */
export interface LoginChange {
  into: boolean;
  started_at: Timestamp;
  steps: ChangeStep[];
  /** Absent while it runs. */
  end?: ChangeEnd;
}

export interface ChangeStep {
  step: Step;
  state: StepState;
}

export type Step =
  | { step: "program" }
  | { step: "command"; command: string }
  | { step: "files"; changed?: string[] }
  | { step: "check"; scope: string };

export type StepState = { state: "running" } | { state: "done" } | { state: "failed"; reason: string };

export type ChangeEnd =
  | { end: "done"; at: Timestamp; workbench?: boolean; leftovers?: string[]; kept?: Kept[] }
  | { end: "failed"; at: Timestamp; reason: string; output_limit?: OutputLimit };

export interface Kept {
  location: string;
  reason: string;
}

/** Codex's shared output limit, set lower than the World needs: raised only
 *  with the user's explicit word. */
export interface OutputLimit {
  location: string;
  current: number;
  requested: number;
}

/** What a change would do, worked out with nothing written. */
export interface ChangePreview {
  agent: AgentName;
  dir: string;
  into: boolean;
  files: FilePreview[];
  /** Claude Code's own commands it would run. */
  commands?: string[];
  /** Set when putting the tools in needs the output limit raised. */
  output_limit?: OutputLimit;
  /** What it leaves as the user has it. */
  kept?: Kept[];
  /** The same change, one card each kind in the order it is made, with
   *  the lines it adds and takes out; empty from an older node. */
  cards?: ChangeCard[];
  /** What it was worked out from: the change is refused when the files
   *  moved on since. */
  fingerprint?: string;
  /** The agent's own shell cannot be turned off: it runs commands both ways. */
  keeps_shell?: boolean;
}

/** One kind of change connecting a login makes (`world-layers.md`). */
export type Change = "tools" | "limits" | "shell" | "guidance" | "plugin" | "consent" | "legacy";

export interface ChangeCard {
  change: Change;
  files: FileDiff[];
  commands?: string[];
}

/** The lines of one file a kind of change touches; a value that might be a
 *  secret, on a line the World does not write, comes masked. */
export interface FileDiff {
  path: string;
  how: FileHow;
  lines: DiffLine[];
  /** How many more lines there were than one card holds. */
  more?: number;
}

export interface FilePreview {
  path: string;
  how: FileHow;
  items: ItemChange[];
}

export type FileHow = "created" | "changed" | "removed";

/** One item that would change; values only for what the World writes. */
export interface ItemChange {
  item: string;
  how: FileHow;
  before?: string;
  after?: string;
  /** The values exist but are not shown: they might be the user's. */
  withheld?: boolean;
}

/** A metered login’s week as its ledger reckons it, rounded to what the
 *  pages show (`fastctx_types::logins::LedgerWeek`): Fable of a hundred of
 *  the whole login's line; what each account it assists used, each of a
 *  thousand of the week's figure; when the week ends, where a reading told. */
export interface LedgerWeek {
  codex_base?: number;
  total?: { figure: number; spent: number };
  fable: number;
  fable_held?: boolean;
  shares?: WeekShare[];
  ends?: Timestamp;
}

/** What one account a login assists used of its week, each of a thousand of
 *  the week's figure. */
export interface WeekShare {
  account: HubAccount;
  week: number;
  fable: number;
}

/** What the reader used of a login's week, each of a thousand of the week's
 *  figure, and when the week ends. */
export interface MyWeek {
  figure?: number;
  week: number;
  fable: number;
  ends?: Timestamp;
}
