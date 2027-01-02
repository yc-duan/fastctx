// The way to the World from inside the shell: each function is one of the
// shell's commands (`src-tauri/src/lib.rs`), which is one call of the
// core's client. Outside the shell there is no World to reach, and
// `inShell` says so.

import { timed } from "../measurements";
import { inEditor } from "./editor";
import { sendFile, type Progress } from "./page-upload";
import type { RetentionAnswer, RetentionAsk } from "./retention";
import type { ArchiveRead, PauseAsk, PauseEvent, PauseState } from "./risk";
import type { CallsCsvPart, UsageCallsQuery, UsageCallsPage } from "./usage-calls";
import { Channel, invoke } from "@tauri-apps/api/core";
import { closeDelivery, observe, retryDeliveries } from "./delivery";
import { openUrl } from "@tauri-apps/plugin-opener";
import type { HomeChange, WorldAgents } from "./agents";
import type { CopiesAnswer, CopiesAsk } from "./data";
import type { MoveAsk, Moved } from "./login-move";
import type { ChangePreview, FolderChange, IdleCompaction, LoginChange, MachineLogins, ModelChange, SignIn, SignInStep, WorldLogins } from "./logins";
import type { Control, Controlled, Offers } from "./control";
import type { FileRange } from "./file-read";
import type { HeldRead } from "./reads";
import type { Attachment, FilePlace, SentUploadTarget, UploadTarget } from "./attachments";
import type { ConnectionMode, ConnectionState } from "./device";
import type { Focus } from "./focus";
import type { BytesRead, TextRead } from "../app/reader";
import type { Address, AgentActivity, AgentWindow, MachineName, SessionEvent } from "./events";
import type { Cut, Edge, FindDoc, Found, PartRead, Window } from "../conversation/conversation";
import type { AccountChange, AccountsReply, HubAccount, TokenPeek } from "./accounts";
import type { UsageReport } from "./usage";
import type { HubMoveReply, HubMoveRequest } from "./hub-move";
import type { MachineStats, StatsSeen } from "./stats";
import type { Looked, RemoteHub, RemoteKey, RemoteServer, RemoteStep } from "../app/remote-world";
import type { LookedUp, MapView, NodesReply, ProjectRecord, Stamp, TownSummary, WorldWho } from "./world";

/** A development build asked for its specimen (`?specimen`) draws it even
 *  inside the app's shell, so a phone's own WebView can be tried with real
 *  fingers; a release build has no such door. */
const specimenAsked = import.meta.env.DEV && new URLSearchParams(location.search).has("specimen");

/** Keeps beside the application's data, on this computer only, a recording
 *  of what a conversation's page was given when the page found itself
 *  showing what its records do not (`conversation/self-check.ts`). */
export function conversationCheckKeep(name: string, text: string): Promise<void> {
  return invoke("conversation_check_keep", { name, text });
}

/** Whether the page runs in the app's shell, with the World behind it. */
export function inShell(): boolean {
  return (inEditor() || "__TAURI_INTERNALS__" in window) && !specimenAsked;
}

/** In the shell on a computer, where this machine can be set up; a phone
 *  carries none of that. */
export function onComputer(): boolean {
  return inShell() && !/Android|iPhone|iPad/i.test(navigator.userAgent);
}

let mode: ConnectionMode | null = null;

/** The shell chooses its transport before any page is created. A desktop
 *  started with --device has native dialogs but no local node. */
export function setConnectionMode(selected: ConnectionMode): void {
  mode = selected;
}

export function withLocalNode(): boolean {
  return onComputer() && mode === "local";
}

/** Opens a web link in the system's browser, outside the app. */
export async function openOutside(url: string): Promise<void> {
  if (!/^https?:\/\//i.test(url)) throw new Error(`not a web link: ${url}`);
  if (inShell()) await openUrl(url);
  else window.open(url, "_blank", "noopener");
}

export interface WorldNow {
  here: MachineName;
  who: WorldWho;
  nodes: NodesReply;
  towns: TownSummary[];
  /** The accounts this computer or device is logged in to, hub by hub,
   *  with what each sees. */
  accounts: AccountsReply;
  /** Look visibility and its directory revision, decided by the node or device. */
  machine_presence?: import("./presence").MachinePresence[];
}

/** A piece of a watched conversation: the page holds a part of it near its
 *  reader, the shell the rest (`src-tauri/src/transcript.rs`). */
export type Piece =
  | { kind: "resumed" }
  /** Events after all that was given, from `start` on. */
  | { kind: "extended"; start: number; events: SessionEvent[] }
  /** One thing as it happened, the `at`th event of the conversation. */
  | { kind: "event"; generation?: number; at: number; event: SessionEvent }
  /** The part the page holds in place of all it held, read from the
   *  conversation's timeline: opened anew, or its timeline made anew. */
  | { kind: "replica"; part: import("../conversation/replica").ReplicaPart }
  /** Records the timeline gained, in the order they were written. */
  | { kind: "records"; generation: number; records: import("../conversation/replica").ReplicaRecord[] }
  /** Whether the timeline is still being made from the history. */
  | { kind: "preparing"; preparing: boolean }
  /** The requests that wait for the user now, all of them. */
  | { kind: "waiting"; events: SessionEvent[] }
  /** A request that waits for the user, or the end of one. */
  | { kind: "asked"; event: SessionEvent }
  /** What the turn does as it happens, ahead of the timeline's record of
   *  it: an item begun, changed or ended, its words as they are written. */
  | { kind: "live"; event: SessionEvent }
  | { kind: "ended"; error: string | null }
  /** The conversation was deleted: nothing more of it comes. */
  | { kind: "deleted"; error: string }
  /** Its machine refused this account: nothing more comes until it may. */
  | { kind: "refused"; error: string }
  /** Whether it works now, on which turn, and which words its machine
   *  keeps on their way in. */
  | { kind: "now"; busy: boolean; turn: string | null; kept?: import("../conversation/model").KeptWords[]; halted?: string | null; computer_use?: boolean; computer_revision?: number }
  /** The part the page holds is now this, in place of all it held. */
  | { kind: "window"; window: Window }
  /** What came before arrived: what the page holds stays, moved along. */
  | { kind: "rebased"; generation: number; offset: number; turns_added: number }
  /** The stream broke and is being read again: why, and since when
   *  (milliseconds since the epoch). `gap` when it was this interface that
   *  fell behind, the line holding: the shell starts it again at once. */
  | { kind: "interrupted"; error: string | null; since: number; gap?: boolean };

export type Landed =
  | { kind: "uncertain"; why: string }
  | { kind: "new_turn"; turn: string }
  | { kind: "joined_turn"; turn: string }
  | { kind: "waiting"; why: string | null; answered: boolean }
  | { kind: "sent" }
  | { kind: "handed"; id: string };

export function worldNow(known: string[] = []): Promise<WorldNow> {
  return invoke<WorldNow>("world_now", { known });
}

export type WorldPiece =
  | { kind: "world"; world: WorldNow }
  /** What changed since the piece before (`world/change.ts`). */
  | { kind: "changed"; change: import("./change").Change }
  | { kind: "interrupted"; error: string; since: number };

/** Follows the World: first as it is, then after each change, nothing
 *  asked of any machine meanwhile (`world-network.md`, 近况). Resolves to
 *  the id `unwatch` takes. */
export function watchWorld(
  onPiece: (piece: WorldPiece) => void,
  known: string[] = [],
  onClosed?: () => void,
): Promise<number> {
  return observe<WorldPiece, number>("world_watch", { known }, onPiece, onClosed);
}

/** Watches a resident: the part it opens on, then each piece as it
 *  comes. */
export async function watch(
  who: Address,
  onPiece: (piece: Piece) => void,
): Promise<Watched> {
  return observe<Piece, Watched>("watch", { residentId: who.resident, machineName: who.machine }, onPiece);
}

/** A local display page without a watch or a live cursor. */
export function conversationPreview(who: Address): Promise<import("../conversation/replica").ReplicaPart | null> {
  return invoke("conversation_preview", { residentId: who.resident, machineName: who.machine });
}

/** A conversation opened: the latest part of its timeline, or, from a
 *  machine of an earlier release, the window of its whole history. */
export interface Watched {
  id: number;
  window?: Window;
  replica?: import("../conversation/replica").ReplicaPart;
}

/** A part of the timeline of a conversation shown from it; null when its
 *  timeline was made anew since the page asked. */
export function conversationPage(id: number, generation: number, from: import("../conversation/replica").ReadFrom): Promise<import("../conversation/replica").ReplicaPart | null> {
  return invoke("conversation_page", { id, generation, from });
}

export function unwatch(id: number): Promise<void> {
  closeDelivery(id);
  return invoke("unwatch", { id });
}

/** A part of a watched conversation the page does not hold; null when the
 *  page asked about an earlier reading or there is nothing there. */
export function conversationPart(id: number, generation: number, edge: Edge): Promise<PartRead | null> {
  return invoke("conversation_part", { id, generation, edge });
}

/** An event of a watched conversation kept whole as an object. */
export function conversationObject(id: number, object: string, bytes: number): Promise<import("../conversation/conversation").ExpandedEvent> {
  return invoke("conversation_object", { id, object, bytes });
}

/** One file change as the machine a conversation lives on keeps it
 *  (`conversation.files`), or its end: `change` none once gone. */
export interface FileChangeTold {
  item: string;
  change?: import("./wire").JsonValue;
}

/** The file changes of a watched conversation written after `after` ("" for
 *  all); not known where none are kept, as on a machine of an earlier
 *  release: they are read from its calls then. */
export interface FileChangesTold {
  known: boolean;
  /** The place given means nothing where they were read: read anew. */
  reread: boolean;
  changes: FileChangeTold[];
  through: string;
  more: boolean;
}

export function conversationDesktop(id: number, request: import("./computer-use").DesktopControl): Promise<import("./computer-use").DesktopReport> {
  return invoke("conversation_desktop", { id, request });
}

export function conversationUsage(id: number, query: import("./conversation-usage").UsageQuery): Promise<import("./conversation-usage").UsageReading> {
  return invoke("conversation_usage", { id, query });
}

export function conversationFiles(id: number, after: string): Promise<FileChangesTold> {
  return invoke("conversation_files", { id, after });
}

export function conversationLocate(id: number, generation: number, turn: string): Promise<number | null> {
  return invoke("conversation_locate", { id, generation, turn });
}

/** Where the page can let go of what comes before its latest `events`. */
export function conversationCut(id: number, generation: number, events: number): Promise<Cut | null> {
  return invoke("conversation_cut", { id, generation, events });
}

/** Hands the shell the displayed text of a part, for finding. */
export function conversationIndex(id: number, generation: number, start: number, end: number, docs: FindDoc[]): Promise<boolean> {
  return invoke("conversation_index", { id, generation, start, end, docs });
}

/** Counts words in what the page does not hold and the shell has the text
 *  of, and says what it has not. */
export function conversationFind(id: number, generation: number, query: string, held: [number, number][]): Promise<Found | null> {
  return invoke("conversation_find", { id, generation, query, held });
}

/** What this device keeps of the conversations it viewed: every byte, the
 *  pictures and files shared by them, and each conversation, the largest
 *  first (`fastctx_client::cache::Usage`). */
export interface KeptUsage {
  bytes: number;
  pictures: number;
  conversations: { address: Address; bytes: number; updated: string }[];
}

export function keptUsage(): Promise<KeptUsage> {
  return invoke("kept_usage");
}

/** Lets go of everything this device keeps of conversations. */
export function keptClear(): Promise<void> {
  return invoke("kept_clear");
}

/** Lets go of one conversation this device keeps, and of the pictures only
 *  it showed. */
export function keptForget(address: Address): Promise<void> {
  // The cache knows a conversation by the name its machine has on its hub.
  return invoke("kept_forget", { address: { ...address, machine: address.machine.split(".")[0] } });
}

/** Why words were not said: `again` when no answer came, so saying them
 *  again under the same id is how they go on. */
export interface NotSaid {
  message: string;
  again: boolean;
}

/** The user's words to a conversation. Said again under the same `id`, as
 *  after an answer that never came, they go in once. */
export function talk(who: Address, text: string, attachments: Attachment[] = [], filesOn: string | null = null, id: string | null = null): Promise<{ to: Address; landed: Landed; delivery?: string | null }> {
  return timed("talk", () => invoke("talk", { residentId: who.resident, machineName: who.machine, text, attachments, filesOn, id }));
}

/** The wait before try number `tries` of what goes to `machine`, as the
 *  core paces it: `done` runs once it is over, early when told to try now
 *  or when a way to the machine opens. `unwatch` with the id calls it off. */
export function pause(tries: number, machine: MachineName | null, done: () => void): Promise<number> {
  const over = new Channel<null>();
  over.onmessage = () => done();
  return invoke("pause", { tries, machineName: machine, done: over });
}

/** Everything that broke is tried again now: the window came to the front,
 *  or the system says the network is back. */
export function retryNow(network = false): Promise<void> {
  retryDeliveries();
  return invoke("reconnect", { network });
}

/** Asks this computer's node service to start the node anew, as its user may
 *  with no administrator; resolves once asked. */
export function restartLocalService(): Promise<void> {
  return invoke("restart_local_service");
}

/** An upload as the shell takes it: where the file goes, when it goes to a
 *  machine of an assisted user's, as `place` says. */
function sentTarget(machine: MachineName, target: UploadTarget, operation: string, place: FilePlace | null): SentUploadTarget {
  return { kind: "sent", machine, target, operation, ...(place ?? {}) };
}

/** Pass a native path to the shell. The account controls where the original lives. */
export function uploadPath(machine: MachineName, target: UploadTarget, operation: string, path: string, sent: (bytes: number) => void, place: FilePlace | null = null): Promise<Attachment> {
  const pieces = new Channel<number>();
  pieces.onmessage = sent;
  const upload = sentTarget(machine, target, operation, place);
  return invoke("upload_path", { target: upload, machineName: machine, path, sent: pieces });
}

/** Stream a file held by the WebView with a stable operation across retries. */
export function uploadBytes(machine: MachineName, target: UploadTarget, operation: string, file: import("./page-upload").SelectedFile, place: FilePlace | null = null, progress?: Progress): Promise<Attachment> {
  return sendFile(machine, file, sentTarget(machine, target, operation, place), progress);
}

/** What the user chose for a conversation they open, beyond its agent,
 *  project and model (`fastctx_types::agents::Choices`). */
export interface Choices {
  /** The account it works for, where more than one may open it there. */
  account?: HubAccount;
  /** The machines and folders the user points it at. */
  focus?: Focus;
  /** The agent's home, as the machine it lives on writes it, when not the
   *  default one there. */
  home?: string;
  /** Where the files attached to its first words go, other than images,
   *  for an agent assisting the user. */
  files_on?: string;
  /** The account's MCP servers it starts without. */
  private_chat?: boolean;
  mcp_off?: string[];
}

/** Opens a conversation with an agent; the model and reasoning effort are
 *  the official program's own names, and its defaults where not given. */
export function open(
  agent: string,
  machine: MachineName,
  town: string | null,
  text: string,
  model: string | null = null,
  effort: string | null = null,
  attachments: Attachment[] = [],
  choices: Choices = {},
  reportWaiting?: () => void,
): Promise<{ to: Address; landed: Landed; delivery?: string | null }> {
  const waiting = reportWaiting ? new Channel<null>() : null;
  let active = true;
  if (waiting) waiting.onmessage = () => { if (active) reportWaiting?.(); };
  return timed("open", async () => {
    try {
      return await invoke<{ to: Address; landed: Landed; delivery?: string | null }>("open", {
        agent, town, machineName: machine, text, model, effort, attachments, choices, waiting,
      });
    } finally {
      active = false;
    }
  });
}

/** The agents each machine can start, as their own programs say; one
 *  machine, or all of them. */
/** `atOnce`: what is known of each machine at once, one not heard from
 *  lately told as being asked; the logins topic moves once it answered. */
export function agents(machine: MachineName | null, atOnce = false): Promise<WorldAgents> {
  return invoke("agents", { machineName: machine, atOnce });
}

/** Stops the turn the user saw running (`turn`), and no turn begun since.
 *  Seeing none, with the ids of the words that were on their way
 *  (`words`), only the turn that takes those; without either, whatever
 *  runs. */
export function stop(who: Address, turn: string | null = null, words: string[] | null = null): Promise<boolean> {
  return invoke("stop", { residentId: who.resident, machineName: who.machine, turn, words });
}

/** A project's overview: its map, and who is in its town now. */
export function project(town: string): Promise<{ map: MapView; who: WorldWho }> {
  return invoke("project", { town });
}

/** The map alone; live residents and jobs come through WatchWorld. */
export function projectMap(town: string): Promise<MapView> {
  return invoke("project_map", { town });
}

/** Read once on entry, then only after a resident moves into or out of town. */
export function projectFormer(town: string): Promise<WorldWho> {
  return invoke("project_who", { town });
}

/** A text file on a machine, or a piece of it, read for the user; `held`
 *  lets go of it and hears how it goes. */
export function readText(machine: MachineName, path: string, range: FileRange, held?: HeldRead): Promise<TextRead> {
  return invoke("read_text", { machineName: machine, path, range, ...held?.args });
}

/** A file on a machine, whole, as bytes for the page to show as it is. */
export function readBytes(machine: MachineName, path: string, held?: HeldRead): Promise<BytesRead> {
  return invoke("read_bytes", { machineName: machine, path, ...held?.args });
}

/** How the shell reaches the World now: its own node, or as a device. */
export function connectionState(): Promise<ConnectionState> {
  return invoke("connection_state");
}

/** The user's word on whether Claude Code on a machine, in one of its
 *  homes or its default one, may run the World's sessions without
 *  approvals; what it now records, and whether it changed. */
export function claudeConsent(
  machine: MachineName,
  accept: boolean,
  home: string | null = null,
): Promise<{ accepted: boolean; changed: boolean }> {
  return invoke("claude_consent", { machineName: machine, accept, home });
}

/** What the owner of a machine asks of the copies it holds of the
 *  conversations living on other machines (`Call::MachineCopies`). */
export function machineCopies(machine: string, ask: CopiesAsk): Promise<CopiesAnswer> {
  return invoke("machine_copies", { machineName: machine, ask });
}

/** The rule a machine deletes its conversations idle long enough by: read,
 *  or set by its owner or by an account its agents assist
 *  (`Call::ConversationRetention`), asked as `account` where it is known. */
export function conversationRetention(machine: string, ask: RetentionAsk, account?: HubAccount): Promise<RetentionAnswer> {
  return invoke("conversation_retention", { machineName: machine, ask, account: account ?? null });
}

/** Adds an agent's home on a machine, or hides one or shows it again. */
export function agentHomes(machine: MachineName, change: HomeChange): Promise<void> {
  return invoke("agent_homes", { machineName: machine, change });
}

/** What one machine, or every machine the user may look at, keeps of its
 *  agents' logins; nothing is started to read it. */
/** `atOnce`, as `agents` takes it. */
export function agentLogins(machine: MachineName | null, atOnce = false): Promise<WorldLogins> {
  return invoke("agent_logins", { machineName: machine, atOnce });
}

/** Scans a machine for its agents, answered once the usual places are
 *  done while its chosen folders are searched again; with `stop`, stops
 *  those searches. */
export function scanAgents(machine: MachineName, stop: boolean): Promise<MachineLogins> {
  return invoke("scan_agents", { machineName: machine, stop });
}

/** Takes up a directory on a machine as a candidate login of `agent`,
 *  asking who is logged in there. */
export function addAgentLogin(machine: MachineName, agent: string, dir: string): Promise<MachineLogins> {
  return invoke("add_agent_login", { machineName: machine, agentName: agent, dir });
}

/** Chooses a folder on a machine for logins, stops its search, or no
 *  longer searches it. */
export function agentFolder(machine: MachineName, dir: string, change: FolderChange): Promise<MachineLogins> {
  return invoke("agent_folder", { machineName: machine, dir, change });
}

/** The system's own folder picker on this computer; null when cancelled. */
export function pickFolder(): Promise<string | null> {
  return invoke("pick_folder");
}

/** What putting the World's tools into a login (`into`), or taking them
 *  out, would change, with nothing written; with `takeBack`, rewriting what
 *  the user changed of them too. */
export function previewAgentChange(machine: MachineName, agent: string, dir: string, into: boolean, takeBack = false, workbench?: boolean): Promise<ChangePreview> {
  return invoke("preview_agent_change", { machineName: machine, agentName: agent, dir, into, takeBack, workbench });
}

/** Puts the World's tools into a login, or takes them out, by its
 *  machine's node; answered when the change has ended. Its steps are in
 *  the record (`agentLogins`) as it goes. */
export function changeAgentLogin(
  machine: MachineName,
  agent: string,
  dir: string,
  into: boolean,
  raiseOutputLimit = false,
  takeBack = false,
  expected?: string,
  workbench?: boolean,
): Promise<LoginChange> {
  return timed("change_agent_login", () => invoke("change_agent_login", { machineName: machine, agentName: agent, dir, into, raiseOutputLimit, takeBack, expected, workbench }));
}

/** Reads a login's limits afresh on its machine. */
export function readAgentLimits(machine: MachineName, agent: string, dir: string): Promise<MachineLogins> {
  return invoke("read_agent_limits", { machineName: machine, agentName: agent, dir });
}

/** Takes a step of signing a login in through its own program, on its
 *  machine: the link to open first, then the code the page showed. */
export function signInAgentLogin(machine: MachineName, agent: string, dir: string, step: SignInStep): Promise<SignIn> {
  return invoke("sign_in_agent_login", { machineName: machine, agentName: agent, dir, step });
}

/** Turns naming new Codex conversations in a login on or off. */
export function setAgentTitle(machine: MachineName, agent: string, dir: string, on: boolean): Promise<MachineLogins> {
  return invoke("set_agent_title", { machineName: machine, agentName: agent, dir, on });
}

/** Sets what a login's week is expected to hold, in millionths of a quota
 *  dollar, none being the World's default again; and, where given, how far
 *  a week's figure may stand from it, in percent either way. */
export function setAgentWeek(machine: MachineName, agent: string, dir: string, week: number | null, swing?: number): Promise<MachineLogins> {
  return invoke("set_agent_week", { machineName: machine, agentName: agent, dir, week, swing: swing ?? null });
}

/** Pauses a subject's use of a login on a machine, or lets its pause go, as
 *  a holder of the machine asking as `by` (`agent-pause-risk-control`): how
 *  each subject's use of the login stands then. */
export function riskPause(machine: MachineName, agent: string, dir: string, by: HubAccount, ask: PauseAsk): Promise<PauseState[]> {
  return timed("risk_pause", () => invoke("risk_pause", { machineName: machine, agentName: agent, dir, by, ask }));
}

/** Reads the archive of the conversation `resident`, sealed on `machine`,
 *  as a holder of the machine asking as `by`: read from that machine as it
 *  is asked, kept nowhere. */
export function riskArchive(machine: MachineName, resident: string, by: HubAccount): Promise<ArchiveRead> {
  return invoke("risk_archive", { machineName: machine, resident, by });
}

/** Turns the automatic pausing Claude's safety classifier sets off on the
 *  login `dir` of `agent` on `machine`, or on again, as a holder of the
 *  machine asking as `by`. */
export function riskAuto(machine: MachineName, agent: string, dir: string, by: HubAccount, off: boolean): Promise<PauseState[]> {
  return invoke("risk_auto", { machineName: machine, agentName: agent, dir, by, off });
}

/** Reads the pauses Claude's safety classifier set on the login `dir` of
 *  `agent` on `machine`, the newest first, each with the conversations
 *  sealed in it: as a holder of the machine asking as `by`, read from that
 *  machine as it is asked. */
export function riskEvents(machine: MachineName, agent: string, dir: string, by: HubAccount): Promise<PauseEvent[]> {
  return invoke("risk_events", { machineName: machine, agentName: agent, dir, by });
}

/** Resets what everyone has used of this week of a login to `toTenths` of
 *  the week's figure, in tenths of a percent; with none, takes the reset
 *  `id` back. A reset given twice under one id is made once. */
export function resetAgentUsage(machine: MachineName, agent: string, dir: string, id: string, toTenths: number | null, weekEnd: string | null, holder: string | null): Promise<MachineLogins> {
  return invoke("reset_agent_usage", { machineName: machine, agentName: agent, dir, id, toTenths, weekEnd, holder });
}

/** Changes the models a Claude Code login offers, for everyone who uses it. */
export function changeAgentModels(machine: MachineName, agent: string, dir: string, change: ModelChange): Promise<MachineLogins> {
  return invoke("change_agent_models", { machineName: machine, agentName: agent, dir, change });
}

/** Sets compacting conversations idle a while in a login, for the account
 *  asking alone. */
export function setIdleCompaction(machine: MachineName, agent: string, dir: string, setting: IdleCompaction): Promise<MachineLogins> {
  return invoke("set_idle_compaction", { machineName: machine, agentName: agent, dir, setting });
}

/** What a login on a machine was used for, as this device's accounts may
 *  see it; `lean`, only what the usage pages draw, which a node of a release
 *  before answers whole. */
export function agentUsage(machine: MachineName, agent: string, dir: string, lean = false, history?: string): Promise<UsageReport> {
  return timed("agent_usage", () => invoke("agent_usage", { machineName: machine, agentName: agent, dir, lean, history }));
}

/** Request records, already filtered and redacted by the login's machine. */
export function agentCalls(machine: MachineName, agent: string, dir: string, query: UsageCallsQuery = {}): Promise<UsageCallsPage> {
  return timed("agent_calls", () => invoke("agent_calls", { machineName: machine, agentName: agent, dir, query }));
}

export function agentCallsCsv(machine: MachineName, agent: string, dir: string, query: UsageCallsQuery): Promise<CallsCsvPart> {
  return invoke("agent_calls_csv", { machineName: machine, agentName: agent, dir, query });
}

/** Residents or jobs in detail, from every machine that has them. */

export function look(ids: string[]): Promise<LookedUp[]> {
  return invoke("look", { ids });
}

/** What a version of a project's record says, before the World stamps it;
 *  what is left out stays as it was. */
export interface RecordFields {
  base?: number;
  name?: string | null;
  what?: string | null;
  description?: string | null;
  machines?: MachineName[] | null;
  places?: { what: string; machine: MachineName; path: string }[] | null;
  canon?: { machine: MachineName; path: string } | null;
}

export interface TownRecord {
  town: string;
  record: ProjectRecord;
  opened: Stamp;
}

/** Opens a project in `account` of the hub named `hub`, or in the one
 *  account this computer is in. */
export function projectNew(name: string, fields: RecordFields, account: string | null = null, hub: string | null = null): Promise<TownRecord> {
  return invoke("project_new", { name, fields, accountName: account, hubName: hub });
}

export function projectEdit(name: string, fields: RecordFields): Promise<TownRecord> {
  return invoke("project_edit", { name, fields });
}

/** A login, and on a computer what came of keeping it connected. */
export interface LoggedIn {
  hub: string;
  name: MachineName;
  account: string;
  kept?: KeptNow | null;
  /** Why keeping the node running from boot failed, the computer being in
   *  all the same. */
  unkept?: string | null;
}

/** Logs in to `account` at the hub written `hub` (host:port) with its
 *  password; a computer registers as one of the account's machines when
 *  `register`. */
export function login(hub: string, account: string, password: string, register: boolean, name: string | null): Promise<LoggedIn> {
  return invoke("login", { hub, accountName: account, password, register, name });
}

/** What is wrong with a machine or server name as typed, by the World's
 *  one rule (`fastctx_types::NameProblem`). */
export type NameProblem =
  | { problem: "empty" }
  | { problem: "too_long" }
  | { problem: "space" }
  | { problem: "not_allowed"; character: string }
  | { problem: "bad_start"; character: string }
  | { problem: "ends_with_hyphen" }
  | { problem: "mixed_scripts"; first: string; second: string }
  | { problem: "reserved" };

/** What is wrong with `text` as the name of a machine or of a server;
 *  null when nothing is. */
export function nameProblem(kind: "machine" | "hub", text: string): Promise<NameProblem | null> {
  return invoke("name_problem", { kind, text });
}

/** What a code lets this computer into, asked of its server before it is
 *  used; null from a server that says nothing of one before. */
export function peekToken(token: string): Promise<TokenPeek | null> {
  return invoke("peek_token", { token });
}

/** Logs in with a one-time token another device made. */
export function loginToken(token: string, name: string | null): Promise<LoggedIn> {
  return invoke("login_token", { token, name });
}

/** Opens an account on a hub that lets anyone, and logs in to it. */
export function openAccount(hub: string, account: string, password: string, register: boolean, name: string | null): Promise<LoggedIn> {
  return invoke("open_account", { hub, accountName: account, password, register, name });
}

/** How `machine` is doing, or this computer with none; its lines' history
 *  only after `after`, when given (`fastctx_types::stats`). */
export function machineStats(machine: MachineName | null, after: string | null = null, seen: StatsSeen | null = null): Promise<MachineStats> {
  return invoke("machine_stats", { machineName: machine, after, seen });
}

/** What `machine`, or this computer with none, keeps free in memory for its
 *  agents; sets it first when `bytes` is given. */
export function machineMemoryRoom(machine: MachineName | null, bytes: number | null = null): Promise<number> {
  return invoke("machine_memory_room", { machineName: machine, bytes });
}

/** Renames this computer `name`: on no hub, here alone; on hubs, through
 *  the one it is registered on, which the others follow. */
export function renameHere(name: string): Promise<void> {
  return invoke("rename_here", { name });
}

/** The HTTP proxy this computer reaches its hubs through: read it, or with
 *  `change`, set it, none clearing it. */
export function hubProxy(url: string | null, change: boolean): Promise<string | null> {
  return invoke("hub_proxy", { url, change });
}

/** This computer's addresses another might reach it at. */
export function hereAddresses(): Promise<{ interface: string; address: string; physical: boolean }[]> {
  return invoke("here_addresses");
}

/** Makes this computer the hub of a new World, runs it as a service and
 *  logs in to it as its super administrator. */
export function createWorld(name: string, admin: string, password: string, reach: string[], register: boolean, machine: string | null): Promise<LoggedIn> {
  return invoke("create_world", { name, admin, password, public: reach, register, machine });
}

export function accounts(): Promise<AccountsReply> {
  return invoke("accounts");
}

/** The networks said dissolved were seen: they are said no more. */
export function seenDissolved(): Promise<void> {
  return invoke("seen_dissolved");
}

/** Newest first; pass next_before to read the next page. */
export function machineLog(hub: string, account: string, before: number | null = null): Promise<import("./machine-log").MachineLogPage> {
  return invoke("machine_log", { hubName: hub, accountName: account, before });
}

/** Makes `change` as `account` at the hub named `hub`; resolves to a token
 *  when it made one. */
export function accountChange(hub: string | null, account: string, change: AccountChange): Promise<string | null> {
  return timed(change.change === "assist" ? "assist" : "account_change", () => invoke("account_change", { hubName: hub, accountName: account, change }));
}

/** The line that installs fastctx on Linux servers and registers each as a
 *  machine of `account`, valid until `expires`: for `uses` of them, one when
 *  null, any number at zero; its code called `label`. */
export function serverCommand(hub: string | null, account: string, name: string | null, expires: string, managed = false, uses: number | null = null, label: string | null = null, windows = false, mac = false): Promise<string> {
  return invoke("server_command", { hubName: hub, accountName: account, name, expires, managed, uses, label, windows, mac });
}

/** Where this computer stands with the World (`src-tauri/src/setup.rs`). */
export interface Setup {
  installed: string | null;
  carried: string | null;
  same: boolean;
  service: boolean;
  codex: "absent" | "out" | "in" | "old";
  claude: "absent" | "out" | "in" | "old";
  /** What was done with what an old fastctx left here. */
  legacy: Legacy | null;
}

export type Legacy =
  | { kind: "done"; record: string; archives: string[]; archived: number; tidied: number; waiting: number }
  | { kind: "unreadable"; why: string };

export type KeptNow =
  | { kind: "already" }
  | { kind: "installed" }
  | { kind: "declined" }
  | { kind: "unsupported" }
  | { kind: "command"; command: string }
  | { kind: "removed" }
  | { kind: "not_kept" };

export function setupState(): Promise<Setup> {
  return invoke("setup_state");
}

export function placeFastctx(): Promise<string> {
  return invoke("place_fastctx");
}

/** Has a system service keep this computer's node, asking once for
 *  administrator rights. */
export function keepHere(): Promise<KeptNow> {
  return invoke("keep_here");
}

/** Removes the service that keeps this computer's node. */
export function releaseHere(): Promise<KeptNow> {
  return invoke("release_here");
}

/** One thing removing fastctx from this computer takes away, or leaves,
 *  as `fastctx remove plan` lists it. `kind` names what it is, for the page
 *  to say in its own words; `what` is the kernel's words for a kind the
 *  page does not know; `where` is a path, a service's or a hub's name. */
export interface RemovalItem {
  id: string;
  kind: string;
  what: string;
  where: string | null;
  /** Taking it away needs administrator rights. */
  admin: boolean;
}

export interface RemovalPlan {
  everything: boolean;
  steps: RemovalItem[];
  /** What stays when the data is kept. */
  keeps: RemovalItem[];
  /** The World this computer is the hub of, if it is one. */
  hub: { name: string; dir: string } | null;
  /** Another fastctx on the PATH that is not the World's, such as one npm
   *  installed; it is not taken away. */
  other: { path: string; version: string | null } | null;
  /** The network this computer is a managed machine on, and its owner, while
   *  the owner keeps it: only an administrator of this computer removes
   *  Fastctx then. */
  managed?: { hub: string; owner: string };
}

/** What came of one step, and at the end what is left and why. */
export type RemovalEvent =
  | { step: string; result: "done" | "failed" | "skipped"; why: string | null }
  | { left: { kind: string; what: string; where: string | null; why: string }[] };

export function removalPlan(everything: boolean): Promise<RemovalPlan> {
  return invoke("removal_plan", { everything });
}

/** Removes fastctx from this computer, telling each step as it is done;
 *  the rights it needs are asked for once. */
export function removeHere(reviewed: RemovalPlan, onEvent: (event: RemovalEvent) => void): Promise<{ ready: boolean; error: string | null }> {
  const events = new Channel<RemovalEvent>();
  events.onmessage = (event) => {
    try {
      onEvent(event);
    } catch (error) {
      console.error("a step of the removal could not be shown", event, error);
    }
  };
  return invoke("removal_run", { reviewed, events });
}

/** Closes World and has its own uninstaller take it, and with everything
 *  its data, off this computer. */
export function removeApp(everything: boolean): Promise<void> {
  return invoke("removal_finish", { everything });
}

/** Opens a resident on this computer in its own official interface, in a
 *  terminal window of its own; resolves when that attach ends. */
export function attachHere(resident: string): Promise<void> {
  return invoke("attach_here", { residentId: resident });
}

export function applyHosts(codex: boolean, claude: boolean, raise: boolean, into: boolean, home: string | null = null): Promise<string[]> {
  return invoke("apply_hosts", { codex, claude, raise, into, home });
}

/** Does something to a resident's conversation, besides speaking into it. */
export function control(who: Address, what: Control): Promise<Controlled> {
  return timed("control", () => invoke("control", { residentId: who.resident, machineName: who.machine, control: what }));
}

/** What a resident's conversation offers now. */
export function offers(who: Address): Promise<Offers> {
  return invoke("offers", { residentId: who.resident, machineName: who.machine });
}

/** The host's original record of one item; null when it no longer exists. */
export function itemDetail(address: Address, turn: string | null, item: string): Promise<unknown | null> {
  return invoke("item_detail", { address, turn, item });
}

/** One of the host's own agents' own record, as its host keeps it, read
 *  from the machine the conversation that started it lives on. */
export function agentActivity(address: Address, agent: string, window?: AgentWindow): Promise<AgentActivity> {
  return invoke("agent_activity", { address, agent, window: window ?? { direction: "latest" } });
}

/** Whether this interface runs in the Android shell, which reads QR codes
 *  with the camera. */
export const canScan = (): boolean => inShell() && /Android/i.test(navigator.userAgent);

/** Reads a login token's QR code with the phone's camera; null when the
 *  person turned back. */
export async function scanToken(): Promise<string | null> {
  const read = await invoke<{ kind: "scanned"; code: string } | { kind: "cancelled" }>("plugin:android-world|scan");
  return read.kind === "scanned" ? read.code : null;
}

/** Stops a job the user chose on the machine it runs on; the agent that
 *  started it is told the user stopped it. */
export function stopJob(job: string, machine: string | null): Promise<void> {
  return invoke("stop_job", { job, machineName: machine });
}

/** How many days this computer keeps a command's output once its end was
 *  delivered (`src-tauri/src/retention.rs`); none before its node first
 *  ran. */
export function retentionRead(): Promise<number | null> {
  return invoke("retention_read");
}

export function retentionWrite(days: number): Promise<void> {
  return invoke("retention_write", { days });
}

/** Making a World on a server over SSH (`src-tauri/src/remote_world.rs`). */
export function remoteProbe(host: string, port: number): Promise<RemoteKey> {
  return invoke("remote_probe", { host, port });
}

/** Has the Fastctx of a server signed in to over SSH move one of its
 *  logins' directories to another disk, or finish or look at a move: what
 *  it writes told as it comes. */
export function remoteMoveLogin(server: RemoteServer, machine: string, hub: string, ask: MoveAsk, told: (piece: string) => void): Promise<Moved> {
  const channel = new Channel<string>();
  channel.onmessage = told;
  return invoke("remote_move_login", { server, machine, hub, ask, told: channel });
}

/** Signs in to the server whose key was confirmed and looks at it: the
 *  name it would take, the ports taken, a World's hub kept there. */
export function remoteLook(server: RemoteServer): Promise<Looked> {
  return invoke("remote_look", { server });
}

/** Takes the World a server keeps off it, as for a hub made and not wanted. */
export function remoteWithdraw(server: RemoteServer, step: (step: RemoteStep) => void): Promise<void> {
  const steps = new Channel<RemoteStep>();
  steps.onmessage = step;
  return invoke("remote_withdraw", { server, steps });
}

export function remoteHub(request: RemoteHub, step: (step: RemoteStep) => void): Promise<{ session: number; address: string; machine: string }> {
  const steps = new Channel<RemoteStep>();
  steps.onmessage = step;
  return invoke("remote_hub", { request, steps });
}

export function remoteOpen(server: RemoteServer, step: (step: RemoteStep) => void): Promise<{ session: number; machine: string }> {
  const steps = new Channel<RemoteStep>();
  steps.onmessage = step;
  return invoke("remote_open", { server, steps });
}

export function remoteJoin(session: number, token: string, step: (step: RemoteStep) => void, keepOpen = false, proxy: string | null = null): Promise<void> {
  const steps = new Channel<RemoteStep>();
  steps.onmessage = step;
  return invoke("remote_join", { session, token, keepOpen, proxy, steps });
}

/** Installs the service of the hub moving to the server the session is open to. */
export function remoteArrive(session: number, step: (step: "arrive") => void): Promise<void> {
  const steps = new Channel<"arrive">();
  steps.onmessage = step;
  return invoke("remote_arrive", { session, steps });
}

/** `request` of a move of the hub named `hub`, as `account`, its super administrator. */
export function hubMove(hub: string | null, account: string, request: HubMoveRequest): Promise<HubMoveReply> {
  return invoke("hub_move", { hubName: hub, accountName: account, request });
}

/** Installs the service of the hub moving to this computer, asking for administrator rights here. */
export function arriveHub(): Promise<void> {
  return invoke("arrive_hub");
}

export function remoteClose(session: number): Promise<void> {
  return invoke("remote_close", { session });
}

export function conversationSearch(id: number, request: import("../conversation/timeline-find").SearchRequest): Promise<import("../conversation/timeline-find").SearchReply> {
  return invoke("conversation_search", { id, request });
}
