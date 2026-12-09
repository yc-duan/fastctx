// The interface's entry: the frame with its sidebar, and the place the
// address names in it (`app/places.ts`). Inside the shell it reads the
// World on this machine; in a plain browser a specimen stands in, and
// `?s=home|claude|codex|project|journal|machines|settings|new`,
// `?theme=…`, `?lang=en` and `?live` pick what to look at.

import { projectWho, mergeFormer } from "./project/who";
import { followFormer } from "./project/former";
import { localHome } from "./sentinel/local";
import { BOOK, configureTopics, followState, mapTopic, SENTINELS } from "./world/topics";
import { followAll, followMachine, followNumbers, numbersOf } from "./app/numbers";
import { followSwitches, grabSwitches } from "./app/segment-slide";
import { followTabs } from "./app/arrive";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import type { Attachment, FilePlace, UploadTarget } from "./world/attachments";
import type { AssistantFiles } from "./conversation/node-tray";
import { standsUnder } from "./conversation/landing";
import "katex/dist/katex.min.css";
import "./design/fonts.css";
import "./design/tokens.css";
import "./design/breath.css";
import "./design/arrive.css";
import "./design/base.css";
import "./design/highlight.css";
import "./conversation/conversation.css";
import "./conversation/text-attachment.css";
import "./conversation/turns.css";
import "./conversation/model-panel.css";
import "./conversation/agents.css";
import "./longview/longview.css";
import "./app/shell.css";
import "./app/press.css";
import "./app/sheet.css";
import "./app/updates.css";
import "./app/versions.css";
import "./app/pages.css";
import "./design/head-switch.css";
import "./app/accounts.css";
import "./app/me.css";
import "./app/when.css";
import "./app/assist.css";
import "./app/login-models.css";
import "./app/machines.css";
import "./app/machine-framed.css";
import "./app/machine-list.css";
import "./app/machine-spot.css";
import "./app/machine-find.css";
import "./app/update-view.css";
import "./app/trouble-view.css";
import "./app/rollout.css";
import "./app/machine-page.css";
import "./app/machine-manage.css";
import "./app/agents.css";
import "./app/features.css";
import "./app/collab.css";
import "./app/removal.css";
import "./app/managed.css";
import "./app/progress-steps.css";
import "./app/data-page.css";
import "./app/waiting.css";
import "./app.css";
import "./app/risk.css";
import "./conversation/talk-usage.css";
import "./conversation/context-sheet.css";
import "./home/home.css";
import "./home/front.css";
import "./project/project.css";

import { ProjectActs, enProjectActs, zhProjectActs } from "./app/project-acts";
import { enMe, zhMe } from "./app/me-words";
import { enPeople, zhPeople } from "./app/people-words";
import { LoginPage } from "./app/login";
import { enUsage, zhUsage } from "./app/usage/words";
import "./app/usage/usage.css";
import "./app/sync.css";
import "./app/usage/resets.css";
import "./app/usage/calls.css";
import { keepLoginsFor, keptRecord } from "./app/usage/kept";
import { specimenUsage } from "./specimen/usage";
import { specimenCalls } from "./specimen/calls";
import { enAgentLogins, zhAgentLogins } from "./app/agent-logins-words";
import { AgentsOverview } from "./app/agents-overview";
import { AgentsPage } from "./ledger/page";
import "./ledger/ledger.css";
import { enAgentsOverview, zhAgentsOverview } from "./app/agents-overview-words";
import { enProfile, zhProfile } from "./app/profile-words";
import { isHost, keepSection, sectionOf } from "./app/agent-sections";
import { PromptPage } from "./app/prompt-page";
import { HostPrefs } from "./app/host-prefs";
import { ModelPrefsPage, settingsHead, settingsTabOf } from "./app/talk-settings";
import { enTalkSettings, zhTalkSettings } from "./app/talk-settings-words";
import "./app/talk-settings.css";
import { SubagentsPage } from "./app/subagents-page";
import { SkillsPage } from "./app/skills-page";
import { skillCalls } from "./world/skills";
import { specimenSkills } from "./specimen/skills";
import { profileSubagents } from "./world/subagents";
import { specimenSubagents } from "./specimen/subagents";
import { ProfileDefaults } from "./app/profile-defaults";
import { McpPage } from "./app/mcp-page";
import type { ProfileCalls } from "./app/profile-account";
import "./app/profile.css";
import "./app/host-prefs.css";
import "./app/subagents.css";
import "./app/skills.css";
import "./app/skill-folder.css";
import { mcp as mcpCall, readProfile, writeProfile } from "./world/profile";
import { specimenProfileCalls } from "./specimen/profile";
import { ServerLists } from "./app/mcp-switches";
import { enAgentChange, zhAgentChange } from "./app/agent-change";
import "./app/agent-logins.css";
import "./app/disclose.css";
import { specimenChange as specimenLoginChange, specimenChangeModels, specimenFolder, specimenLogins, specimenPreview, specimenScan, specimenSetIdleCompaction, specimenSetTitle, specimenTakeUp } from "./specimen/logins";
import { TalksPage, enTalks, zhTalks } from "./app/talks";
import { FeaturesPage } from "./app/features";
import { workbenchShown } from "./app/workbench-shown";
import { ActivityPage } from "./activity/page";
import { enActivity, zhActivity } from "./activity/words";
import { bookChanges, type RowsOf } from "./files/book";
import type { FileChange } from "./files/model";
import type { FilesPage } from "./files/page";
import type { ViewSeams } from "./files/view";
import type { SideSeams } from "./side/seams";
import { enFiles, zhFiles } from "./files/words";
import { specimenFileLines, specimenFilePicture, specimenList, specimenPlaces, specimenRows } from "./specimen/files-world";
import { specimenBook, specimenBookMachines } from "./specimen/activity";
import { bringIn, readBook } from "./world/book";
import { setLanguage } from "./world/features";
import { type Asked, untilAnswered, whyOf } from "./world/again";
import { enFeatures, zhFeatures } from "./app/features-words";
import { enHomes, zhHomes } from "./app/agent-homes";
import { Tokens, type CodeAsked } from "./app/tokens";
import { keepLanguage } from "./language";
import { codeName, codesOf, enCodes, zhCodes } from "./app/code-rows";
import { ManagedPage, managedOf } from "./app/managed-page";
import { enManaged, zhManaged } from "./app/managed-words";
import { RemovalSheet } from "./app/removal-sheet";
import { noticeDissolved } from "./app/dissolved-notice";
import { NewTalk } from "./app/new-talk";
import { enModelPanel, zhModelPanel } from "./conversation/model-panel";
import "./app/new-talk.css";
import "./app/talk-menu.css";
import "./app/focus-panel.css";
import "./app/project-form.css";
import "./app/folder-picker.css";
import "./app/fingers.css";
import { Palette, type PaletteItem } from "./app/palette";
import { ProjectForm } from "./app/project-form";
import { fileLink, link, placeOf, talkLink, type Place } from "./app/places";
import { enMachinePage, zhMachinePage } from "./app/machine-page-words";
import { enManage, zhManage } from "./app/machine-manage-words";
import { enLoginMove, zhLoginMove } from "./app/login-move-words";
import type { MachineName } from "./world/events";
import { enBatch, zhBatch } from "./app/machine-batch-words";
import { enTroubles, zhTroubles } from "./app/trouble-words";
import { enNameSaid, zhNameSaid } from "./app/name-words";
import { specimenStats } from "./specimen/stats";
import { specimenDoctor } from "./specimen/doctor";
import { specimenSync } from "./specimen/sync";
import { SyncPage } from "./app/sync-page";
import { enSync, zhSync } from "./app/sync-words";
import { syncStatus } from "./world/sync";
import { doctorReadings } from "./world/doctor";
import { SettingsPage } from "./app/settings";
import { DataPage, enData, totalOf, zhData } from "./app/data-page";
import { data } from "./world/data";
import { conversationCheckKeep, keptForget, keptUsage, keptClear, seenDissolved, unwatch } from "./world/bridge";
import { Tape } from "./conversation/tape";
import { SelfChecks } from "./conversation/self-check";
import { PREVIEW } from "./app/preview";
import { accountFeatures, featureAccount } from "./app/account-features";
import { historyForProject, historyForTalk } from "./app/history-offered";
import { talksOf } from "./app/talk-row";
import { ProjectsPage, enProjects, zhProjects } from "./app/projects-page";
import "./app/projects.css";
import { specimenCache, specimenData } from "./specimen/data";
import { specimenCopies } from "./specimen/copies";
import { specimenLoginMove } from "./specimen/login-move";
import { ReaderPage } from "./app/reader";
import { Shell, pageHead, type Page } from "./app/shell";
import { deferredPage } from "./app/deferred-page";
import { effect, signal } from "./app/signals";
import { addressOf, assistedBy, bareName, createStore, forgetAnswered, isDeparted, isUnreached, jobsOf, lookRevision, machineReach, letGo, residentAt, residentsOf, sameAddress, unreachedOf } from "./app/store";
import { TalkActs } from "./app/talk-acts";
import { TalkMenu } from "./app/talk-menu";
import { enTalkMenu, zhTalkMenu } from "./app/talk-menu-words";
import { colleaguesAsked } from "./app/forget-colleagues";
import { TalkToast } from "./app/talk-toast";
import type { Controlled, PendingControl } from "./world/control";
import type { JsonValue } from "./world/wire";
import { escape as escapeText } from "./conversation/prose";
import { glyph } from "./conversation/glyphs";
import {
  enComposer,
  enConsent,
  enPresence,
  enFocus,
  enNewTalk,
  enPalette,
  enProjectForm,
  enSettings,
  enShell,
  zhComposer,
  zhConsent,
  zhPresence,
  zhFocus,
  zhNewTalk,
  zhPalette,
  zhProjectForm,
  zhSettings,
  zhShell,
  readerWords } from "./app/words";
import { enRemoval, zhRemoval } from "./app/removal-words";
import { enRisk, zhRisk } from "./app/risk-words";
import { specimenArchive } from "./specimen/archive";
import { ArchiveSheet } from "./app/archive-sheet";
import type { Subject } from "./world/risk";
import { ME as LEDGER_ME } from "./ledger/data";
import { holderLoginOf } from "./app/machine-logins";
import { enAccess, enLogin, enMachines, enToken, zhAccess, zhLogin, zhMachines, zhToken } from "./app/account-words";
import { LASTING, loginsOf, type AccountChange, type Login, type TokenSeen, type TokenWay } from "./world/accounts";
import { assistantOf, assistantsOf, fileHome, groupsOf, inNoNetwork, loginKey, loginLabel, machineNamed, machinesOf, residentIn } from "./app/reach";
import { folders as foldersOf, type Folders } from "./world/focus";
import { ComposerSession } from "./conversation/composer";
import { allowPrivacy, attachmentThumbnail, exportText, fetchAttachment, fetchFile, openLocal, reveal, saveAs, thumbnail, thumbnailUrl, type Saved, type Thumbnail } from "./world/files";
import { askProgram } from "./app/program-sheet";
import { enProgram, zhProgram } from "./app/program-words";
import { specimenComposer, type SpecimenComposer } from "./specimen/composer";
import { ClaudeConsent } from "./app/claude-consent";
import { Conversation } from "./conversation/conversation";
import { LocalTranscript } from "./specimen/transcript";
import { LocalTimeline, timelineLines } from "./specimen/timeline";
import { ConversationPage, type Sent, type Someone } from "./conversation/page";
import { gone } from "./conversation/view";
import { KeptPages } from "./conversation/kept";
import { Desk, type DeskTalk } from "./desk/desk";
import { enDesk, zhDesk } from "./desk/words";
import type { Seed } from "./conversation/starting";
import { watched } from "./conversation/source";
import { redrawDiagrams } from "./conversation/diagrams";
import { HomePage } from "./home/page";
import type { Away, WorldState } from "./home/model";
import { happeningsOf } from "./home/since";
import type { SinceEvent } from "./world/since";
import { enHome, zhHome } from "./home/words";
import { installHints } from "./app/hint";
import { installSheetDrag } from "./app/sheet-drag";
import { installPresses } from "./app/press";
import { installPointerHints } from "./app/pointer-hint";
import { installPens } from "./pen/filters";
import { installRules } from "./pen/rules";
import { HistoryPage } from "./project/history-page";
import { enHistory, zhHistory } from "./project/history-words";
import { history as historySeam, type HistoryAuthor, type HistoryCatalog, type HistoryScope } from "./world/history";
import { specimenHistory, specimenHistoryDocument } from "./specimen/history";
import { sentinelList, sentinelListAll, sentinelOverview, sentinelRecord, sentinelStop, sentinels as liveSentinels, type SentinelSummary } from "./world/sentinels";
import { planRead } from "./world/plan";
import { specimenHubPlans, specimenHubSenses } from "./specimen/hub";
import type { Job as PanelJob } from "./conversation/jobs-panel";
import { specimenSentinels } from "./specimen/sentinels";
import { specimenWatcherRecord, specimenWatchers, specimenWatchersOverview } from "./specimen/watchers";
import { enSentinel, zhSentinel } from "./sentinel/words";
import { HistoryForm } from "./project/history-form";
import { ProjectPage } from "./project/page";
import { enProject, zhProject } from "./project/words";
import { specimenMap } from "./specimen/project";
import { markdownFileName, markdownOf } from "./conversation/export";
import { specimens, type Specimen } from "./specimen/sessions";
import { answering, playLater, playTimed, streamSpecimen } from "./specimen/streams";
import { agentsSpecimen, specimenAgentRecord } from "./specimen/agents";
import { specimenAgents, specimenAsManaged, specimenAsShared, specimenAsVisitor, specimenChange, specimenNow, specimenRenameHere } from "./specimen/world";
import { specimenHubMove } from "./specimen/hub-move";
import { specimenRemote } from "./specimen/remote";
import { specimenNameProblem } from "./specimen/names";
import { specimenMachineLog } from "./specimen/machine-log";
import type { RemoteSeams } from "./app/remote-world";
import { specimenClaudeOffers, specimenComputer, specimenFiles, specimenOffers, specimenOutput, specimenPeek, specimenCopy, specimenPhone, specimenPicture, specimenRead, specimenUpload } from "./specimen/seams";
import { RemoteLines } from "./world/remote-lines";
import { specimenLines } from "./specimen/run-facts";
import { applyTheme, chooseTheme, themes } from "./theme";
import { Confirm } from "./app/confirm";
import { showPathNotice } from "./app/path-notice";
import { forgetConversation, manage as manageResident, type Forgetting, type Managed, type Management } from "./world/management";
import { FileSearch } from "./world/file-search";
import { configurePhone, onPhone, phoneSeam, routeActivations, tellPhoneViewing } from "./app/phone";
import { copySeam } from "./app/phone-copy";
import { renewalState, renewHere, type VersionMismatch } from "./world/renewal";
import type { Address, SessionEvent } from "./world/events";
import { IDLE_DEFAULT, type IdleCompaction, type MachineLogins, type WorldLogins } from "./world/logins";
import { ownerResident, type ResidentNow, type WorldWho } from "./world/world";
import { agentName, titleOf } from "./world/names";
import { liveSide, specimenSide } from "./side/live";
import { forgetCollaborations } from "./side/collaboration-follow";
import { whereOf } from "./side/where-live";
import { enSide, zhSide } from "./side/words";
import { enPlan, zhPlan } from "./plan/words";
import { samples as planSamples } from "./plan/specimen-samples";
import { MachineMap, MAP_ORDER, type MachineMapScene } from "./app/machine-map";
import { mapOf } from "./app/map-of";
import {
  addAgentLogin,
  agentFolder,
  agentCalls,
  agentLogins,
  agentUsage,
  changeAgentLogin,
  pickFolder,
  previewAgentChange,
  readAgentLimits,
  signInAgentLogin,
  setAgentTitle,
  setAgentWeek,
  resetAgentUsage,
  changeAgentModels,
  setIdleCompaction,
  scanAgents,
  control,
  offers,
  placeFastctx,
  setupState,
  onComputer,
  connectionState,
  canScan,
  scanToken,
  readText,
  uploadBytes,
  uploadPath,
  readBytes,
  keepHere,
  removalPlan,
  removeHere,
  removeApp,
  remoteClose,
  remoteHub,
  arriveHub,
  hubMove,
  remoteArrive,
  remoteJoin,
  hubProxy,
  remoteLook,
  remoteOpen,
  remoteProbe,
  remoteMoveLogin,
  remoteWithdraw,
  projectEdit,
  projectNew,
  agents,
  attachHere,
  claudeConsent,
  open as openAgent,
  openOutside,
  since,
  projectMap,
  projectFormer,
  stop,
  stopJob,
  talk,
  retryNow,
  type WorldNow,
  login,
  loginToken,
  peekToken,
  nameProblem,
  openAccount,
  createWorld,
  hereAddresses,
  accountChange,
  serverCommand,
  machineLog,
  machineStats,
  machineMemoryRoom,
  machineCopies,
  conversationRetention,
  renameHere,
  agentActivity,
  riskArchive,
  riskEvents,
  riskAuto,
  riskPause,
} from "./world/bridge";
import { en, zh } from "./words";
import { updates as updateSeam } from "./world/updates";
import { Updates } from "./app/updates";
import { UpdateCard } from "./app/update-card";
import { VersionWindow, type RolloutPurpose } from "./app/version-window";
import { showAttachedWith } from "./conversation/attached-pictures";
import { viewPictures } from "./conversation/pictures";
import { enUpdate, zhUpdate } from "./app/update-words";
import { specimenUpdates } from "./specimen/updates";
import { specimenUpdateView } from "./specimen/update-view";
import { networkUpdates } from "./world/update-view";
import { enUpdateView, zhUpdateView } from "./app/update-view-words";
import { getVersion } from "@tauri-apps/api/app";
import { desktopAvailable } from "./world/desktop";
import { notifying, startPresence } from "./app/presence";
import { installAccess } from "./app/access";
import { installBack, setPageBack } from "./app/back";
import { installFrame, previewSystem } from "./app/frame";
import { nameCodeCopy } from "./conversation/prose";
import { agentKind } from "./app/model-memory";
import type { AgentModel } from "./world/agents";

const params = new URLSearchParams(location.search);
const language: "zh" | "en" = (() => {
  const asked = params.get("lang");
  if (asked === "en" || asked === "zh") return asked;
  try {
    return localStorage.getItem("lang") === "en" ? "en" : "zh";
  } catch {
    return "zh";
  }
})();
const english = language === "en";

/** Opens a file on this device; a program only once the user chose to run
 *  it, or shows it in its folder instead (`app/program-sheet.ts`). */
async function openFile(path: string): Promise<void> {
  const opened = await openLocal(path);
  if (opened.kind === "program") {
    askProgram(english ? enProgram : zhProgram, path, { show: reveal, run: (program) => openLocal(program, true).then(() => {}) });
  }
}
const words = english ? en : zh;
const homeWords = english ? enHome : zhHome;
const agentHomeWords = english ? enHomes : zhHomes;
const projectWords = english ? enProject : zhProject;
const sideWords = english ? enSide : zhSide;
const planWords = english ? enPlan : zhPlan;
/** What closes a notice or a page's dialog. */
const closeWord = english ? "Close" : "关闭";
const presenceWords = english ? enPresence : zhPresence;
const shellWords = english ? enShell : zhShell;
document.documentElement.lang = english ? "en" : "zh-CN";

const specimen = import.meta.env.DEV ? specimenNow(params.get("accounts") === "2") : null;
if (specimen) {
  // `?managed`: this computer as a managed machine; `?managed=removed`, one
  // its owner took off the network.
  if (params.has("managed")) specimen.world = specimenAsManaged(specimen.world, params.get("managed") === "removed");
  // `?shared`: bo's gpu shared whole with this computer's account and ada's.
  if (params.has("shared")) specimen.world = specimenAsShared(specimen.world);
  // `?visitor`: this computer's account a visitor asked to become a member.
  if (params.has("visitor")) specimen.world = specimenAsVisitor(specimen.world);
  // `?accounts=0`: a computer in no World yet, as on its first open.
  if (params.get("accounts") === "0") {
    specimen.world.accounts.hubs = [];
    specimen.world.nodes.hubs = [];
  }
  // `?dissolved`: a network this computer was on, dissolved by its
  // administrator while it was away, said once.
  if (params.has("dissolved")) specimen.world.accounts.dissolved = [{ hub: "lab", at: new Date().toISOString() }];
  // `?quiet`: a quiet morning, nothing waiting, nothing come back, nobody at
  // work.
  if (params.has("quiet")) {
    for (const machine of specimen.world.who.machines) {
      if (machine.kind !== "answered") continue;
      machine.reply.residents = machine.reply.residents.map((r) => (r.now ? { ...r, now: { ...r.now, activity: "idle", waiting_for_user: false, turn: null } } : r));
      machine.reply.residents.forEach((r) => {
        if (r.now) delete r.now.asked;
      });
      machine.reply.jobs = [];
      delete machine.reply.busy;
    }
    if (specimen.away) specimen.away.happenings = [];
  }
}
const store = createStore(import.meta.env.DEV ? () => ({ world: specimen!.world, now: specimen!.now }) : undefined);
const live = !import.meta.env.DEV || store.live;
/** What a specimen machine answers of its copies and of moving its login
 *  directories, kept while the page is open. */
let specimenCopiesAsk: ReturnType<typeof specimenCopies> | undefined;
let specimenMoves: ReturnType<typeof specimenLoginMove> | undefined;
configureTopics(live);
keepLoginsFor(() => store.world.peek()?.accounts);
// `?slowlogins=<ms>`: a machine's logins come from a node that takes that
// long to answer.
const specimenLoginsRead = async (machine: Parameters<typeof specimenLogins>[0]) => {
  await new Promise((resolve) => setTimeout(resolve, Number(params.get("slowlogins") ?? 0)));
  return specimenLogins(machine, specimen!.now);
};
// `?departed=<machine>`: that machine leaves the network once it was read,
// as when an assistance ended; its conversations stay listed, read only.
const departing = !live ? params.get("departed") : null;
if (departing) {
  const world = specimen!.world;
  world.who.machines = world.who.machines.filter((machine) => (machine.kind === "answered" ? machine.reply.machine : machine.machine) !== departing);
  for (const hub of world.nodes.hubs) hub.machines = hub.machines.filter((machine) => machine.name !== departing);
  for (const hub of world.accounts.hubs) hub.members = hub.members.filter((member) => member.name !== departing);
  void store.refresh();
}
// A specimen in a development build lends its World and store to the page,
// so a probe can change the World and time what the interface does with it.
if (!live && import.meta.env.DEV) Object.assign(window, { __specimen: specimen, __store: store });
/** Whether this interface reaches the World as a device (a phone, or a
 *  computer started with --device): it joins as one and sets nothing up.
 *  A specimen shows one when asked. The shell's own answer follows. */
let asDevice = live ? !onComputer() : params.has("phone");

const head = (title: string, actions?: string) => pageHead(shellWords, title, actions, backName);
/** The account's own configuration, from the World or the specimen's
 *  memory, which lasts the visit. */
const profileWrites: ProfileCalls = live
  ? { read: readProfile, write: writeProfile, mcp: mcpCall }
  : specimenProfileCalls();
/** What the account's preferences name for a new conversation; whatever
 *  this device writes reaches it at once. */
const profileDefaults = new ProfileDefaults(profileWrites);
const profileCalls: ProfileCalls = {
  ...profileWrites,
  write: async (hub, account, profile) => {
    const version = await profileWrites.write(hub, account, profile);
    profileDefaults.saved(hub, account, { ...profile, version });
    return version;
  },
};
const serverLists = new ServerLists(profileCalls, store, english ? enProfile : zhProfile);
/** The account's skills: the World's, or the specimen's, of the size the
 *  address asks for (`?skills=none`, `many`), answered as a computer of the
 *  release before answers (`?skillsWay=old`) or shown as on a device that
 *  changes none of them (`?skillsWay=phone`), `?skillsSlow` times as slowly. */
const specimenSkillsNow = live
  ? null
  : specimenSkills(params.get("skills") === "none" ? "none" : params.get("skills") === "many" ? "many" : "few", params.get("skillsWay") === "old" ? "old" : params.get("skillsWay") === "phone" ? "phone" : null, Number(params.get("skillsSlow")) || 1);
/** The most of a found skill's file read for the page. */
const SKILL_READ_MOST = 1024 * 1024;
/** The account's Claude subagents: the World's, or the specimen's. */
const subagentCalls = live ? profileSubagents : specimenSubagents(params.get("subagents") === "older");

/** The models an agent's logins offer across the machines this computer
 *  reaches, each once, in the order the first machine to list it gave. */
async function agentModels(agent: "claude" | "codex"): Promise<AgentModel[]> {
  const world = await agentsOn(null);
  const seen = new Map<string, AgentModel>();
  for (const machine of world.machines) {
    if (machine.kind !== "answered") continue;
    for (const facts of machine.reply.agents) {
      if (agentKind(facts.agent) !== agent || facts.models.kind !== "known") continue;
      for (const model of facts.models.value) if (!seen.has(model.model)) seen.set(model.model, model);
    }
  }
  return [...seen.values()];
}

let place: Place = { kind: "home" };

/** The places that are the workbench's: in Connect they open the activity. */
const WORKBENCH_PLACES: Place["kind"][] = ["home", "new", "project", "projects", "talk", "talks", "archived", "history", "talk-history", "feature", "usage"];

/** The pages one comes into from another, which have a way back in their
 *  head (`world-gui.md`, 界面的结构); the sidebar's own pages have none. */
function inner(at: Place): boolean {
  // The parts of the conversations' settings are tabs of one row, gone
  // between on the row itself; a subagent's page is a step in from them.
  if (settingsTabOf(at) !== null && at.kind !== "subagents" && at.kind !== "prompt") return false;
  // An agent's own page is a step in from the agents' overview, which the
  // sidebar names; the agents themselves it does not.
  if (at.kind === "agents" && (at.section === "claude" || at.section === "codex")) return true;
  return ["feature", "data", "sync", "history", "talk-history", "file", "files", "login", "talks", "archived", "machine", "usage", "subagents", "prompt", "sentinel", "sentinels"].includes(at.kind);
}

/** Where a page's back goes when it was not come into from another page,
 *  as when the window opened on it. */
function parentOf(at: Place): Place {
  switch (at.kind) {
    case "agents":
      return { kind: "agents", machine: at.machine };
    case "usage":
      return { kind: "agents", machine: at.machine };
    case "subagents":
      return { kind: "agents", machine: null, section: "claude", tab: "prefs" };
    case "prompt":
      return { kind: "agents", machine: null, section: at.agent, tab: "prefs" };
    case "feature":
      return { kind: "features" };
    case "data":
      return { kind: "settings" };
    case "sync":
      return { kind: "account" };
    case "machine":
      return { kind: "machines" };
    case "files":
      return { kind: "activity" };
    case "history":
      return at.from ? { kind: "talk", address: at.from } : { kind: "project", town: at.town };
    case "talk-history":
      return { kind: "talk", address: at.address };
    case "archived":
      return { kind: "data" };
    case "sentinel":
      return { kind: "sentinels" };
    default:
      return { kind: "home" };
  }
}

/** A place's name where its page cannot be asked. */
function placeName(at: Place): string {
  switch (at.kind) {
    case "home":
      return workbenchShown.on.peek() ? shellWords.world : shellWords.activity;
    case "activity":
      return shellWords.activity;
    case "mode":
      return shellWords.agents;
    case "agents":
      return at.section === "claude" || at.section === "codex" ? (english ? enProfile : zhProfile).sections[at.section] : shellWords.agents;
    case "usage":
      return shellWords.agents;
    case "machines":
    case "machine":
      return shellWords.machines;
    case "projects":
      return shellWords.projects;
    case "features":
      return shellWords.features;
    case "settings":
      return shellWords.settings;
    case "account":
      return shellWords.account;
    case "sync":
      return (english ? enSync : zhSync).title;
    case "project": {
      const world = live ? store.world.peek() : specimen!.world;
      return world?.towns.find((one) => one.town === at.town)?.record.name ?? at.town;
    }
    case "talks":
      return at.town ?? (english ? enTalks : zhTalks).title;
    case "sentinel":
      return (english ? enSentinel : zhSentinel).title;
    case "sentinels":
      return (english ? enSentinel : zhSentinel).overview.title;
    case "files":
      return (english ? enFiles : zhFiles).title;
    default:
      return "";
  }
}

/** The pages the user came through into the one shown, the last first back:
 *  each was left by going to the next, so the window's history holds them in
 *  the same order. */
let trail: { place: Place; title: string }[] = [];
/** The page shown, whose name the trail keeps as it is left. */
let shownPage: Page | null = null;
/** The name of the way back of the page being made, read by `head`. */
let backName: string | null = null;
/** The address being replaced to: a redirect replaces the page, and is not
 *  come back to. */
let replacedTo: string | null = null;

function replacePlace(to: string): void {
  replacedTo = to;
  location.replace(to);
}

/** A local protocol mismatch reported independently by the carried CLI: the
 *  node refuses an interface of another protocol, and the reason is asked
 *  of the program that can still read it. */
const oldWorld = signal<VersionMismatch | null>(null);
if (live && onComputer()) {
  void renewalState().then(status => showPathNotice(status, english ? enSettings : zhSettings, closeWord));
  effect(() => {
    if (!store.trouble.get()) {
      oldWorld.set(null);
      return;
    }
    // Where it cannot be read either, the refusal itself is what is said.
    void renewalState().then((status) => oldWorld.set(status.mismatch), () => {});
  });
}

// Letting Claude work without asking on a machine: only the user's press,
// on one of the user's devices, writes it there.
const consent = new ClaudeConsent(english ? enConsent : zhConsent, (machine, accept, home) =>
  live ? claudeConsent(machine, accept, home) : Promise.reject(new Error(english ? "this is a specimen" : "这是样例，没有连着世界")),
);

/** The workbench was opened or closed in a login (`world-layers.md`,
 *  工作台：在一个登录上打开): opening it shows the interface's; closing it
 *  puts nothing away. */
function workbenchChanged(open: boolean): void {
  if (open) workbenchShown.open();
}

/** Reads a machine's logins, or with null every machine's, as a live World
 *  or the specimen answers. */
/** The agents' section's one page, kept while it is shown and gone to again
 *  from within: its places move what is in it (`ledger/page.ts`). */
let agentsShown: AgentsPage | null = null;
function agentsPage(next: Place): Page {
  if (agentsShown && shownPage === agentsShown) {
    agentsShown.go(next);
    return agentsShown;
  }
  agentsShown = new AgentsPage(
    {
      store,
      words: english ? enAgentLogins : zhAgentLogins,
      changeWords: english ? enAgentChange : zhAgentChange,
      // Every machine's at once: the page follows the logins topic.
      read: (machine) => readAllLogins(machine, machine === null),
      scan: (machine, stop) => (live ? scanAgents(machine, stop) : specimenScan(machine, stop, specimen!.now)),
      add: (machine, agent, dir) => (live ? addAgentLogin(machine, agent, dir) : specimenTakeUp(machine, agent as "claude" | "codex", dir, specimen!.now)),
      folder: (machine, dir, change) => (live ? agentFolder(machine, dir, change) : specimenFolder(machine, dir, change, specimen!.now)),
      pick: live && onComputer() ? pickFolder : null,
      folders: (machine, path, cursor) => (live ? foldersOf(machine, path, cursor) : specimenFolders(machine, path)),
      preview: (machine, agent, dir, into, takeBack, workbench) => (live ? previewAgentChange(machine, agent, dir, into, takeBack, workbench) : specimenPreview(machine, agent, dir, into, workbench)),
      change: (machine, agent, dir, into, raise, takeBack, expected, workbench) => (live ? changeAgentLogin(machine, agent, dir, into, raise, takeBack, expected, workbench) : specimenLoginChange(machine, agent, dir, into, workbench)),
      limits: (machine, agent, dir) => (live ? readAgentLimits(machine, agent, dir) : notLive()),
      signIn: (machine, agent, dir, step) => (live ? signInAgentLogin(machine, agent, dir, step) : notLive()),
      setTitle: (machine, agent, dir, on) => (live ? setAgentTitle(machine, agent, dir, on) : specimenSetTitle(machine, agent, dir, on, specimen!.now)),
      setWeek: (machine, agent, dir, week, swing) => (live ? setAgentWeek(machine, agent, dir, week, swing) : notLive()),
      resetUsage: (machine, agent, dir, id, toTenths, weekEnd, holder) => (live ? resetAgentUsage(machine, agent, dir, id, toTenths, weekEnd, holder) : notLive()),
      changeModels: (machine, agent, dir, change) => (live ? changeAgentModels(machine, agent, dir, change) : specimenChangeModels(machine, agent, dir, change, specimen!.now)),
      setIdleCompaction: (machine, agent, dir, setting) => (live ? setIdleCompaction(machine, agent, dir, setting) : specimenSetIdleCompaction(machine, agent, dir, setting, specimen!.now)),
      conversationRetention: live ? conversationRetention : undefined,
      usage: (machine, agent, dir) => (live ? agentUsage(machine, agent, dir, true) : specimenUsage(machine, agent, dir, specimen!.now)),
      calls: (machine, agent, dir, query) => (live ? agentCalls(machine, agent, dir, query) : specimenCalls(machine, agent, dir, query, specimen!.now)),
      change_: change,
      benched: (open) => workbenchChanged(open),
      talkOn: (machine, agent, home) => {
        workbenchChanged(true);
        beginTalk(null, loginKey(machine, agent as "claude" | "codex", home), machine);
      },
      openTurn: (machine, conversation, turn) => openTurn({ resident: conversation, machine }, turn),
      nameOf: (id) => {
        for (const machine of store.world.peek()?.who.machines ?? []) {
          if (machine.kind !== "answered") continue;
          const found = machine.reply.residents.find((one) => one.about.id === id);
          if (found) return titleOf(found);
        }
        return null;
      },
      now: () => (live ? new Date() : specimen!.now),
      menuLabel: shellWords.openSidebar,
      // A holder pauses a login's use, or lets a pause go, as the account
      // this device holds its machine under (`agent-pause-risk-control`).
      pauseSubject: live
        ? (machine, agent, dir, person) => {
            const by = holderOf(machine);
            if (!by) return Promise.reject(new Error("你不是这台机器的持有者"));
            const subject: Subject =
              person === null ? { kind: "here" } : { kind: "account", hub: by.hub, account: person === LEDGER_ME ? by.account : person };
            return riskPause(machine, agent, dir, by, { subject, pause: true, op: crypto.randomUUID() });
          }
        : undefined,
      letGo: live
        ? (machine, agent, dir, pause) => {
            const by = holderOf(machine);
            if (!by) return Promise.reject(new Error("你不是这台机器的持有者"));
            return riskPause(machine, agent, dir, by, { subject: pause.subject, pause: false, version: pause.version, op: crypto.randomUUID(), as_seen: true });
          }
        : undefined,
      // What a holder reads of the pauses Claude's safety classifier set on
      // a login, and of each conversation sealed in one.
      riskEvents: live
        ? (machine, agent, dir) => {
            const by = holderOf(machine);
            return by ? riskEvents(machine, agent, dir, by) : Promise.reject(new Error("你不是这台机器的持有者"));
          }
        : undefined,
      riskAuto: live
        ? (machine, agent, dir, off) => {
            const by = holderOf(machine);
            return by ? riskAuto(machine, agent, dir, by, off) : Promise.reject(new Error("你不是这台机器的持有者"));
          }
        : undefined,
      openArchive: (machine, seal) => {
        const holder = live ? holderOf(machine) : { hub: "specimen", account: "me" };
        if (!holder) return;
        const address = { machine, resident: seal.resident };
        archiveSheet ??= new ArchiveSheet(riskWords.archive, words, english);
        void archiveSheet.open({
          name: seal.name ?? listedTitle(address) ?? seal.resident,
          machine,
          here: store.world.peek()?.here ?? machine,
          read: () => (live ? riskArchive(machine, seal.resident, holder) : Promise.resolve(specimenArchive(address))),
        });
      },
    },
    next,
  );
  return agentsShown;
}

function readAllLogins(machine: string | null, atOnce = false): Promise<WorldLogins> {
  return live ? agentLogins(machine, atOnce) : specimenLoginsRead(machine);
}

/** What a machine's own programs say of its agents, or with null every
 *  machine's this computer reaches, as a live World or the specimen
 *  answers. */
function agentsOn(machine: string | null, atOnce = false) {
  if (live) return agents(machine, atOnce);
  const names = machine
    ? [machine]
    : [...new Set([...machinesOf(specimen!.world).filter((one) => one.here || one.online).map((one) => one.name), ...assistantsOf(specimen!.world).map((one) => one.machine)])];
  return Promise.resolve({ machine: specimen!.world.here, machines: names.flatMap((name) => specimenAgents(name, specimen!.now).machines) });
}

/** The new-conversation pages, one for each project and one outside any:
 *  each kept while the interface is open, so what was written there and
 *  the files attached wait for the user to come back. */
const newTalks = new Map<string, NewTalk>();
/** A login or machine the next new-conversation page is opened for. */
let newTalkFor: { pick: string | null; machine: string | null } | null = null;

function newTalkOf(town: string | null): NewTalk {
  const key = town ?? "";
  let talk = newTalks.get(key);
  if (!talk) {
    talk = makeNewTalk(town);
    newTalks.set(key, talk);
  }
  return talk;
}

/** Opens a new conversation's page, in `town` or outside any, for a login
 *  (`pick`) or a machine when one was chosen where it was asked for. */
function beginTalk(town: string | null = null, pick: string | null = null, machine: string | null = null): void {
  // A new conversation is the workbench's: in Connect it is not begun.
  if (!workbenchShown.on.peek()) return;
  newTalkFor = pick || machine ? { pick, machine } : null;
  const there = link({ kind: "new", town });
  if (location.hash === there) show(placeOf(there));
  else location.hash = there;
}

const makeNewTalk = (town: string | null) => new NewTalk({
  store,
  town,
  head: (title) => head(title),
  words: english ? enNewTalk : zhNewTalk,
  focusWords,
  servers: (login) => serverLists.switches(login),
  defaults: profileDefaults,
  homeWords: agentHomeWords,
  modelWords: english ? enModelPanel : zhModelPanel,
  // Every machine's at once: the picker follows the logins topic.
  agents: (machine) => agentsOn(machine, machine === null),
  folders: (machine, path, cursor) => (live ? foldersOf(machine, path, cursor) : specimenFolders(machine, path)),
  async begin({ agent, machine, town, text, model, effort, attachments, account, focus, home, filesOn, mcpOff }) {
    if (!live) return specimenBegin(params.get("start")).then((to) => ({ to, delivery: null }));
    const { to, landed, delivery } = await openAgent(agent, machine, town, text, model, effort, attachments, {
      ...(account ? { account } : {}),
      ...(focus.machines.length ? { focus } : {}),
      ...(home ? { home } : {}),
      ...(filesOn ? { files_on: filesOn } : {}),
      ...(mcpOff.length ? { mcp_off: mcpOff } : {}),
    });
    void store.refresh();
    return { to, delivery: delivery ?? (landed.kind === "handed" ? landed.id : null) };
  },
  opened(address, seed, shown) {
    // The user who went elsewhere while it began stays there; it is listed.
    if (!shown) return;
    // The first words open with the conversation, as they were shown.
    seeds.set(talkKey(address), seed);
    replacePlace(talkLink(address));
  },
  starting: { words, here: () => store.world.peek()?.here ?? "" },
  allowClaude: (machine, go, home) => consent.allow(machine, go, home),
  attach: {
    words: (english ? enComposer : zhComposer).attach,
    async upload(machine, target, source, progress, place) {
      if (!live) return specimenUpload(machine, target, source, progress);
      if (source.kind === "path") return uploadPath(machine, target, source.path, progress, place);
      const done = await uploadBytes(machine, target, source.file, place);
      progress(source.file.size);
      return done;
    },
    ...(live ? { drops: windowDrops } : {}),
  },
});

const specimenSaid = english ? "this is a specimen" : "这是样例，没有连着世界";
/** A specimen conversation begun: `?start=open` opens one that starts
 *  working, `wait` never hears back, `fail` fails as a machine would say;
 *  otherwise it says it is a specimen. */
function specimenBegin(start: string | null): Promise<Address> {
  if (start === "wait") return new Promise(() => {});
  if (start === "open") return new Promise((resolve) => setTimeout(() => resolve({ resident: "stream-1", machine: "laptop" }), 1800));
  if (start === "fail") {
    return new Promise((_, reject) =>
      setTimeout(() => reject(new Error("on laptop: starting the session: Claude Code exited before it began: Not logged in · Please run /login")), 2400),
    );
  }
  return Promise.reject(new Error(specimenSaid));
}
/** First words of conversations just begun, by conversation, for their
 *  pages to open with. */
const seeds = new Map<string, Seed | null>();

const projectForm = new ProjectForm({
  store,
  words: english ? enProjectForm : zhProjectForm,
  focusWords: english ? enFocus : zhFocus,
  folders: (machine, path, cursor) => (live ? foldersOf(machine, path, cursor) : specimenFolders(machine, path)),
  create(town, fields, login) {
    if (!live) return Promise.reject(new Error(specimenSaid));
    return projectNew(town, fields, login?.account ?? null, login?.hubName ?? null);
  },
  edit(town, fields) {
    if (!live) return Promise.reject(new Error((english ? "this is a specimen" : "这是样例，没有连着世界")));
    return projectEdit(town, fields);
  },
  done(town) {
    void store.refresh();
    const there = link({ kind: "project", town });
    if (location.hash === there) show(placeOf(there));
    else location.hash = there;
  },
});

const notLive = () => Promise.reject(new Error(specimenSaid));
/** A specimen computer's addresses: one on its network, one on a VPN. */
const specimenAddresses = [
  { interface: "Ethernet", address: "192.168.1.20", physical: true },
  { interface: "Wi-Fi", address: "10.0.0.7", physical: true },
  { interface: "Meta", address: "198.18.0.1", physical: false },
];
/** Makes a change as a login, and asks the World again. */
const change = async (login: Login, made: AccountChange): Promise<void> => {
  if (!live) {
    // Kept in the specimen, so what was done stays as the page is read again.
    const changed = specimenChange(specimen!.world, login.hub, made);
    if (!changed) return notLive();
    specimen!.world = changed;
    await store.refresh();
    return;
  }
  await accountChange(login.hubName, login.account, made);
  if (made.change === "logout") forgetShown();
  void store.refresh();
};

/** What this device showed of conversations goes with an account logged out
 *  of it, as what the shell kept of them does: those on the desk and kept
 *  behind it, what each machine last said of its conversations, the words
 *  left unsent in them. Whoever logs in next finds none of it
 *  (`world-network.md`). */
function forgetShown(): void {
  forgetAnswered();
  theDesk?.forget();
  keptTalks.dropAll();
  forgetCollaborations(store);
  filesShown?.page?.forgetRecent();
  try {
    for (const key of Object.keys(localStorage)) if (key.startsWith("draft:") || key === "desk" || key === "side-open") localStorage.removeItem(key);
  } catch {
    // Storage that cannot be read kept nothing to forget.
  }
}
/** The way to make a World on a server over SSH, from this computer. */
const remoteSeams: RemoteSeams = {
  probe: remoteProbe,
  look: remoteLook,
  hub: remoteHub,
  open: remoteOpen,
  join: remoteJoin,
  arrive: remoteArrive,
  withdraw: remoteWithdraw,
  close: remoteClose,
  logout: async (hub, account) => {
    await accountChange(hub, account, { change: "logout" });
  },
  login: (address, admin, password, name) => login(address, admin, password, true, name),
  nameProblem,
  token: async (hub, admin, machine) => {
    // An hour is the time the server has to use it: it does at once.
    const token = await accountChange(hub, admin, { change: "token", register: true, name: machine, kind: "computer", expires: new Date(Date.now() + 3_600_000).toISOString() });
    if (!token) throw new Error("the hub made no token");
    return token;
  },
};
const accountConfirm = new Confirm(english ? enAccess : zhAccess);
/** The specimen's server moving, kept across pages. */
const specimenMove = live ? null : specimenHubMove();
/** When a code asked for now stops letting devices in, as the hub is told. */
const codeExpires = (asked: CodeAsked) => (asked.expires ? asked.expires.toISOString() : LASTING);
/** A specimen's code: listed as a real one would be, letting nobody in. */
const specimenCode = async (login: Login, way: TokenWay, kind: "phone" | "computer", asked: CodeAsked): Promise<string> => {
  const made: TokenSeen = {
    key: `specimen-${Date.now().toString(36)}`,
    account: login.account,
    ...(asked.label ? { label: asked.label } : {}),
    kind,
    ...(asked.managed ? { managed: true } : {}),
    uses: asked.uses,
    used: 0,
    expires: codeExpires(asked),
    way,
    ...(asked.name ? { name: asked.name } : {}),
    made_by: specimen!.world.accounts.machine,
    made_at: new Date().toISOString(),
  };
  specimen!.world = { ...specimen!.world, accounts: { ...specimen!.world.accounts, hubs: specimen!.world.accounts.hubs.map((hub) => (hub.hub === login.hub ? { ...hub, tokens: [...(hub.tokens ?? []), made] } : hub)) } };
  await store.refresh();
  return `FX5${"0SPECIMEN0NOT0A0REAL0CODE".repeat(5)}`;
};
/** Asks once, then revokes a code; whether it was revoked. */
const revokeCode = (login: Login, token: TokenSeen): Promise<boolean> =>
  new Promise((resolve) => {
    const words = english ? enCodes : zhCodes;
    accountConfirm.ask({
      title: words.revokeTitle(codeName(token, words)),
      what: words.revokeWhat,
      go: words.revokeGo,
      act: () => change(login, { change: "revoke_token", token: token.key }),
      done: () => resolve(true),
    });
  });
const tokens = new Tokens({
  words: english ? enToken : zhToken,
  codeWords: english ? enCodes : zhCodes,
  addresses: (login) => store.world.peek()?.accounts.hubs.find((hub) => hub.hub === login.hub)?.addresses ?? (live ? [] : ["192.168.1.20:7443"]),
  code: (login, kind, asked) =>
    live
      ? accountChange(login.hubName, login.account, {
          change: "token",
          register: kind === "computer",
          name: asked.name,
          kind,
          expires: codeExpires(asked),
          ...(asked.managed ? { managed: true } : {}),
          ...(asked.uses === 1 ? {} : { uses: asked.uses }),
          ...(asked.label ? { label: asked.label } : {}),
          way: kind === "phone" ? "scan" : "paste",
        }).then((token) => token ?? Promise.reject(new Error("the hub made no token")))
      : specimenCode(login, kind === "phone" ? "scan" : "paste", kind, asked),
  server: (login, asked) =>
    live
      ? serverCommand(login.hubName, login.account, asked.name, codeExpires(asked), asked.managed, asked.uses === 1 ? null : asked.uses, asked.label, asked.windows ?? false, asked.mac ?? false)
      : specimenCode(login, "line", "computer", asked).then(() => "echo 'Specimen: no real token or download'"),
  codes: (login) => codesOf(store.world.peek()?.accounts.hubs.find((hub) => hub.hub === login.hub), login, new Date()),
  revoke: revokeCode,
  here: () => store.world.peek()?.accounts.machine ?? "",
  manages: (login) => !live || !!store.world.peek()?.accounts.hubs.find((hub) => hub.hub === login.hub)?.managed,
  when: (at) => when(at, new Date()),
  nameProblem: live ? nameProblem : specimenNameProblem,
  // Over SSH only from a computer: a phone carries no Linux program.
  remote:
    live && !onComputer()
      ? undefined
      : {
          seams: live ? remoteSeams : specimenRemote(),
          words: english ? enLogin : zhLogin,
          token: (login, machine, managed) =>
            live
              ? accountChange(login.hubName, login.account, { change: "token", register: true, name: machine, kind: "computer", expires: new Date(Date.now() + 3_600_000).toISOString(), ...(managed ? { managed: true } : {}), way: "ssh" }).then(
                  (token) => token ?? Promise.reject(new Error("the hub made no token")),
                )
              : Promise.resolve("FX5SPECIMEN"),
          added: () => void store.refresh(),
        },
});

/** Taking fastctx off this computer, from wherever it is asked for. */
const removal = (() => {
  const removing = live ? (onComputer() ? { plan: removalPlan, run: removeHere, finish: removeApp } : undefined) : specimenComputer().removing;
  return removing ? new RemovalSheet(english ? enRemoval : zhRemoval, removing) : undefined;
})();

const historyWords = english ? enHistory : zhHistory;
/** Where a document of a history is read; one of a project's read from a
 *  conversation in it leads back to that conversation. */
function historyLink(scope: HistoryScope, name: string, from?: Address): string {
  return scope.kind === "project"
    ? link({ kind: "history", town: scope.project, name, ...(from ? { from } : {}) })
    : link({ kind: "talk-history", address: { resident: scope.resident, machine: scope.machine }, name });
}

/** The history a conversation's side shows: its project's, with what it
 *  wrote before it joined the project after it, or else its own
 *  (`world-history.md`, 项目一份，对话一份). */
function sideHistory(address: Address, town: string | null) {
  const world = live ? store.world.peek() : specimen!.world;
  const acting = residentsOf(world).find((r) => sameAddress(addressOf(r), address))?.about.acting ?? null;
  if (town ? !historyForProject(world, town, live) : !historyForTalk(world, acting, live)) return undefined;
  const seam = (scope: HistoryScope) => ({
    watch: (show: (catalog: HistoryCatalog | null) => void) => followHistoryOf(scope, show),
    link: (name: string) => historyLink(scope, name, address),
    write: () => historyForm.open(scope),
  });
  const own = seam({ kind: "conversation", resident: address.resident, machine: address.machine });
  if (!town) return { words: historyWords, ...own };
  const name = world?.towns.find((one) => one.town === town)?.record.name ?? town;
  return {
    words: historyWords,
    ...seam({ kind: "project", project: town }),
    project: { name, href: link({ kind: "project", town }) },
    earlier: own,
  };
}
const historyForm = new HistoryForm({
  words: historyWords,
  close: projectWords.close,
  write: async (scope, name, text) => {
    if (!live) return notLive();
    await historySeam.save(scope, name, text, null);
  },
  written(scope, name) {
    const there = historyLink(scope, name);
    if (location.hash === there) show(placeOf(there));
    else location.hash = there;
  },
  // The user's own day, not the one at Greenwich.
  today: () => {
    const at = live ? new Date() : specimen!.now;
    return `${at.getFullYear()}-${String(at.getMonth() + 1).padStart(2, "0")}-${String(at.getDate()).padStart(2, "0")}`;
  },
});

/** Follows a history's catalog as it changes; returns how to stop. A
 *  World without the watch still answers a single read. */
function followHistoryOf(scope: HistoryScope, show: (catalog: HistoryCatalog | null) => void): () => void {
  if (!live) {
    show(specimenHistory(scope, specimen!.now));
    return () => {};
  }
  let stopped = false;
  let id: number | null = null;
  historySeam
    .watch(scope, (catalog) => {
      if (!stopped) show(catalog);
    })
    .then(
      (watching) => {
        if (stopped) void unwatch(watching);
        else id = watching;
      },
      () => historySeam.catalog(scope).then((catalog) => !stopped && show(catalog), () => !stopped && show(null)),
    );
  return () => {
    stopped = true;
    if (id !== null) void unwatch(id);
  };
}
const sentinelSeam = live ? liveSentinels : specimenSentinels(params.has("sentinels"));
accountFeatures.connect(sentinelSeam);
/** The machines the sentinels may live on, the ones online first; a
 *  phone is a device, not one of them. */
/** The machines a login's sentinels may live on: its own and those shared
 *  with it whole, never a managed one, which acts for no one (`world-senses.md`,
 *  哨兵住在哪). */
function sentinelHomes(hub: string, account: string): { name: string; form: "desktop" | "laptop" | "server" }[] {
  const world = live ? store.world.peek() : specimen!.world;
  if (!world) return [];
  const seen = world.accounts?.hubs.find((one) => one.name === hub);
  const homes = seen
    ? new Set(
        seen.members
          .filter((member) => member.kind === "computer" && !member.managed)
          .filter((member) => member.logins.includes(account) || member.home === account || seen.shares.some((share) => share.machine === member.name && share.account === account))
          .map((member) => member.name),
      )
    : null;
  return machinesOf(world)
    .filter((machine) => !homes || homes.has(machine.name))
    .sort((a, b) => Number(b.online) - Number(a.online))
    .map((machine) => ({ name: machine.written, form: machine.facts.Ok?.form ?? "desktop" }));
}

/** What the user does to conversations from their "⋯", and the line that
 *  says what was just done (`app/talk-acts.ts`). */
const talkMenuWords = english ? enTalkMenu : zhTalkMenu;
const projectActsWords = english ? enProjectActs : zhProjectActs;
const projectActs = new ProjectActs({
  words: projectActsWords,
  access: english ? enAccess : zhAccess,
  store,
  confirm: accountConfirm,
  change: (login, made) => change(login, made),
  conversations: (town) => {
    const world = store.world.peek();
    return [...residentsOf(world, true), ...unreachedOf(world, true)].filter((r) => r.town === town);
  },
  deleted: (town) => {
    // A page of the project deleted is left for the front page.
    const at = placeOf(location.hash);
    if ((at.kind === "project" || at.kind === "history") && at.town === town) replacePlace(link({ kind: "home" }));
  },
});
const talkToast = new TalkToast({ undo: talkMenuWords.undo }, () => shell.footBox());
const talkActs = new TalkActs({
  words: talkMenuWords,
  manage: (address, action) => (live ? manageResident(address, action) : specimenManaged(address, action)),
  rename: (address, name) => (live ? control(address, { do: "rename", name }) : specimenRenamed(address, name)),
  forget: (address) => (live ? forgetConversation(address) : specimenForgot(address)),
  say: (text, options) => talkToast.say(text, options),
  refresh: () => void store.refresh(),
});
const talkMenu = new TalkMenu({
  words: talkMenuWords,
  acts: talkActs,
  towns: townsFor,
  reachable: (r) => !isUnreached(store.world.peek(), r),
  departed: (r) => isDeparted(store.world.peek(), r),
  someone: (r) => someoneSaid(r),
  place: (r) => placeSaid(r),
  askDelete: (r, then) => askForget(r, then),
  beside: (r) => openBeside(addressOf(r)),
  idleOf: (r) => idleOfLogin(r),
});
effect(() => {
  const now = store.world.get();
  talkActs.settle((address) => listedAt(now, address), (address) => residentAt(now, address));
});

/** The idle compaction setting of the login a conversation works in, for
 *  the account asking: its machine's record of its logins read now. */
async function idleOfLogin(r: ResidentNow): Promise<IdleCompaction | null> {
  const machine = r.about.machine;
  const agent = r.about.host.agent;
  if (agent !== "claude" && agent !== "codex") return null;
  const world = await (live ? agentLogins(machine) : specimenLogins(machine, specimen!.now));
  const heard = world.machines.find((one) => one.kind === "answered" && one.logins.machine === machine);
  if (heard?.kind !== "answered") return null;
  const listed = heard.logins[agent].listed;
  const plain = (dir: string) => dir.replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
  const home = r.about.home;
  const login = home ? listed.find((one) => plain(one.dir) === plain(home)) : listed.find((one) => one.default);
  return login ? (login.idle_compaction ?? IDLE_DEFAULT) : null;
}

/** A conversation as the World lists it, archived or not, as its machine
 *  last answered when it is away. */
function listedAt(world: WorldNow | null, address: Address): ResidentNow | null {
  return [...residentsOf(world, true), ...unreachedOf(world, true)].find((r) => r.about.id === address.resident && r.about.machine === address.machine) ?? null;
}

const forgetConfirm = new Confirm({ close: talkMenuWords.cancel, working: talkMenuWords.working, failed: talkMenuWords.failed });

/** Asks before a conversation is deleted everywhere: what goes, and that it
 *  is stopped first or deleted once its machine is back where so; `then`
 *  once it is asked. */
/** Who a conversation is with, where it has no name of its own: the agent
 *  on its machine, or for one assisting the user, whose agent, never the
 *  computer it runs on (`world-network.md`, 共享机器与智能体协助). */
function someoneSaid(r: ResidentNow, said: { someone(agent: string, machine: string): string; someoneAssisting(agent: string, owner: string): string } = shellWords): string {
  const agent = agentName(r.about.host.agent);
  const owner = assistedBy(store.world.peek(), r);
  return owner !== null ? said.someoneAssisting(agent, owner) : said.someone(agent, r.about.machine);
}

/** Where a conversation is said to be: its machine, or whose agent it is. */
function placeSaid(r: ResidentNow): string {
  return assistedBy(store.world.peek(), r) !== null ? someoneSaid(r) : r.about.machine;
}

function askForget(r: ResidentNow, then?: () => void): void {
  const words = talkMenuWords;
  const shown = talkActs.view(r);
  const name = titleOf(shown) ?? someoneSaid(r);
  // Its machine out of reach for good, all there is to delete is what this
  // device keeps of it.
  if (isDeparted(store.world.peek(), r)) {
    forgetConfirm.ask({
      title: words.deleteTitle(name),
      what: words.deleteHere,
      fields: "",
      go: words.deleteGo,
      act: async () => {
        const address = addressOf(r);
        if (live) await keptForget(address);
        letGo(address);
        void store.refresh();
      },
      done: () => then?.(),
    });
    return;
  }
  const world = store.world.peek();
  const working = !isUnreached(world, r) && (r.now?.activity === "busy" || !!r.now?.turn);
  const also = [working ? words.deleteWorking : "", isUnreached(world, r) ? words.deleteAway(placeSaid(r)) : ""].filter(Boolean);
  // The colleagues it asked go with it.
  const parts = words.deleteParts(words.hostRecord(r.about.host.agent));
  const colleagues = colleaguesAsked([...residentsOf(world, true), ...unreachedOf(world, true)], addressOf(r));
  if (colleagues > 0) parts.push(words.deleteColleagues(colleagues));
  forgetConfirm.ask({
    title: words.deleteTitle(name),
    what: words.deleteWhat,
    fields: `<ul class="forget-parts">${parts.map((part) => `<li>${escapeText(part)}</li>`).join("")}</ul>${also.length ? `<p class="forget-also">${escapeText(also.join(" "))}</p>` : ""}`,
    go: words.deleteGo,
    act: async () => talkActs.delete(r, isUnreached(store.world.peek(), r)),
    done: () => then?.(),
  });
}

/** A conversation page's "⋯": the conversation as the World lists it now,
 *  renamed in the page's own title; deleted, the page is left for the front
 *  page. */
const riskWords = english ? enRisk : zhRisk;
let archiveSheet: ArchiveSheet | null = null;

/** The login this device holds `machine` under, as a hub account: who a
 *  holder's asking of it is asked as; none where it holds it not. */
function holderOf(machine: string): { hub: string; account: string } | null {
  const world = store.world.peek();
  const known = world ? machineNamed(world, machine) : null;
  const login = world && known ? holderLoginOf(known, world) : undefined;
  return login ? { hub: login.hub, account: login.account } : null;
}

/** Reading the archive of a sealed conversation, for a holder of its
 *  machine (`agent-pause-risk-control`). */
function talkArchive(address: Address) {
  // A specimen reads one of its own conversations, as a holder would; one
  // looked at as the paused account sees it (`?as=paused`) holds none.
  const asPaused = !live && new URLSearchParams(location.search).get("as") === "paused";
  const by = () => (live ? holderOf(address.machine) : asPaused ? null : { hub: "specimen", account: "me" });
  return {
    readable: () => by() !== null,
    read: () => {
      const holder = by();
      if (!holder) return;
      const r = listedAt(store.world.peek(), address);
      archiveSheet ??= new ArchiveSheet(riskWords.archive, words, english);
      void archiveSheet.open({
        name: listedTitle(address) ?? (r ? someoneSaid(r) : address.resident),
        machine: address.machine,
        here: store.world.peek()?.here ?? address.machine,
        read: () =>
          live ? riskArchive(address.machine, address.resident, holder) : Promise.resolve(specimenArchive(address)),
      });
    },
  };
}

function talkManage(address: Address, page: () => ConversationPage, markdown?: () => Promise<string>) {
  return {
    words: { more: talkMenuWords.more, archived: talkMenuWords.archivedNote, restore: talkMenuWords.restore, deleted: talkMenuWords.deletedNote },
    open: (anchor: HTMLElement) => {
      const r = listedAt(store.world.peek(), address);
      if (!r) return;
      const here = store.world.peek()?.here ?? (live ? null : specimen!.world.here);
      // Begun here from Fastctx, it opens in its agent's own program too; a
      // specimen only shows where that would be.
      const own = r.about.world_started && r.about.machine === here && (desktopAvailable() || !live);
      talkMenu.open(r, {
        anchor,
        shown: true,
        folded: page().folded(),
        rename: () => page().startRename(),
        find: () => page().showFind(),
        steps: { shown: () => page().stepsShown(), toggle: () => page().toggleSteps() },
        panel: page().panel(),
        deleted: () => replacePlace(link({ kind: "home" })),
        ...(markdown
          ? {
              export: () => {
                page().notify(talkMenuWords.exporting);
                void markdown()
                  .then((text) => exportText(text, markdownFileName(text)))
                  .then(
                    (saved) => {
                      if (saved.kind === "saved") page().notify(talkMenuWords.exported);
                      else if (saved.kind === "failed") page().notify(words.notDone(saved.reason), true, saved.reason);
                    },
                    (error: unknown) => page().notify(words.notDone(String(error)), true, String(error)),
                  );
              },
            }
          : {}),
        ...(own
          ? {
              attach: {
                agent: agentName(r.about.host.agent),
                run: () => {
                  page().notify(talkMenuWords.openedOwn);
                  (live ? attachHere(address.resident) : Promise.resolve()).catch((error: unknown) => page().notify(words.notDone(String(error)), true, String(error)));
                },
              },
            }
          : {}),
      });
    },
    restore: () => {
      const r = listedAt(store.world.peek(), address);
      if (r) talkActs.restore(r);
    },
  };
}

/** Whether the conversation at `address` is archived, or out of reach for
 *  good, as the World and what the user did to it say. Not being listed
 *  never says it was deleted: a network that wobbles, a view not read again
 *  yet and a machine away all look so for a while. Only its machine says
 *  that, from the record it keeps of what it deleted (`gone` below). */
function presenceOf(world: WorldNow | null, address: Address): "removed" | "away" | "unreached" | "stopped" | "sealed" | "ended" | null {
  const r = listedAt(world, address);
  if (!r) return null;
  if (talkActs.view(r).removed) return "removed";
  // Sealed, or stopped as the one it worked for was: for good.
  if (r.sealed) return "sealed";
  if (r.stopped) return "ended";
  if (isDeparted(world, r)) return "away";
  if (!isUnreached(world, r)) return null;
  return machineReach(world, r.about.machine) === "stopped" ? "stopped" : "unreached";
}

/** A specimen's conversations take what is done to them after a moment,
 *  as a machine would, and are listed so. */
function specimenActOn(address: Address, change: (r: ResidentNow) => ResidentNow | null): Promise<void> {
  return new Promise((resolve) =>
    setTimeout(() => {
      for (const machine of specimen!.world.who.machines) {
        if (machine.kind !== "answered" || machine.reply.machine !== address.machine) continue;
        machine.reply.residents = machine.reply.residents.flatMap((r) => {
          if (r.about.id !== address.resident) return [r];
          const changed = change(r);
          return changed ? [changed] : [];
        });
      }
      resolve();
    }, 700),
  );
}

async function specimenManaged(address: Address, action: Management): Promise<Managed> {
  await specimenActOn(address, (r) => {
    if (action.do === "remove") return { ...r, removed: new Date().toISOString() };
    if (action.do === "restore") return { ...r, removed: null };
    if (action.do === "move") return { ...r, town: action.town };
    if (action.do === "idle_compaction") {
      const { idle_compaction: _, ...about } = r.about;
      return { ...r, about: Object.keys(action.choice).length ? { ...about, idle_compaction: action.choice } : about };
    }
    return r;
  });
  const now = residentAt(specimen!.world, address);
  return { removed: now?.removed ?? null, town: now?.town ?? null, activity: now?.now?.activity ?? null, steps: [], notification: null };
}

async function specimenRenamed(address: Address, name: string): Promise<Controlled> {
  await specimenActOn(address, (r) => (r.now ? { ...r, now: { ...r.now, title: name } } : r));
  return { kind: "done", said: null };
}

async function specimenForgot(address: Address): Promise<Forgetting> {
  await specimenActOn(address, () => null);
  return "asked";
}

/** Nothing here is under way, so a new version may be installed now: no
 *  agent of this machine in a turn, and nobody typing. */
function idleHere(): boolean {
  const world = store.world.peek();
  const here = machinesOf(world).find((machine) => machine.here)?.name;
  const busy = residentsOf(world).some((r) => r.now?.activity === "busy" && (!here || r.about.machine === here));
  const active = document.activeElement;
  const typing = (active instanceof HTMLTextAreaElement || active instanceof HTMLInputElement) && active.value.trim() !== "";
  return !busy && !typing;
}

const updateWords = english ? enUpdate : zhUpdate;
/** Where updates are asked: this device's node or device, or the specimen's
 *  stand-in, one for the page's whole life so what it keeps holds. */
const specimenUpdate = live ? null : specimenUpdates(params, params.has("phone"));
/** Each login's update view of the machines page, from its hub. */
const askUpdatesView = live ? networkUpdates : specimenUpdateView(() => store.world.peek());
const updatesAsked = specimenUpdate ? specimenUpdate.seam : updateSeam;
const appUpdates = (() => {
  const updates = new Updates(updatesAsked, idleHere);
  if (specimenUpdate) updates.know(specimenUpdate.version);
  else
    void getVersion().then(
      (version) => updates.know(version),
      (error: unknown) => console.error("reading this application's version", error),
    );
  return updates;
})();
/** Has a machine of a release before 1.0.1 beta 3 update itself to the
 *  newest on its line: what such a machine takes. */
const updateOlderMachine = (name: string) => updatesAsked.machine(name);
const updateCard = new UpdateCard(appUpdates, updateWords, live ? !onComputer() : params.has("phone"), {
  view: english ? enUpdateView : zhUpdateView,
  // The other machines this device's first account that the hub answers
  // for may update, that can take a newer version.
  count: async () => {
    const world = store.world.peek();
    // Every login's view, each machine counted once.
    const able = new Set<string>();
    for (const login of loginsOf(world?.accounts)) {
      const reply = await askUpdatesView(login.hubName, login.account, { do: "view" }).catch(() => null);
      if (reply?.kind !== "view") continue;
      for (const one of reply.view.machines) if (one.machine !== world?.here && one.offer && one.actions.schedule.allowed) able.add(one.machine);
    }
    return able.size;
  },
  open: () => {
    location.hash = link({ kind: "machines", updates: true });
  },
}, {
  versions: (look) => versionsHere(look),
  relays: live ? onComputer() : !params.has("phone"),
  // The World's program here: put in place by the interface's, then the
  // node asked to hand over to it.
  renewing: live
    ? onComputer()
      ? {
          state: renewalState,
          renew: async () => {
            await placeFastctx();
            await renewHere();
          },
        }
      : null
    : params.has("phone")
      ? null
      : specimenComputer().renewing,
  settings: english ? enSettings : zhSettings,
});
const versionWindow = new VersionWindow(updateWords.versions);
// A picture attached and not yet sent opens in the same viewer as the
// conversation's pictures.
showAttachedWith((images, index) => viewPictures(images, index, (english ? en : zh).pictures));

/** The window of versions picking the network's lowest version, from the
 *  releases this device knows. */
function minimumVersions(current: string | null, pick: (version: string | null) => void): void {
  const state = appUpdates.state.peek();
  if (!state) return;
  versionWindow.open(
    { who: null, running: appUpdates.version, state, look: () => appUpdates.look().then(() => appUpdates.state.peek() ?? state) },
    { kind: "minimum", current, pick: async (version) => pick(version) },
  );
}

/** The window of versions on the release a network rolls out a batch at
 *  a time, as this device knows of releases. */
function rolloutVersions(purpose: RolloutPurpose): void {
  const state = appUpdates.state.peek();
  if (!state) return;
  versionWindow.open({ who: null, running: appUpdates.version, state, look: () => appUpdates.look().then(() => appUpdates.state.peek() ?? state) }, purpose);
}

/** The window of versions for this device: a version picked comes as the
 *  newest would, its card saying how. */
function versionsHere(look: boolean): void {
  const state = appUpdates.state.peek();
  if (!state) return;
  versionWindow.open(
    {
      who: null,
      running: appUpdates.version,
      state,
      look: () => appUpdates.look().then(() => appUpdates.state.peek() ?? state),
    },
    { kind: "update", pick: (version) => appUpdates.pick(version).then(() => updateCard.open()) },
    look,
  );
}

// A switch's chosen side slides to the one pressed, wherever it is drawn.
followSwitches();
grabSwitches();
followTabs();

const shell = new Shell({
  store,
  words: shellWords,
  updates: { offered: appUpdates.offered, open: () => updateCard.open(), words: updateWords },
  // The sidebar's own is the one outside any project, wherever it is
  // pressed; a project's is in its "⋯" (user 2026-10-29).
  newTalk: () => beginTalk(),
  newProject: (login) => projectForm.open(null, login),
  acts: talkActs,
  menu: talkMenu,
  menuWords: talkMenuWords,
  projects: {
    newTalk: (town) => beginTalk(town),
    edit: (town) => {
      const record = store.world.peek()?.towns.find((one) => one.town === town)?.record;
      if (record) projectForm.open({ town, record });
    },
    acts: (town) => projectActs.acts(town),
    run: (act, town, name) => projectActs.run(act, town, name),
  },
});
document.getElementById("app")!.append(shell.element);

/** When the reader last looked at the front page: kept on this device, and
 *  brought up to date while the front page is in view, so what it says
 *  happened "while you were away" is what they have not seen there. */
const seen = {
  read(): Date | null {
    try {
      const stored = localStorage.getItem("lastSeen");
      return stored ? new Date(Number(stored)) : null;
    } catch {
      return null;
    }
  },
  now(): void {
    try {
      localStorage.setItem("lastSeen", String(Date.now()));
    } catch {
      // A device that keeps nothing never says when the reader was last here.
    }
  },
};

function stateOf(world: WorldNow, away: Away | null): WorldState {
  return {
    here: world.here,
    machines: world.who.machines,
    known: [...residentsOf(world, true), ...unreachedOf(world, true)],
    others: world.who.others ?? [],
    nodes: machinesOf(world),
    assisting: new Map(assistantsOf(world).map((one) => [one.machine, one.owner ?? ""])),
    towns: world.towns,
    away,
  };
}

/** The parts of the World's present whose change leaves something behind
 *  to tell: a turn ending, a job going, a machine coming or going, someone
 *  arriving. */
function shapeOf(world: WorldNow): string {
  return JSON.stringify([
    residentsOf(world).map((r) => [r.about.id, r.about.machine, r.now?.activity ?? null, r.now?.turn ?? null, r.town]),
    jobsOf(world).map((job) => job.job),
    machinesOf(world).map((machine) => [machine.written, machine.online]),
    world.towns.map((town) => town.town),
  ]);
}

const focusWords = english ? enFocus : zhFocus;
const composerWords = english ? enComposer : zhComposer;

/** Files dropped onto the window from the system, by path, as the shell
 *  hands them over; returns how to stop listening. */
function windowDrops(on: { over(over: boolean): void; dropped(paths: string[]): void }): () => void {
  let stop: (() => void) | null = null;
  let left = false;
  void getCurrentWebview()
    .onDragDropEvent(({ payload }) => {
      if (payload.type === "enter" || payload.type === "over") on.over(true);
      else if (payload.type === "leave") on.over(false);
      else {
        on.over(false);
        on.dropped(payload.paths);
      }
    })
    .then((unlisten) => {
      if (left) unlisten();
      else stop = unlisten;
    });
  return () => {
    left = true;
    stop?.();
  };
}

/** A conversation as Markdown, named as its page names it: all of it, the
 *  parts the page does not hold read from the shell. */
function exported(conversation: Conversation, someone: Someone): () => Promise<string> {
  return () =>
    markdownOf(conversation, words, {
      title: conversation.title ?? (someone.assistFrom ? shellWords.someoneAssisting(someone.agent, someone.assistFrom) : `${someone.agent} ${someone.machine}`),
      agent: someone.agent,
      you: homeWords.you,
      plan: words.plan,
      waiting: words.waitingForYou,
    });
}

/** A specimen's folders: a few made up, the same on every machine. */
function specimenFolders(machine: string, path: string | null): Promise<Folders> {
  const home = "C:/Users/ada";
  const inside: Record<string, string[]> = {
    "": [home, "D:/"],
    [home]: [".cache", "code", "Documents", "Downloads"],
    [`${home}/code`]: ["fastctx", "notes", "playground"],
    "D:/": ["data", "models"],
  };
  const names = inside[path ?? ""] ?? [];
  const folders = names.map((name) => (path === null ? { name, path: name } : { name, path: `${path.replace(/\/$/, "")}/${name}`, hidden: name.startsWith(".") }));
  const parent = path === null || path === "D:/" ? null : path.slice(0, path.lastIndexOf("/")) || null;
  return new Promise((resolve) => setTimeout(() => resolve({ machine, path, parent, home, folders }), 280));
}

/** The projects a conversation can be in: those of the accounts it works
 *  for, wherever its agent lives. */
function townsFor(r: ResidentNow): { town: string; name: string }[] {
  const world = store.world.peek();
  if (!world) return [];
  const usable = new Set(groupsOf(world).filter((group) => residentIn(world, group, r)).flatMap((group) => group.towns));
  return world.towns.filter((town) => usable.has(town.town)).map((town) => ({ town: town.town, name: town.record.name }));
}

/** The machines page's drawing of `world`, as a picture on another page:
 *  nothing being added, framed or moved, `marked` circled. */
function stillScene(world: WorldNow, marked: string | null = null): MachineMapScene {
  const map = mapOf(world, english ? enMachines : zhMachines);
  return { ...map, adds: [], waiting: new Set(), selected: marked, fresh: new Set(), opening: new Set(), framed: [] };
}

function home(): Page {
  const lastVisit = live ? seen.read() : specimen!.lastVisit;
  // The drawing of the World; a machine on it opens on the machines page,
  // a hub on the account page, a box the machines page.
  const drawing = new MachineMap({
    words: english ? enMachines : zhMachines,
    storageKey: MAP_ORDER,
    still: true,
    event: (event) => {
      if (event.kind !== "select" || !event.key) return;
      const { key } = event;
      location.hash = key.startsWith("hub:")
        ? link({ kind: "account" })
        : key.startsWith("group:")
          ? link({ kind: "machines" })
          : key.startsWith("assist:")
            ? link({ kind: "machines", focus: key.slice("assist:".length) })
            : link({ kind: "machine", name: key.slice("m:".length) });
    },
  });
  const page = new HomePage({
    drawing: drawing.element,
    words: homeWords,
    lastVisit,
    link: talkLink,
    head: head(""),
    newTalk: () => beginTalk(),
    stopJob: live ? (job, machine) => stopJob(job, machine) : async () => {},
    updates: () => updateCard.open(),
  });
  let away: Away | null = live ? null : specimen!.away;
  // What happened while the reader was away is asked of every machine when
  // the page opens, and again whenever the present changes in a way that
  // leaves something to tell; one question at a time. Asked again, only
  // what came after the last reading began is read, and added to what was:
  // whole again where a machine did not answer, or a new one is there.
  let shape = "";
  let asking = false;
  let again = false;
  let heard: { events: Map<string, SinceEvent>; machines: string; from: Date } | null = null;
  const ask = async (): Promise<void> => {
    if (!lastVisit) return;
    if (asking) {
      again = true;
      return;
    }
    asking = true;
    try {
      const known = heard;
      const answer = await since(known?.from ?? lastVisit, null);
      const answered = answer.machines.flatMap((machine) => (machine.kind === "answered" ? [machine.reply] : []));
      const machines = answer.machines.map((machine) => (machine.kind === "answered" ? machine.reply.machine : machine.machine)).sort().join(" ");
      const events = new Map(known && known.machines === machines ? known.events : []);
      for (const event of answer.events) events.set(event.id, event);
      const whole = answered.length === answer.machines.length && (!known || known.machines === machines);
      const began = Math.min(...answered.map((reply) => Date.parse(reply.read_started_at)));
      heard = whole && Number.isFinite(began) ? { events, machines, from: new Date(Math.max(lastVisit.getTime(), began - 2000)) } : null;
      if (known && known.machines !== machines) again = true;
      const read = happeningsOf({ ...answer, events: [...events.values()].sort((a, b) => Date.parse(a.at) - Date.parse(b.at)) });
      away = { happenings: read.happenings, unasked: read.unasked, trouble: null };
    } catch (error) {
      away = { happenings: away?.happenings ?? [], unasked: [], trouble: String(error) };
    }
    asking = false;
    const world = store.world.peek();
    if (world) page.update(stateOf(world, away), store.clock.peek());
    if (again) {
      again = false;
      void ask();
    }
  };
  const stop = effect(() => {
    const world = store.world.get();
    const trouble = store.trouble.get();
    const now = store.clock.get();
    if (world) {
      page.update(stateOf(world, away), now);
      // A computer in no network is the only machine: there is nothing to
      // draw, and nothing on the drawing to open.
      const alone = inNoNetwork(world);
      page.showDrawing(!alone);
      if (!alone) drawing.update(stillScene(world));
    }
    if (live && world) {
      const next = shapeOf(world);
      if (next !== shape) {
        shape = next;
        void ask();
      }
    }
    if (trouble) page.unreachable(trouble, now, oldWorld.get());
    if (live && document.visibilityState === "visible" && world) seen.now();
  });
  return {
    element: page.element,
    title: homeWords.world,
    leave() {
      stop();
      drawing.dispose();
      if (live) seen.now();
    },
  };
}

/** The watchers last listed anywhere, by id: what a watcher's page draws
 *  until its own record is read. */
const knownSentinels = new Map<string, SentinelSummary>();

function remembered(one: SentinelSummary): SentinelSummary {
  knownSentinels.set(one.definition.id, one);
  return one;
}

/** A watcher as a row among a conversation's jobs. */
function sentinelRow(one: SentinelSummary): PanelJob {
  return {
    job: one.definition.id,
    machine: one.definition.home,
    started_at: "",
    command: one.definition.condition || one.plan,
    output: "",
    sentinel: {
      phase: words.sentinelPhase(one.phase),
      plan: one.plan,
      seen: one.latest?.text ?? one.reason,
      wakes: one.definition.at ?? [],
      generation: one.definition.generation,
    },
  };
}

/** A watcher's own page, from its row. */
function watchLink(job: PanelJob): string {
  return link({ kind: "sentinel", home: job.machine, id: job.job, generation: job.sentinel?.generation ?? 1 });
}

/** A watcher's own page: its record read from the machine it lives on, or
 *  the specimen's. */
function sentinelPage(at: Extract<Place, { kind: "sentinel" }>): Page {
  const { home, id, generation } = at;
  const own = english ? enSentinel : zhSentinel;
  return deferredPage(own.title, async () => {
    const { SentinelPage } = await import("./sentinel/page");
    const found = params.has("found");
    return new SentinelPage({
      words: own,
      talkWords: words,
      english,
      here: (live ? store.world.peek()?.here : specimen!.world.here) ?? "",
      head,
      sentinel: { id, home, generation },
      local: () => live && localHome(store.whole.peek(), home),
      known: knownSentinels.get(id) ?? null,
      read: (held) =>
        live
          ? sentinelRecord(id, home, generation, held)
          : new Promise((resolve) => setTimeout(() => resolve(specimenWatcherRecord(english, Date.now(), id, found)), 300)),
      withdraw: live ? () => sentinelStop(id, home) : async () => {},
      confirm: accountConfirm,
      form: (machine) => {
        const world = live ? store.world.peek() : specimen!.world;
        const known = world ? machinesOf(world).find((one) => one.name === machine || one.written === machine) : undefined;
        return known?.facts.Ok?.form ?? "desktop";
      },
      lines: live ? (machine, path, decoding) => RemoteLines.open(machine, path, decoding) : async (_machine, path) => specimenLines(path),
      now: () => Date.now(),
      detail: (error) => whyOf(error),
    });
  });
}

/** Every watcher of the user's accounts, read from the machines they live
 *  on, or the specimen's. */
function sentinelsPage(): Page {
  const own = english ? enSentinel : zhSentinel;
  return deferredPage(own.overview.title, async () => {
    const { SentinelOverviewPage } = await import("./sentinel/overview");
    return new SentinelOverviewPage({
      words: own,
      talkWords: words,
      english,
      head,
      ...(live ? { follow: (read: () => Promise<void>) => followAll(store.world, "sentinels", SENTINELS, read, 60_000) } : {}),
      read: () =>
        live
          ? sentinelOverview().then((overview) => {
              for (const one of overview.watched) remembered(one.summary);
              return overview;
            })
          : new Promise((resolve) => setTimeout(() => resolve(specimenWatchersOverview(english, Date.now())), 200)),
      link: (one) => link({ kind: "sentinel", home: one.summary.definition.home, id: one.summary.definition.id, generation: one.summary.definition.generation }),
      form: (machine) => {
        const world = live ? store.world.peek() : specimen!.world;
        const known = world ? machinesOf(world).find((one) => one.name === machine || one.written === machine) : undefined;
        return known?.facts.Ok?.form ?? "desktop";
      },
      now: () => Date.now(),
      detail: (error) => whyOf(error),
    });
  });
}

/** Forks made in the specimen, by key: each holds what its conversation
 *  held up to the turn it was made from, then the point it was made at. */
const specimenForks = new Map<string, Specimen>();

/** A fork of a specimen conversation up to `through`, or all of it: listed
 *  beside the one it came from and marked as a fork, as the World lists one. */
function specimenFork(source: Address, sample: Specimen, through: string | null): Address {
  const address = { resident: `fork-${specimenForks.size + 1}`, machine: source.machine };
  const last = through ? sample.events.map((event) => ("turn" in event ? event.turn : null)).lastIndexOf(through) : -1;
  const at = new Date().toISOString();
  const events: SessionEvent[] = [
    ...sample.events.slice(0, last >= 0 ? last + 1 : sample.events.length),
    { at, event: "changed", turn: null, change: { kind: "forked", source, thread: "specimen", through } },
  ];
  specimenForks.set(talkKey(address), { title: sample.title, agent: sample.agent, resident: address.resident, machine: sample.machine, model: sample.model, town: sample.town, here: sample.here, events });
  const known = residentAt(specimen!.world, source);
  if (known) {
    const fork: ResidentNow = {
      ...known,
      about: { ...known.about, id: address.resident, forked_from: source, born_at: at },
      now: known.now ? { ...known.now, activity: "idle", turn: null, waiting_for_user: false, since: at, title: titleOf(known) } : known.now,
    };
    specimen!.world = {
      ...specimen!.world,
      who: {
        ...specimen!.world.who,
        machines: specimen!.world.who.machines.map((machine) =>
          machine.kind === "answered" && machine.reply.residents.includes(known) ? { ...machine, reply: { ...machine.reply, residents: [fork, ...machine.reply.residents] } } : machine,
        ),
      },
    };
    void store.refresh();
  }
  return address;
}

function specimenTalk(address: Address): DeskTalk {
  const planSample = planSamples[params.get("plan") ?? "blog"] ?? planSamples.blog!;
  let queuedHere: PendingControl[] = [];
  let toldHere = 0;
  // The shared input kept in the page; `?queued` puts two in its queue.
  let shared: SpecimenComposer | null = null;
  // `?retrying=<ms>`: words sent at rest wait for a host that does not
  // start, and after the delay their node says so, as it does after a minute.
  // `?turnline=<n>`: they wait for room in their agent login instead, `n`
  // turns ahead of them. `?starting=<phase>[,<failures>]`: their host is
  // being started for them, twelve seconds in, after `failures` failed tries.
  const [startPhase, startFailures] = (params.get("starting") ?? "").split(",");
  const retrying = params.has("retrying")
    ? (id: string) =>
        setTimeout(() => {
          const reason =
            sample.agent === "claude"
              ? `Claude Code is not installed on ${sample.machine}: no claude command`
              : "Codex is not installed on this machine: neither the ChatGPT desktop app nor a codex command was found";
          conversation.now(false, null, [{ id, state: "handing", host_retry: { since: new Date(Date.now() - 60_000).toISOString(), reason } }]);
          page.update();
        }, Number(params.get("retrying") || 1500))
    : params.has("turnline")
      ? (id: string) =>
          setTimeout(() => {
            conversation.now(false, null, [{ id, state: "handing", queued: Number(params.get("turnline") || 2) }]);
            page.update();
          }, 300)
      : params.has("starting")
        ? (id: string) =>
            setTimeout(() => {
              const failures = Number(startFailures) || 0;
              const reason =
                sample.agent === "claude" ? `Claude Code exited before its session registered: exit status 1` : "the Codex app-server stopped while resuming the thread";
              const starting = { since: new Date(Date.now() - 12_000).toISOString(), phase: startPhase || "launching", ...(failures ? { failures, reason } : {}) };
              conversation.now(false, null, [{ id, state: "handing", starting }]);
              page.update();
            }, 300)
        : undefined;
  // `?slow=<taken>,<heard>[,<sent>]` (milliseconds): its node is far away
  // and busy, as `SpecimenSlowness` says.
  const [taken, heard, sentAfter] = (params.get("slow") ?? "").split(",").map(Number);
  const slow = params.has("slow") ? { taken: taken || 1500, heard: heard || 6000, ...(sentAfter ? { sent: sentAfter } : {}) } : undefined;
  const sharedInput = () =>
    (shared ??= specimenComposer(address, () => conversation.turning(), params.has("queued") ? (english ? ["Then run the overflow test on lab", "And write the result into the journal"] : ["然后在 lab 上跑溢出测试", "再把结果写进手记"]) : [], retrying, slow));
  const name = address.resident;
  const sample: Specimen & { later?: SessionEvent[]; rate?: number; timed?: boolean } = specimenForks.get(talkKey(address)) ?? (name.startsWith("stream")
    ? streamSpecimen(params)
    : name.endsWith("-ag3nts")
    ? agentsSpecimen(name.startsWith("codex") ? "codex" : "claude")
    : (specimens[name === "codex-a51c" ? "asking" : name === "claude-5teps" ? "steps" : name === "trips-1" ? "trips" : name === "deeds-1" ? "deeds" : name === "claude-t0ur" ? "tour" : name === "claude-c0ntrols" ? "controls" : name === "claude-g0al" ? "goaling" : name === "claude-v01c" ? "voice" : name === "codex-91c0" ? "colleague" : name === "codex-order" ? "interruptions" : name.startsWith("codex") ? "codex" : "claude"] ?? specimens.claude!)());
  const conversation = new Conversation();
  conversation.thoughtWords = sample.agent !== "codex";
  // A specimen keeps its whole history as a shell would, and its page holds
  // the latest part of it (`specimen/transcript.ts`).
  const kept = new LocalTranscript(sample.events, Number(params.get("partDelay") ?? 30));
  const seed = seeds.get(talkKey(address));
  seeds.delete(talkKey(address));
  if (seed) conversation.sending(seed.text, sample.here, seed.attached);
  // `?answer`: the specimen agent answers what is sent to it.
  if (params.has("answer")) {
    const sending = conversation.sending.bind(conversation);
    let turns = 0;
    conversation.sending = (text, here, attached) => {
      const key = sending(text, here, attached);
      turns += 1;
      // The pictures sent come back kept, by the digests they went with.
      const came = (attached ?? []).flatMap((one, at): Attachment[] =>
        one.image && one.digest
          ? [{ id: `answer-${turns}-${at}`, name: one.name, media_type: "image/png", size: one.size ?? 0, sha256: one.digest, owner: address, town: null, path: `C:/Users/me/.fastctx/attachments/${one.name}` }]
          : [],
      );
      playTimed(answering(text, `answer-${turns}`, came), (event) => {
        conversation.happened(kept.add(event), event);
        page.update();
        return true;
      });
      return key;
    };
  }
  const known = residentsOf(specimen!.world).find((r) => r.about.id === address.resident && r.about.machine === address.machine);
  const page: ConversationPage = new ConversationPage({
    words,
    here: sample.here,
    someone: {
      agent: sample.agent === "claude" ? "Claude" : "Codex",
      machine: sample.machine,
      model: sample.model,
      project: sample.town,
      heldByWorld: true,
    },
    head,
    link: talkLink,
    named: talkNamed,
    listedTitle: () => listedTitle(address),
    toSource: (source, turn) => desk().toSource(address, source, turn),
    conversation,
    side: withFiles(specimenSide(sideWords, planWords, { ...planSample, facts: (id) => planSample.facts[id] ?? null }, english, {
      self: address,
      goal: params.get("goal"),
      history: sideHistory(address, known ? known.town : sample.town),
      where: () => whereOf(specimen!.world, address, (name) => link({ kind: "machine", name })),
    })),
    filesLink: (machine, path) => link({ kind: "files", machine, path, tab: null }),
    opening: { open: notLive, reveal: notLive },
    pictures: {
      thumbnail: async (_machine, path, max) => {
        if (path.includes("/deleted/")) throw new Error("No such file or directory (os error 2)");
        return specimenPicture(path, max);
      },
      // `?pictureDelay=MS`: a picture the user sent takes that long to come,
      // for looking at its frame while it waits; `?pictureDelay=never`, it
      // cannot be had.
      attachmentThumbnail: async (attachment, max) => {
        const delay = params.get("pictureDelay");
        if (delay === "never") throw new Error("the computer keeping it is off");
        if (delay) await new Promise((resolve) => setTimeout(resolve, Number(delay)));
        return specimenPicture("path" in attachment ? attachment.name : "picture", max);
      },
      original: async (picture) => (await fetch(specimenPicture(picture.path ?? picture.name, 2400))).blob(),
      save: async () => true,
    },
    controls: {
      words: composerWords,
      // A compaction asked for here waits for a turn's end, as one asked
      // mid-turn does, so its line above the input can be looked at.
      offers: async () => ({ ...(sample.agent === "claude" ? specimenClaudeOffers : specimenOffers), control_queue: true, controls_told: true, pending_controls: queuedHere }),
      control: async (what) => {
        if (what.do === "cancel_control") {
          queuedHere = queuedHere.filter((row) => row.id !== what.id);
          shared?.forget(what.id);
          return { kind: "done", said: null };
        }
        const name = what.do === "command" ? what.name : what.do;
        // A fork is made after a moment, of what the specimen holds up to
        // the turn it is made from.
        if (what.do === "fork") {
          await new Promise((resolve) => setTimeout(resolve, 1600));
          return { kind: "forked", resident: specimenFork(address, sample, what.through) };
        }
        if (name === "compact" && conversation.turning()) {
          const id = `control-${Date.now()}-${queuedHere.length + 1}-0`;
          queuedHere = [...queuedHere, { id, control: what, at: new Date().toISOString(), state: "waiting" }];
          shared?.place(id);
          return { kind: "reported", said: "Waiting for the current turn to end.", queued: id };
        }
        // Told in the conversation as it begins and ends, as a node that
        // tells commands does: a compaction a moment later, `/goal` with an
        // answer to open, `/init` refused, `/fast` with a word of the World's.
        const row: PendingControl = { id: `control-${Date.now()}-${(toldHere += 1)}-0`, control: what, at: new Date().toISOString(), state: "running" };
        const tell = (next: PendingControl) =>
          feed?.({ at: new Date().toISOString(), event: "changed", turn: null, change: { kind: "metadata", metadata: { fastctx_control: next } as unknown as JsonValue } });
        tell(row);
        await new Promise((resolve) => setTimeout(resolve, name === "compact" ? 2500 : 1200));
        if (name === "init") {
          const error = "AGENTS.md could not be written: the specimen writes nothing";
          tell({ ...row, state: "failed", error });
          throw { message: error, code: "told" };
        }
        if (name === "compact") {
          const item = { id: `compact-${Date.now()}`, kind: "compaction" as const };
          feed?.({ at: new Date().toISOString(), event: "began", turn: "specimen-compact", item });
          feed?.({ at: new Date().toISOString(), event: "finished", turn: "specimen-compact", item });
        }
        const said =
          name === "goal"
            ? JSON.stringify({ goal: { objective: "Ship the overflow fix with its test", status: "active", tokens_used: 41230, started_at: "2026-10-21T09:12:00Z" } })
            : name === "fast"
              ? "Service tier priority saved for the next World turn."
              : null;
        const done: Controlled = { kind: "done", said };
        tell({ ...row, state: "completed", result: done });
        return done;
      },
      ...forkSeams(address),
      open: openOutside,
    },
    // A specimen carries nothing anywhere: an attachment arrives after a
    // moment, so the tray can be looked at.
    attach: {
      words: composerWords.attach,
      seam: {
        upload: (source, name, progress) =>
          new Promise((resolve) => {
            const size = source.kind === "bytes" ? source.file.size : 0;
            let sent = 0;
            const step = () => {
              sent = Math.min(size, sent + Math.max(1, size / 8));
              progress(sent);
              if (sent >= size) resolve({ specimen: name });
              else setTimeout(step, 120);
            };
            step();
          }),
      },
    },
    draftKey: `draft:${address.resident}@${address.machine}`,
    viewKey: `view:${address.resident}@${address.machine}`,
    composer: () => ComposerSession.open(address, { transport: sharedInput() }),
    files: { words: composerWords.files, find: specimenFiles },
    manage: talkManage(address, () => page, exported(conversation, { agent: sample.agent === "claude" ? "Claude" : "Codex", machine: sample.machine, model: sample.model, project: sample.town })),
    archive: talkArchive(address),
    send(text, attached) {
      conversation.sending(
        text,
        sample.here,
        attached.shown.map(({ name, size, image, preview }) => ({ name, size, image, preview })),
      );
      page.update();
    },
    // A specimen's agent never stops: two seconds after the stop, the
    // button offers to stop it again.
    stop: () => new Promise<boolean>(() => {}),
    stopJob: async () => {},
    jobOutput: async (job) => specimenOutput(job.command),
    watchLink,
    // `?slowlines=<ms>`: a file's lines come from a machine that takes that
    // long to answer.
    lines: async (machine, path) => {
      await new Promise((resolve) => setTimeout(resolve, Number(params.get("slowlines") ?? 0)));
      // What a call kept, else a file of the specimen machine's folders.
      try {
        return specimenLines(path);
      } catch (error) {
        try {
          return specimenFileLines(machine, path);
        } catch {
          throw error;
        }
      }
    },
    agentRecord: (agent) => specimenAgentRecord(agent),
    calls: (turn) => void openCalls(known?.about ?? { machine: address.machine, host: { agent: sample.agent } }, address, turn),
  });
  // What it started that still runs, as the specimen World lists it.
  // With `?sentinels`, the watchers the conversation left stand beside them.
  const watcherRows: PanelJob[] = params.has("sentinels")
    ? specimenWatchers(english, store.clock.peek().getTime(), params.has("found")).map((one) => sentinelRow(remembered(one)))
    : [];
  const runningJobs = effect(() => {
    const now = store.clock.get();
    page.running(
      [
        ...jobsOf(specimen!.world).filter((job) => {
          const owner = ownerResident(job.owner);
          return owner?.resident === address.resident && owner.machine === address.machine;
        }),
        ...watcherRows,
      ],
      now,
    );
  });
  let left = false;
  /** Hands the page one more event of the specimen's, once it reads them. */
  let feed: ((event: SessionEvent) => boolean) | null = null;
  if (params.has("live") && !sample.later) {
    let index = 0;
    const next = () => {
      const event = sample.events[index++];
      if (!event || left) return;
      conversation.event(event);
      page.update();
      setTimeout(next, event.event === "heard" ? 900 : 420);
    };
    next();
  } else if (params.has("timeline")) {
    // `?timeline=<address>`: a conversation's timeline, one event a line,
    // read as a shell reads one from the copy its computer holds; `hold`
    // keeps so many of its last events back, to come every `rate` ms as
    // the records a timeline gains, and with `fresh` as happening then.
    // `wholes=<address>` names the events it holds cut short, whole: each
    // is read after `wholeDelay` ms, or with `wholeFail` cannot be read.
    const wholes = params.has("wholes") ? fetch(params.get("wholes")!).then((answer) => answer.text()) : Promise.resolve(null);
    void Promise.all([fetch(params.get("timeline")!).then((answer) => answer.text()), wholes])
      .then(([text, whole]) => {
        const read = new LocalTimeline(timelineLines(text), Number(params.get("partDelay") ?? 2), Number(params.get("hold") ?? 0), params.has("fresh"));
        if (whole !== null) read.withWholes(whole, Number(params.get("wholeDelay") ?? 0), params.has("wholeFail"));
        if (left) return;
        conversation.openReplica(read.latest(), read);
        page.update({ read: true });
        const gain = () => {
          const record = left ? null : read.next();
          if (!record) return;
          conversation.records(read.generation, [record]);
          page.update();
          setTimeout(gain, Number(params.get("rate") ?? 400));
        };
        if (params.has("hold")) setTimeout(gain, Number(params.get("rate") ?? 400));
      });
  } else if (params.has("events")) {
    // `?events=<address>`: a conversation's events, one a line, read whole
    // as a shell would keep them, for looking at a real one.
    void fetch(params.get("events")!)
      .then((answer) => answer.text())
      .then((text) => {
        const events = text.split("\n").filter(Boolean).map((line) => JSON.parse(line) as SessionEvent);
        const read = new LocalTranscript(events, Number(params.get("partDelay") ?? 30));
        if (left) return;
        conversation.open(read.window(), read);
        page.update({ read: true });
      });
  } else {
    conversation.open(kept.window(), kept);
    page.update({ read: true });
    // What a made-to-measure specimen does next, each event its own task at
    // its rate, as a shell's channel hands them over.
    const take = (event: SessionEvent) => {
      if (left) return false;
      conversation.happened(kept.add(event), event);
      page.update();
      return true;
    };
    feed = take;
    if (sample.later?.length) {
      if (sample.timed) playTimed(sample.later, take);
      else playLater(sample.later, sample.rate ?? 0, take);
    }
  }
  // Archived from its "⋯", as a live page follows it.
  const following = effect(() => {
    const now = store.world.get();
    talkActs.changed.get();
    if (!left) {
      page.presence(presenceOf(now, address));
      page.paused(listedAt(now, address)?.paused ?? null);
    }
  });
  return {
    page,
    element: page.element,
    title: sample.title,
    suspend: () => page.suspend(),
    reach: (turn: string) => page.showTurn(turn),
    resume: () => page.resume(),
    leave() {
      left = true;
      runningJobs();
      following();
      page.leave();
    },
  };
}

/** For a conversation an agent of another's works in for the user: where
 *  its files other than images go, one of the user's own machines, as the
 *  World is now (`world-run.md`, 受协助的人附的文件). */
function assistantFiles(address: Address, nowhere: string): AssistantFiles {
  const assistant = () => {
    const world = store.world.peek();
    const known = residentAt(world, address);
    return known ? assistantOf(world, known) : null;
  };
  return {
    assisting: () => !!assistant(),
    place: () => {
      const one = assistant();
      return one ? fileHome(store.world.peek(), one.login) : null;
    },
    nowhere,
  };
}

/** Where a file this device attaches to `address` goes, when an agent of
 *  another's works there for the user; none for any other conversation. */
function filePlace(address: Address): FilePlace | null {
  const world = store.world.peek();
  const known = residentAt(world, address);
  const assistant = known ? assistantOf(world, known) : null;
  const filesOn = assistant ? fileHome(world, assistant.login) : null;
  return assistant && filesOn ? { account: { hub: assistant.login.hub, account: assistant.login.account }, filesOn } : null;
}

/** Who a resident is, as the World last listed it, removed or not; null
 *  while it is not listed yet. */
function someoneOf(world: ReturnType<typeof store.world.peek>, address: Address): Someone | null {
  // A machine away names its conversations as it last answered.
  const known = residentAt(world, address) ?? listedAt(world, address);
  if (!known) return null;
  const assistant = assistantOf(world, known);
  return {
    agent: agentName(known.about.host.agent),
    machine: address.machine,
    assistFrom: assistant ? (assistant.owner ?? assistant.machine) : assistedBy(world, known),
    model: known.about.model ?? null,
    project: known.town ? (world?.towns.find((t) => t.town === known.town)?.record.name ?? known.town) : null,
    heldByWorld: known.about.world_started,
  };
}

/** How the list names a conversation, and its family; one the list does
 *  not know goes by its id. */
function talkNamed(address: Address): { name: string; agent: "claude" | "codex" } {
  const world = live ? store.world.peek() : specimen!.world;
  const known = residentAt(world, address) ?? listedAt(world, address);
  const host = known?.about.host.agent ?? address.resident;
  return {
    name: (known && titleOf(known)) ?? (known ? agentName(known.about.host.agent) : address.resident),
    agent: /codex/i.test(host) ? "codex" : "claude",
  };
}

/** What the list calls a conversation, where it calls it anything. */
function listedTitle(address: Address): string | null {
  const world = live ? store.world.peek() : specimen!.world;
  const known = residentAt(world, address) ?? listedAt(world, address);
  return known ? titleOf(known) : null;
}

/** What a conversation's page tells the desk of a fork asked for in it:
 *  its place opens beside it at once, waits for the turn under way, closes
 *  where none came of it, and takes the fork once made. */
function forkSeams(address: Address) {
  return {
    forking: (through: string | null) => desk().forking(address, through),
    forkQueued: () => desk().forkQueued(address),
    forkFailed: () => desk().forkFailed(address),
    forked: (resident: Address) => {
      void store.refresh();
      desk().forked(address, resident);
    },
  };
}

/** A conversation's page. */
function liveTalk(address: Address): DeskTalk {
  const world = store.world.peek();
  const listed = someoneOf(world, address);
  const someone: Someone = listed ?? { agent: address.resident, machine: address.machine, model: null, project: null };
  // Codex's own app, editor or command line holds a conversation the user
  // opened there: the World cannot drive a goal in it.
  const known = residentAt(world, address);
  const features = accountFeatures.talk(store.whole.peek(), address);
  const noGoal = !features.goals || (!!known && /^codex/i.test(known.about.host.agent) && !known.about.world_started);
  // The history its side shows follows its project and whether history is
  // on for it: either changing, the conversation is drawn anew.
  const historyOf = (now: WorldNow | null) => {
    const town = residentAt(now, address)?.town ?? listedAt(now, address)?.town ?? null;
    return { town, shown: !!sideHistory(address, town) };
  };
  const historyWas = historyOf(world);
  const ownHistory = sideHistory(address, historyWas.town);
  const here = world?.here ?? null;
  const conversation = new Conversation();
  // The agent by its name, or, not yet listed, its resident's id.
  conversation.thoughtWords = !/^codex/i.test(someone.agent);
  // A conversation just begun here opens with its first words on their way.
  const seed = seeds.get(talkKey(address));
  seeds.delete(talkKey(address));
  // The World answered for them as it opened the conversation, under the id
  // their record carries; without one they are known by their words.
  if (seed) conversation.named(conversation.sending(seed.text, here, seed.attached), seed.delivery ?? null);
  // Names of files for an `@`, on the agent's machine, in its places.
  const search = new FileSearch(address.machine, address.resident);
  const page: ConversationPage = new ConversationPage({
    words,
    here: here ?? "",
    someone,
    head,
    link: talkLink,
    named: talkNamed,
    listedTitle: () => listedTitle(address),
    toSource: (source, turn) => desk().toSource(address, source, turn),
    conversation,
    side: withFiles(liveSide({
      words: sideWords,
      planWords,
      store,
      address,
      noGoal,
      history: ownHistory,
      took: (ms) => words.took(ms),
      openId: (id) => openWorldId(id),
      machineLink: (name) => link({ kind: "machine", name }),
      reveal: onComputer() ? reveal : undefined,
      servers: async (hub, account) => {
        const reply = await profileCalls.mcp(hub, account, { do: "list" });
        return reply.reply === "listed" ? reply.servers.filter((one) => one.server.kind !== "unknown").map((one) => one.name) : [];
      },
      mcpOff: async (off) => {
        if (!live) throw new Error("not in the shell");
        await manageResident(address, { do: "mcp", off });
      },
    })),
    filesLink: (machine, path) => link({ kind: "files", machine, path, tab: null }),
    controls: {
      words: composerWords,
      offers: () => offers(address),
      control: (what) => control(address, what),
      ...forkSeams(address),
      open: openOutside,
    },
    draftKey: `draft:${address.resident}@${address.machine}`,
    viewKey: `view:${address.resident}@${address.machine}`,
    composer: () => ComposerSession.open(address),
    // A file elsewhere is brought to this device first; one here opens
    // where it is. A program is not run at a click: the user chooses.
    opening: {
      open: async (machine, path, held) => openFile(await fetchFile(machine, path, held)),
      openAttachment: async (attachment, held) => openFile((await fetchAttachment(attachment, held)).path),
      reveal: onComputer() ? reveal : undefined,
    },
    pictures: {
      thumbnail: async (machine, path, max) => thumbnailUrl(await thumbnail(machine, path, max)),
      attachmentThumbnail: async (attachment, max) => thumbnailUrl(await attachmentThumbnail(attachment, max)),
      // A file the user sent is its original, brought to this computer and
      // read whole here; where it cannot be (a phone, or one only its host's
      // record holds), the largest picture its machine makes of it.
      original: async (picture, max, held) => {
        if (picture.attachment) {
          // A computer that is a device of a network, not a machine of its
          // own, cannot read its own files this way: the picture is asked.
          const whole = onComputer() && here
            ? await fetchAttachment(picture.attachment, held)
                .then((fetched) => (fetched.source === "original" ? readBytes(here, fetched.path, held) : null))
                .catch(() => null)
            : null;
          if (whole) return new Blob([Uint8Array.from(atob(whole.base64), (char) => char.charCodeAt(0))]);
          return blobOf(await attachmentThumbnail(picture.attachment, Math.max(max, WHOLE_PICTURE)));
        }
        const read = await readBytes(picture.machine, picture.path!, held);
        return new Blob([Uint8Array.from(atob(read.base64), (char) => char.charCodeAt(0))]);
      },
      save: async (picture, held) =>
        savedOf(await saveAs(picture.attachment ? (await fetchAttachment(picture.attachment, held)).path : await fetchFile(picture.machine, picture.path!, held), picture.name)),
      reveal: onComputer() ? reveal : undefined,
    },
    files: {
      words: composerWords.files,
      find: (query) => search.find(query).then((files) => files.map((file) => ({ path: file.path, relative: file.relative }))),
      nowhere: () => {
        const now = store.world.peek();
        const known = residentsOf(now).find((r) => sameAddress(addressOf(r), address));
        if (!known) return null;
        if (!known.town) return "outside";
        const record = now?.towns.find((t) => t.town === known.town)?.record;
        return record && !record.places.some((place) => place.machine === address.machine) ? "unlisted" : null;
      },
    },
    attach: {
      words: composerWords.attach,
      filesOn: assistantFiles(address, composerWords.attach.imagesOnly),
      seam: {
        upload: async (source, _name, progress) => {
          const target: UploadTarget = { kind: "resident", resident: address.resident };
          const place = filePlace(address);
          if (source.kind === "path") return uploadPath(address.machine, target, source.path, progress, place);
          const done = await uploadBytes(address.machine, target, source.file, place);
          progress(source.file.size);
          return done;
        },
      },
      drops: windowDrops,
    },
    manage: talkManage(address, () => page, exported(conversation, someone)),
    archive: talkArchive(address),
    send(text, attached) {
      const key = conversation.sending(
        text,
        here,
        attached.shown.map(({ name, size, image, preview }) => ({ name, size, image, preview })),
      );
      page.update();
      // Words with no answer are said again under the same id until one
      // comes: they go in once (`world-network.md`, 断开不是结束). Words
      // that did not go, or had no answer within two minutes, can be sent
      // again under the same id or taken away (`Fold.settles`).
      const id = crypto.randomUUID();
      return new Promise<Sent>((done) => {
        let asked: Asked<Awaited<ReturnType<typeof talk>>> | null = null;
        const go = () => {
          asked?.stop();
          const sending = untilAnswered(
            () => talk(address, text, attached.refs as Attachment[], attached.filesOn ?? null, id),
            (why) => {
              conversation.sent(key, { state: "waiting", why });
              page.update();
            },
            address.machine,
            (why) => {
              conversation.sent(key, { state: "unknown", why });
              page.update();
            },
          );
          asked = sending;
          sending.answered.then(
            ({ to, landed, delivery }) => {
              conversation.settles(key, null);
              conversation.named(key, delivery ?? null);
              // Words in a turn take their place when the session hears
              // them; words in no turn yet say where they are.
              if (standsUnder(landed, someone.heldByWorld === true)) {
                const why = "why" in landed ? landed.why : null;
                conversation.sent(key, { state: "landed", how: landed.kind, machine: to.machine, why });
              }
              page.update();
              // A turn whose end this conversation will not see leaves
              // nothing for words queued after these to wait on.
              done(landed.kind === "uncertain" || (landed.kind === "waiting" && !landed.answered) ? "unseen" : "turn");
            },
            (error: unknown) => {
              conversation.sent(key, { state: "failed", why: whyOf(error) });
              page.update();
              done("failed");
            },
          );
        };
        conversation.settles(key, {
          again: () => {
            conversation.sent(key, { state: "going" });
            page.update();
            go();
          },
          remove: () => {
            asked?.stop();
            conversation.unsend(key);
            page.update();
            done("failed");
          },
        });
        go();
      });
    },
    stop: (turn, words) => stop(address, turn, words),
    // A sentinel's row withdraws it, then the list is asked again.
    stopJob: (job, machine) => (sentinelRows.peek().some((row) => row.job === job) ? sentinelStop(job, machine).then(async () => { await readSentinels(); }) : stopJob(job, machine)),
    jobOutput: (job) => RemoteLines.open(job.machine, job.output, { kind: "output", job: job.job }),
    watchLink,
    lines: (machine, path, decoding) => RemoteLines.open(machine, path, decoding),
    agentRecord: (agent) => agentActivity(address, agent),
    calls: (turn) => {
      const about = residentAt(store.world.peek(), address)?.about;
      if (about) void openCalls(about, address, turn);
    },
  });
  let left = false;
  // The sentinels it left, as rows beside its jobs; the goal's own sentinel
  // goes with the goal and is not withdrawn by hand.
  const sentinelRows = signal<PanelJob[]>([]);
  // One question at a time: one asked for while a reading is on its way,
  // which may have read before what moved it, is asked once that one
  // answers, and the later answers both.
  let sentinelReading: Promise<boolean> | null = null;
  let sentinelAgain = false;
  const readSentinelsOnce = (): Promise<boolean> =>
    (accountFeatures.talk(store.whole.peek(), address).sentinels
      ? sentinelList(address, (() => { const account = featureAccount(store.whole.peek(), address); return account ? { hub: account.hubName, account: account.account } : undefined; })())
      : Promise.resolve([]))
      .then(
        (listed) => {
          if (!left) sentinelRows.set(listed.filter((one) => one.definition.kind !== "goal").map((one) => sentinelRow(remembered(one))));
          return true;
        },
        // A home that cannot be asked now keeps the rows last seen.
        () => false,
      );
  const readSentinels = (): Promise<boolean> => {
    if (sentinelReading) {
      sentinelAgain = true;
      return sentinelReading;
    }
    // Begun after it is kept, so even one that fails at once lets go.
    const reading = Promise.resolve().then(async () => {
      let read = false;
      try {
        do {
          sentinelAgain = false;
          read = await readSentinelsOnce();
        } while (sentinelAgain && !left);
      } finally {
        // Let go as the last look at `sentinelAgain` is taken, so a question
        // after it begins a reading of its own.
        sentinelReading = null;
      }
      return read;
    });
    sentinelReading = reading;
    return reading;
  };
  // What it started that still runs, as the World last answered, and the
  // sentinels it left.
  const running = effect(() => {
    const world = store.world.get();
    const now = store.clock.get();
    const jobs = jobsOf(world).filter((job) => {
      const owner = ownerResident(job.owner);
      return owner?.resident === address.resident && owner.machine === address.machine;
    });
    page.running([...jobs, ...sentinelRows.get()], now);
  });
  // The sentinels are read as the page opens, after one is withdrawn, and
  // as they change: their records here, or what a home's number tells of
  // them there (`app/numbers.ts`); a home that tells none, every half minute.
  const stopSentinels = features.sentinels ? followAll(store.world, "sentinels", SENTINELS, async () => { if (!await readSentinels()) throw new Error("the sentinel list did not answer"); }, 30_000) : () => {};
  // The conversation as the World's watch reads it (`conversation/source.ts`):
  // the page holds its latest part and reads the rest as the reader comes to
  // it; what is new is shown at once. When the host replaced or removed
  // turns, or what came does not follow what is held, all of it is read
  // again.
  // Whether its machine tells what holds of it now (`Fold.now`): one too old
  // to is followed by the World's listing of it instead, once the page has
  // heard nothing for a while.
  let nowTold = false;
  let heardAt = Date.now();
  // The page checks what it shows against its records whenever the
  // conversation rests (`self-check.ts`); where the shell can keep what the
  // page was given, it is recorded for that.
  const keep = onComputer() ? conversationCheckKeep : null;
  const tape = keep ? new Tape() : undefined;
  const checks = new SelfChecks(address, conversation, tape ?? null, keep);
  const reading = watched.open(address, {
    window: (window, parts) => page.reopened(() => conversation.open(window, parts)),
    extended: (start, events) => {
      if (!conversation.extended(start, events)) reading.again();
      page.update({ read: true });
    },
    rebased: (generation, offset, turnsAdded) => {
      conversation.rebased(generation, offset, turnsAdded);
      page.update({ read: true });
    },
    replica: (part, parts) => {
      page.reopened(() => conversation.openReplica(part, parts));
      checks.poke();
    },
    preview: (part) => page.reopened(() => conversation.openReplica(part, null)),
    attached: (parts) => {
      conversation.attachReplicaSource(parts);
      page.update();
    },
    dropPreview: () => {
      conversation.openReplica({ generation: 0, events: [], older: null, newer: null, preparing: false }, null);
      page.update({ read: true });
    },
    records: (generation, records) => {
      heardAt = Date.now();
      conversation.records(generation, records);
      page.update();
      checks.poke();
    },
    preparing: (preparing) => {
      conversation.prepares(preparing);
      page.update();
    },
    waiting: (events) => {
      conversation.waits(events);
      page.update();
    },
    asked: (event) => {
      heardAt = Date.now();
      conversation.asked(event);
      page.update();
    },
    live: (event) => {
      heardAt = Date.now();
      conversation.ahead(event);
      page.update();
      checks.poke();
    },
    happened: (at, event) => {
      heardAt = Date.now();
      if (!conversation.happened(at, event) || conversation.stale) reading.again();
      page.update();
    },
    interrupted: (why, since) => {
      // What the host's own agents did while it was broken is not told
      // again: each is read from its own record from here.
      conversation.broke();
      page.broken(why, since);
    },
    resumed: () => page.resumed(),
    ended: (why) => {
      page.lost(why);
      page.update();
    },
    refused: (why) => {
      forgetCollaborations(store, address);
      page.refused(why);
      page.update();
    },
    now: (busy, turn, kept, halted) => {
      nowTold = true;
      conversation.now(busy, turn, kept, halted);
      page.update();
      checks.poke();
    },
    deleted: () => gone(),
  }, tape);
  // Deleted, as its machine answers: nothing of it is watched any more, and
  // its page is kept no longer than it is in view.
  let deleted = false;
  const gone = () => {
    if (deleted) return;
    deleted = true;
    reading.close();
    forgetCollaborations(store, address);
    page.presence("deleted");
    letGo(address);
    keptTalks.gone(talkKey(address));
  };
  // Opened before the World first answered, as from a notification at
  // start: built again once it has, to name the agent and its project.
  // Otherwise the World's listing of it is followed in place, without
  // reading the conversation again: named once listed, as one just started;
  // its project and model as they change; asleep or not.
  let shown = listed;
  let renewing = false;
  const named = !world
    ? effect(() => {
        if (!store.world.get()) return;
        queueMicrotask(() => {
          if (left) return;
          keptTalks.drop(talkKey(address));
          desk().renew(address);
        });
      })
    : effect(() => {
        const now = store.world.get();
        talkActs.changed.get();
        if (!left) {
          const presence = deleted ? "deleted" : presenceOf(now, address);
          if (presence === "away" || presence === "deleted") reading.hidePreview?.();
          page.presence(presence);
          page.paused(listedAt(now, address)?.paused ?? null);
        }
        const known = residentAt(now, address);
        reading.recheck?.(known ? lookRevision(now, address.machine) : null);
        const who = someoneOf(now, address);
        if (
          !left &&
          !nowTold &&
          known?.now &&
          known.now.activity !== "busy" &&
          !known.now.turn &&
          conversation.busy() &&
          Date.now() - heardAt > QUIET_BEFORE_LISTED
        ) {
          conversation.now(false, null, []);
          page.update();
        }
        if (!known || !who || left) return;
        const history = historyOf(now);
        store.clock.get();
        const currentFeatures = accountFeatures.talk(store.whole.get(), address);
        const featuresChanged = !!currentFeatures.goals !== !!features.goals || !!currentFeatures.sentinels !== !!features.sentinels;
        if (!renewing && (featuresChanged || history.town !== historyWas.town || history.shown !== historyWas.shown)) {
          renewing = true;
          queueMicrotask(() => {
            if (left) return;
            keptTalks.drop(talkKey(address));
            desk().renew(address);
          });
          return;
        }
        if (shown && who.agent === shown.agent && who.project === shown.project && who.model === shown.model) return;
        shown = who;
        page.identify(who);
      });
  return {
    page,
    element: page.element,
    title: `${someone.agent} ${someone.machine}`,
    suspend: () => page.suspend(),
    reach: (turn: string) => page.showTurn(turn),
    resume: () => page.resume(),
    leave() {
      left = true;
      named();
      running();
      stopSentinels();
      checks.stop();
      page.leave();
      search.close();
      reading.close();
    },
  };
}

/** Opens what one of the world's ids names: a conversation, or a job's
 *  output on its machine. */
function openWorldId(id: string): void {
  const world = store.world.peek();
  const resident = residentsOf(world).find((r) => r.about.id === id);
  if (resident) {
    location.hash = talkLink(addressOf(resident));
    return;
  }
  const job = jobsOf(world).find((one) => one.job === id);
  if (job) location.hash = fileLink(job.machine, job.output, true);
}

/** How long a page whose machine does not tell what holds of it now hears
 *  nothing before it holds to the World's listing instead. */
const QUIET_BEFORE_LISTED = 10_000;
/** The longer side asked of a sent picture's machine when its original
 *  cannot be read whole here: as large as pictures are. */
const WHOLE_PICTURE = 8192;

/** The conversations looked at last, alive (`conversation/kept.ts`). */
const keptTalks = new KeptPages<DeskTalk>();

/** The conversations shown side by side (`desk/desk.ts`), made when first
 *  shown. */
let theDesk: Desk | null = null;
function desk(): Desk {
  return (theDesk ??= new Desk({
    words: english ? enDesk : zhDesk,
    side: sideWords,
    take: (address) => keptTalks.take(talkKey(address), () => (live ? liveTalk(address) : specimenTalk(address))),
    release: (address) => keptTalks.release(talkKey(address)),
    // The address follows the one in focus: in place on the desk, as a step
    // of its own where the desk was not shown.
    focused: (address) => {
      if (place.kind === "talk") replacePlace(talkLink(address));
      else location.hash = talkLink(address);
    },
    go: (address) => {
      location.hash = talkLink(address);
    },
    named: talkNamed,
  }));
}

/** Opens a conversation side by side with those shown (`desk/desk.ts`),
 *  as its menu, a press with Ctrl or ⌘ held, or the middle button asks. */
function openBeside(address: Address): void {
  desk().open(address);
}

/** A turn to bring into view as its conversation is shown. */
let turnWanted: { key: string; turn: string } | null = null;

/** Opens a conversation at one of its turns: a request's, from its
 *  login's usage. */
function openTurn(address: Address, turn: string | null): void {
  turnWanted = turn ? { key: talkKey(address), turn } : null;
  location.hash = talkLink(address);
}

/** One turn's requests, on the usage page of the login its conversation
 *  works in: the default one's folder as that machine's logins were last
 *  read, or read now. */
async function openCalls(about: { machine: string; host: { agent: string }; home?: string | undefined }, address: Address, turn: string): Promise<void> {
  const agent = about.host.agent;
  if (agent !== "claude" && agent !== "codex" && agent !== "antigravity") return;
  const machine = about.machine;
  const sideOf = (logins: MachineLogins | null) => (agent === "antigravity" ? logins?.others?.[agent] : logins?.[agent]);
  const defaultOf = (logins: MachineLogins | null) => sideOf(logins)?.listed.find((login) => login.default)?.dir ?? null;
  let dir = about.home ?? defaultOf(keptRecord(machine));
  if (!dir) {
    const read = await (live ? agentLogins(machine) : specimenLoginsRead(machine)).catch(() => null);
    const heard = read?.machines.find((one) => one.kind === "answered" && one.logins.machine === machine);
    dir = heard?.kind === "answered" ? defaultOf(heard.logins) : null;
  }
  if (dir) location.hash = link({ kind: "usage", machine, agent, dir, turn: { conversation: address.resident, turn } });
}
const talkKey = (address: Address) => `${address.resident}@${address.machine}`;

function projectPage(town: string): Page {
  const page = new ProjectPage({
    words: projectWords,
    home: homeWords,
    someone: (r) => someoneSaid(r, homeWords),
    town,
    head,
    newTalk: shellWords.newTalk,
    edit: shellWords.edit,
    begin: (town) => beginTalk(town),
    revise: (town, record) => projectForm.open({ town, record }),
    link: talkLink,
    history: {
      words: historyWords,
      link: (town, name) => link({ kind: "history", town, name }),
      write: (town) => historyForm.open({ kind: "project", project: town }),
      writer: (author) => historyWriter(author).name,
    },
    machineLink: (name) => link({ kind: "machine", name }),
    senseLink: (one) => link({ kind: "sentinel", home: one.definition.home, id: one.definition.id, generation: one.definition.generation }),
    phase: (phase) => words.sentinelPhase(phase),
    more: {
      label: projectActsWords.more,
      shown: (town) => projectActs.acts(town).length > 0,
      open: (town, name, anchor) => projectActs.open(town, name, anchor),
      sharedBy: (town) => {
        const owner = projectActs.sharedBy(town);
        return owner ? projectActsWords.sharedBy(owner) : null;
      },
    },
  });
  // Its history: the catalog as it stands, then as anyone writes to it.
  let historyLeft = false;
  let historyWatch: number | null = null;
  const followHistory = async () => {
    const scope: HistoryScope = { kind: "project", project: town };
    if (!historyForProject(store.world.peek(), town, live)) return page.showHistory(null);
    if (!live) return page.showHistory(specimenHistory(scope, specimen!.now));
    try {
      const id = await historySeam.watch(scope, (catalog) => {
        if (!historyLeft) page.showHistory(catalog);
      });
      if (historyLeft) void unwatch(id);
      else historyWatch = id;
    } catch {
      // A World without the watch still answers a single read.
      await historySeam.catalog(scope).then(
        (catalog) => !historyLeft && page.showHistory(catalog),
        () => !historyLeft && page.showHistory(null),
      );
    }
  };
  void followHistory();
  if (!live) {
    const map = specimenMap();
    page.showPlans(specimenHubPlans());
    if (PREVIEW) page.showSenses(specimenHubSenses().map(remembered));
    page.update(map, { machine: specimen!.world.here, scope: { kind: "town", town, record: null }, machines: specimen!.world.who.machines.map((machine) => machine.kind === "answered" ? { ...machine, reply: { ...machine.reply, residents: machine.reply.residents.filter((r) => r.town === town) } } : machine) }, specimen!.now);
    return { element: page.element, title: map.record.name };
  }
  let left = false;
  // Each conversation's plan, read again when the conversation first shows
  // or its state moves (its plan is written as it works), and the senses
  // its conversations keep, listed again every half minute.
  const plans = new Map<string, string | null>();
  const planMoments = new Map<string, string>();
  const readPlans = async (who: WorldWho) => {
    const own = who.machines
      .flatMap((machine) => (machine.kind === "answered" ? machine.reply.residents : []))
      .filter((r) => !r.removed && r.about.origin.kind === "user");
    const stale = own.filter((r) => planMoments.get(talkKey({ resident: r.about.id, machine: r.about.machine })) !== `${r.now?.activity}@${r.now?.since}`);
    if (!stale.length) return;
    await Promise.all(
      stale.map(async (r) => {
        const key = talkKey({ resident: r.about.id, machine: r.about.machine });
        planMoments.set(key, `${r.now?.activity}@${r.now?.since}`);
        const read = await planRead(r.about.id, null, bareName(r.about.machine)).catch(() => null);
        plans.set(key, read?.body?.markdown ?? null);
      }),
    );
    if (!left) page.showPlans(new Map(plans));
  };
  const readSenses = async () => {
    if (left) return;
    if (document.visibilityState === "visible") {
      const world = store.world.peek();
      const accounts = loginsOf(world?.accounts).filter((login) => {
        const hub = world?.accounts.hubs.find((hub) => hub.hub === login.hub);
        const project = hub?.projects.find((project) => project.name === town);
        return project && (project.owner === login.account || project.granted.includes(login.account)) && accountFeatures.get(login).sentinels;
      });
      const listed = await Promise.all(accounts.map((login) => sentinelListAll({ hub: login.hubName, account: login.account }).catch(() => null)));
      if (listed.some((list) => list === null)) throw new Error("the sentinel list did not answer");
      if (!left && listed.every((list) => list !== null)) {
        const all = listed.flatMap((list) => list ?? []);
        page.showSenses(all.map(remembered));
      }
    }

  };
  const stopSenses = followAll(store.world, "sentinels", SENTINELS, readSenses, 30_000);
  let map: import("./world/world").MapView | null = null;
  let former: WorldWho | null = null;
  const showProject = () => {
    const world = store.world.peek();
    if (left || document.hidden || !map || !world) return;
    const who = projectWho(world.who, town, map.record, former);
    shell.retitle(map.record.name);
    page.update(map, who, new Date());
    void readPlans(who);
  };
  const refresh = async () => {
    try {
      map = await projectMap(town);
      showProject();
    } catch (error) {
      if (!left) page.unreachable(String(error));
      throw error;
    }
  };
  const stopMap = followState(mapTopic(town), refresh, 2_000);
  const towns = new Map<string, string | null>();
  const formerReader = followFormer(() => projectFormer(town), (who) => {
    if (!left) { former = mergeFormer(former, who); showProject(); }
  });
  const stopWorld = effect(() => {
    const world = store.world.get();
    for (const machine of world?.who.machines ?? []) {
      if (machine.kind !== "answered") continue;
      for (const resident of machine.reply.residents) {
        const key = talkKey({ resident: resident.about.id, machine: resident.about.machine });
        const before = towns.get(key);
        if (towns.has(key) && before !== resident.town && (before === town || resident.town === town)) formerReader.changed();
        towns.set(key, resident.town);
      }
    }
    showProject();
  });
  return {
    element: page.element,
    title: store.world.peek()?.towns.find((t) => t.town === town)?.record.name ?? town,
    leave() {
      left = true;
      historyLeft = true;
      if (historyWatch !== null) void unwatch(historyWatch);
      stopMap();
      stopWorld();
      formerReader.close();
      stopSenses();
    },
  };
}

const historyConfirm = new Confirm({ close: projectWords.close, working: talkMenuWords.working, failed: talkMenuWords.failed });

/** One document of a project's history, or of a conversation's, under the
 *  name of what it belongs to. */
function historyPage(scope: HistoryScope, name: string): Page {
  const world = live ? store.world.peek() : specimen!.world;
  let back: { href: string; name: string };
  if (scope.kind === "project") {
    back = { href: link({ kind: "project", town: scope.project }), name: world?.towns.find((t) => t.town === scope.project)?.record.name ?? scope.project };
  } else {
    const address = { resident: scope.resident, machine: scope.machine };
    const known = residentsOf(world).find((r) => sameAddress(addressOf(r), address));
    // Named as the list names it: its title, else who and where.
    back = { href: talkLink(address), name: listedTitle(address) ?? (known ? someoneSaid(known, homeWords) : historyWords.untitled) };
  }
  const notHere = () => Promise.reject(new Error("specimen"));
  const page = new HistoryPage({
    words: historyWords,
    head,
    back,
    name,
    close: projectWords.close,
    read: (version) => (live ? historySeam.read(scope, name, version) : Promise.resolve(specimenHistoryDocument(scope, name, version, specimen!.now))),
    save: (text, expected) => (live ? historySeam.save(scope, name, text, expected) : notHere()),
    retire: (expected, done) =>
      historyConfirm.ask({
        title: historyWords.retireTitle(name),
        what: historyWords.retireWhat,
        go: historyWords.retire,
        gentle: true,
        act: () => (live ? historySeam.retire(scope, name, expected).then(() => undefined) : notHere()),
        done,
      }),
    restore: (version) => (live ? historySeam.restore(scope, name, version) : notHere()),
    // Deleted, it is read no more: the way back is taken.
    remove: (expected) =>
      historyConfirm.ask({
        title: historyWords.removeTitle(name),
        what: historyWords.removeWhat,
        go: historyWords.remove,
        act: () => (live ? historySeam.remove(scope, name, expected).then(() => undefined) : notHere()),
        done: () => {
          location.hash = back.href.replace(/^#/, "");
        },
      }),
    writer: (author) => historyWriter(author).name,
    ago: (at) => homeWords.ago((live ? Date.now() : specimen!.now.getTime()) - at.getTime()),
  });
  return { element: page.element, title: name };
}

/** Who wrote a version of a document, and where their conversation is. */
function historyWriter(author: HistoryAuthor): { name: string; href: string | null } {
  const by = author.by;
  if (by.kind === "user") return { name: author.on ? historyWords.youOn(author.on) : historyWords.you, href: null };
  if (by.kind === "resident") {
    const known = residentsOf(live ? store.world.peek() : specimen!.world).find((r) => sameAddress(addressOf(r), by.address));
    // A conversation gone from the World is still named by its host.
    const agent = agentName(known?.about.host.agent ?? author.host?.agent ?? "");
    return { name: known ? someoneSaid(known, homeWords) : homeWords.someone(agent, by.address.machine), href: talkLink(by.address) };
  }
  if (by.kind === "page") return { name: by.page.page, href: null };
  if (by.kind === "elsewhere") return { name: historyWords.elsewhere(by.page), href: null };
  return { name: agentName(by.agent), href: null };
}

function when(at: Date, now: Date): string {
  const sameDay = at.toDateString() === now.toDateString();
  return sameDay ? homeWords.clock(at) : `${homeWords.day(at)} ${homeWords.clock(at)}`;
}

/** The machines whose activity the page asks: this computer, and every
 *  machine one of its logins may run on. */
function bookMachines(world: WorldNow | null): { written: string | null; name: string; online: boolean }[] {
  const machines = machinesOf(world);
  const here = machines.find((machine) => machine.here);
  const asked = [{ written: null as string | null, name: here?.name ?? "", online: true }];
  for (const machine of machines) {
    if (machine.here) continue;
    if (!machine.on.some((on) => on.rights.some(([, rights]) => rights.hands))) continue;
    asked.push({ written: machine.written, name: machine.written, online: machine.online === true });
  }
  return asked;
}

/** What a session (`resident@machine`) is called here and where it is
 *  opened, where this device knows it as a conversation. */
function sessionNamed(session: string): { name: string; link: string } | null {
  const at = session.lastIndexOf("@");
  if (at <= 0) return null;
  const address = { resident: session.slice(0, at), machine: session.slice(at + 1) };
  const world = live ? store.world.peek() : specimen!.world;
  return residentAt(world, address) || listedAt(world, address) ? { name: talkNamed(address).name, link: link({ kind: "talk", address }) } : null;
}

/** The lines of a specimen change, made up to its counts. */
const specimenRowsOf: RowsOf = (_machine, deed, touched) => () => specimenRows(touched.path, touched.how, touched.added ?? 0, touched.removed ?? 0, `${deed.job}:${touched.path}`);

/** How far back a machine's files page reads what was changed there. */
const FILES_DAYS = 30;

/** A machine's changes of late, as its activity book tells them. */
/** How often a machine's changes are read on the files page where nothing
 *  tells when they move. */
const FILES_AGAIN_MS = 8000;

/** Calls `read` whenever `machine`'s book may have changed: this
 *  computer's as it changes; another's once the number its hub tells of it
 *  moved, or every `every` where it tells none (`app/numbers.ts`). Returns
 *  what stops it. */
function followBook(machine: string, read: () => void, every: number): () => void {
  const asked = bookMachines(store.world.peek()).find((one) => one.name === machine);
  if (asked && asked.written === null) return followState(BOOK, read, every);
  return followMachine(store.world, "book", asked?.written ?? machine, read, every);
}

function machineChanges(machine: string): Promise<FileChange[]> {
  const now = live ? Date.now() : specimen!.now.getTime();
  const from = now - FILES_DAYS * 86_400_000;
  const query = { ask: "deeds" as const, from: new Date(from).toISOString(), to: new Date(now + 60_000).toISOString(), limit: 2000 };
  if (!live) return specimenBook(machine, query, now).then((answer) => bookChanges(answer, from, specimenRowsOf));
  const asked = bookMachines(store.world.peek()).find((one) => one.name === machine);
  return asked ? readBook(asked.written, query).then((answer) => bookChanges(answer, from)) : Promise.resolve([]);
}

/** How an opened file is read: its lines and pictures from the machine
 *  holding it, the rest with this device's program. */
function fileSeams(): ViewSeams {
  return {
    lines: live
      ? (machine, path) => RemoteLines.open(machine, path, { kind: "file", encoding: null })
      : async (machine, path) => {
          try {
            return specimenFileLines(machine, path);
          } catch {
            return specimenLines(path);
          }
        },
    picture: live ? async (machine, path, max) => thumbnailUrl(await thumbnail(machine, path, max)) : () => specimenFilePicture(),
    // A file elsewhere is brought to this device first; a program is not
    // run at a click: the user chooses.
    outside: live ? (machine, path) => void fetchFile(machine, path).then(openFile).catch((error: unknown) => console.warn("a file could not be opened", error)) : undefined,
    open: (machine, path) => {
      location.hash = link({ kind: "files", machine, path, tab: null });
    },
    gone,
    detail: whyOf,
    named: sessionNamed,
  };
}

/** A conversation's side with the files it changed and the folders it
 *  works in. */
const withFiles = (seams: SideSeams): SideSeams => ({ ...seams, files: sideFiles() });

/** How a conversation's side reads the folders it works in. */
function sideFiles(): NonNullable<SideSeams["files"]> {
  return {
    words: english ? enFiles : zhFiles,
    // Machines do not list their files yet: the trees show what was changed.
    list: live ? null : specimenList,
    home: async (machine) => (live ? (await foldersOf(machine, null)).home : (await specimenPlaces(machine)).home),
    browse: (machine, folder) => {
      location.hash = link({ kind: "files", machine, path: null, tab: null, folder });
    },
  };
}

/** A machine's files page while it is shown: another file of it asked for
 *  is opened in it, the page staying as it is. */
let filesShown: { shell: Page | null; page: FilesPage | null } | null = null;
/** The skills page shown, which takes another skill of the address in place. */
let skillsShown: SkillsPage | null = null;

function show(next: Place): void {
  if (next.kind === "files" && place.kind === "files" && filesShown && filesShown.shell === shownPage && filesShown.page) {
    place = next;
    filesShown.page.go(next.machine, next.path, next.tab, next.folder ?? null);
    return;
  }
  if (next.kind === "agents" && next.section === "skills" && place.kind === "agents" && place.section === "skills" && skillsShown && skillsShown === shownPage) {
    place = next;
    skillsShown.go(next.machine);
    return;
  }
  // The front page belongs to the workbench: without it, the interface opens on
  // the agents (`world-gui.md`, 界面的结构).
  if (!workbenchShown.on.peek() && WORKBENCH_PLACES.includes(next.kind)) next = { kind: "agents", machine: null };
  // The workbench opens in a login now, not as the account's mode: the
  // places that chose it lead to the agents.
  if (next.kind === "mode" || next.kind === "features") next = { kind: "agents", machine: null };
  // A computer in no network has no machine details: the machines page
  // tells what a network is (`world-gui.md`, 机器的详情).
  if (next.kind === "machine" && inNoNetwork(store.world.peek())) {
    replacePlace(link({ kind: "machines" }));
    return;
  }
  const to = link(next);
  const replaced = replacedTo === to;
  replacedTo = null;
  if (!inner(next)) trail = [];
  else if (trail.length && link(trail[trail.length - 1]!.place) === to) trail.pop();
  else if (!replaced && shownPage && link(place) !== to) trail.push({ place, title: shownPage.title || placeName(place) });
  const came = inner(next) ? trail[trail.length - 1] : undefined;
  const parent = parentOf(next);
  // A phone logged in nowhere has only its way in, with nothing behind it.
  const onlyWayIn = next.kind === "login" && asDevice && !loginsOf(store.world.peek()?.accounts).length;
  backName = !inner(next) || onlyWayIn ? null : came ? came.title : placeName(parent);
  place = next;
  // A managed machine has one page, with nothing beside it (`world-gui.md`,
  // 受管机器上的界面); so has the mode while it is asked, the whole window
  // its question.
  const managed = !!managedOf(store.world.peek()?.accounts);
  shell.alone(managed);
  let page: Page;
  if (managed) page = managedPage();
  else switch (next.kind) {
    case "home":
      page = home();
      break;
    case "talk": {
      const address = next.address;
      page = desk();
      desk().show(address);
      if (turnWanted?.key === talkKey(address)) desk().reach(address, turnWanted.turn);
      turnWanted = null;
      break;
    }
    case "new": {
      const talk = newTalkOf(next.town);
      const chosen = newTalkFor;
      newTalkFor = null;
      talk.show(chosen?.pick ?? null, chosen?.machine ?? null);
      page = { element: talk.element, title: talk.title, leave: () => talk.leave() };
      break;
    }
    case "project":
      page = projectPage(next.town);
      break;
    case "history":
      page = historyPage({ kind: "project", project: next.town }, next.name);
      break;
    case "talk-history":
      page = historyPage({ kind: "conversation", resident: next.address.resident, machine: next.address.machine }, next.name);
      break;
    case "machine": {
      const name = next.name;
      page = deferredPage(next.name, async () => {
        const { MachinePage } = await import("./app/machine-page");
        return new MachinePage({
        store,
        words: english ? enMachinePage : zhMachinePage,
        machines: english ? enMachines : zhMachines,
        access: english ? enAccess : zhAccess,
        nameSaid: english ? enNameSaid : zhNameSaid,
        head,
        name,
        when,
        ago: (ms) => homeWords.ago(ms),
        stats: (machine, after, seen) => (live ? machineStats(machine, after, seen) : specimenStats(machine, after)),
        memoryRoom: (machine, bytes) => (live ? machineMemoryRoom(machine, bytes) : Promise.resolve(bytes ?? 1.5 * 2 ** 30)),
        // A phone has no node of its own to ask.
        doctor: live ? (onPhone() ? undefined : doctorReadings) : specimenDoctor,
        reveal: live ? (path) => void reveal(path).catch(() => {}) : () => {},
        nameProblem: (text) => (live ? nameProblem("machine", text) : specimenNameProblem("machine", text)),
        change,
        log: live ? machineLog : specimenMachineLog,
        renameHere: async (to) => {
          if (live) return renameHere(to);
          const renamed = specimenRenameHere(store.world.peek(), to);
          if (renamed) store.world.set(renamed);
        },
        talk: (machine) => beginTalk(null, null, machine),
        workbench: workbenchShown.on,
        confirm: accountConfirm,
        replace: (to) => replacePlace(link(to)),
        updates: {
          state: appUpdates.state,
          machine: updateOlderMachine,
          remote: (name, call) => updatesAsked.remote(name, call),
          here: () => updateCard.open(),
          words: updateWords,
          view: english ? enUpdateView : zhUpdateView,
        },
        manage: english ? enManage : zhManage,
        copies: live ? machineCopies : (specimenCopiesAsk ??= specimenCopies()),
        retention: live ? conversationRetention : undefined,
        moveLogin: live
          ? {
              words: english ? enLoginMove : zhLoginMove,
              section: (english ? enLoginMove : zhLoginMove).section,
              probe: remoteProbe,
              move: remoteMoveLogin,
              dirs: async (machine) => {
                const heard = await agentLogins(machine as MachineName);
                return heard.machines.flatMap((one) =>
                  one.kind === "answered" ? [...one.logins.claude.listed, ...one.logins.codex.listed].map((login) => login.dir) : [],
                );
              },
            }
          : {
              words: english ? enLoginMove : zhLoginMove,
              section: (english ? enLoginMove : zhLoginMove).section,
              ...(specimenMoves ??= specimenLoginMove()),
            },
        ...(live ? { allowPrivacy: () => void allowPrivacy().catch((error: unknown) => console.error("opening the Mac's privacy settings", error)) } : {}),
      });
      });
      break;
    }
    case "projects":
      page = new ProjectsPage({
        store,
        words: english ? enProjects : zhProjects,
        head,
        acts: talkActs,
        newProject: (login) => projectForm.open(null, login),
      });
      break;
    case "machines":
      page = deferredPage((english ? enMachines : zhMachines).title, async () => {
        const { MachinesPage } = await import("./app/machines");
        return new MachinesPage({
        store,
        updates: {
          words: updateWords,
          view: english ? enUpdateView : zhUpdateView,
          ask: askUpdatesView,
          minimum: minimumVersions,
          rollout: rolloutVersions,
          state: appUpdates.state,
          remote: (name, call) => updatesAsked.remote(name, call),
          older: updateOlderMachine,
          versions: versionWindow,
        },
        batch: english ? enBatch : zhBatch,
        manage: english ? enManage : zhManage,
        troubles: english ? enTroubles : zhTroubles,
        words: english ? enMachines : zhMachines,
        access: english ? enAccess : zhAccess,
        people: english ? enPeople : zhPeople,
        head,
        focus: next.focus ?? null,
        ticked: !!next.updates,
        alerts: !!next.alerts,
        when,
        change,
        invite: (login) => tokens.open(login),
        talk: (machine) => beginTalk(null, null, machine),
        workbench: workbenchShown.on,
        confirm: accountConfirm,
        log: live ? machineLog : specimenMachineLog,
        renaming: {
          words: english ? enMachinePage : zhMachinePage,
          nameSaid: english ? enNameSaid : zhNameSaid,
          check: (text) => (live ? nameProblem("machine", text) : specimenNameProblem("machine", text)),
          here: async (to) => {
            if (live) return renameHere(to);
            const renamed = specimenRenameHere(store.world.peek(), to);
            if (renamed) store.world.set(renamed);
          },
        },
        moving: {
          move: (login, request) => (live ? hubMove(login.hubName, login.account, request) : specimenMove!(request)),
          arrive: () => (live ? arriveHub() : notLive()),
          // Over SSH only from a computer, as a server is added.
          remote:
            live && !onComputer()
              ? undefined
              : {
                  seams: live ? remoteSeams : specimenRemote(),
                  words: english ? enLogin : zhLogin,
                  token: (login, machine) =>
                    live
                      ? accountChange(login.hubName, login.account, { change: "token", register: true, name: machine, kind: "computer", expires: new Date(Date.now() + 3_600_000).toISOString(), way: "ssh" }).then(
                          (token) => token ?? Promise.reject(new Error("the hub made no token")),
                        )
                      : Promise.resolve("FX5SPECIMEN"),
                },
        },
      });
      });
      break;
    case "agents": {
      // The agents' section (`ledger/`): the logins one works with, a
      // machine's agents and the logins found there, and each login's
      // usage, requests, assistance and settings. A family's own page of
      // before is its machine's agents now.
      if ((!next.section || next.section === "claude" || next.section === "codex") && next.tab !== "prefs") {
        page = agentsPage(next.section ? { kind: "agents", machine: next.machine } : next);
        break;
      }
      if (!next.section && next.tab !== "prefs") {
        const agentsPlace = next;
        page = new AgentsOverview({
          store,
          words: english ? enAgentsOverview : zhAgentsOverview,
          logins: english ? enAgentLogins : zhAgentLogins,
          changeWords: english ? enAgentChange : zhAgentChange,
          head,
          machine: agentsPlace.machine,
          workbench: workbenchShown.on,
          read: readAllLogins,
          scan: (machine, stop) => (live ? scanAgents(machine, stop) : specimenScan(machine, stop, specimen!.now)),
          preview: (machine, agent, dir, into, takeBack, workbench) => (live ? previewAgentChange(machine, agent, dir, into, takeBack, workbench) : specimenPreview(machine, agent, dir, into, workbench)),
          change: (machine, agent, dir, into, raise, takeBack, expected, workbench) => (live ? changeAgentLogin(machine, agent, dir, into, raise, takeBack, expected, workbench) : specimenLoginChange(machine, agent, dir, into, workbench)),
          showing: (machine) => {
            const place: Place = { kind: "agents", machine };
            history.replaceState(history.state, "", link(place));
            shell.mark(place);
          },
          benched: (open) => workbenchChanged(open),
          talkOn: (machine, agent, home) => {
            workbenchChanged(true);
            beginTalk(null, loginKey(machine, agent, home), machine);
          },
        });
        break;
      }
      const section = sectionOf(next) ?? "claude";
      keepSection(section);
      const profile = english ? enProfile : zhProfile;
      const settings = english ? enTalkSettings : zhTalkSettings;
      if (section === "skills") {
        const skills = new SkillsPage({
          store,
          words: profile,
          fileWords: english ? enFiles : zhFiles,
          head: settingsHead(head, settings, "skills"),
          calls: live ? skillCalls : specimenSkillsNow!.calls,
          confirm: accountConfirm,
          close: closeWord,
          read: async (machine, path) => {
            if (!live) return specimenSkillsNow!.read(machine, path);
            const read = await readText(machine, path, { kind: "range", offset: 0, bytes: SKILL_READ_MOST });
            if (read.text === null) throw new Error(`${path} is not text`);
            return read.text;
          },
          browse: (machine, folder) => {
            location.hash = link({ kind: "files", machine, path: null, tab: null, folder });
          },
          // The address's last part names a skill here, not a machine.
          asked: next.machine,
          showing: (key, step) => {
            const shown: Place = { kind: "agents", machine: key, section: "skills" };
            if (link(shown) === location.hash) return;
            if (step) {
              location.hash = link(shown);
              return;
            }
            place = shown;
            history.replaceState(history.state, "", link(shown));
          },
        });
        skillsShown = skills;
        page = skills;
        break;
      }
      if (!isHost(section)) {
        page = new McpPage({ store, words: profile, head: settingsHead(head, settings, "mcp"), calls: profileCalls, confirm: accountConfirm, close: closeWord });
        break;
      }
      // An agent's preferences are the conversations' settings, not its
      // logins' (`./app/talk-settings`).
      if (next.tab === "prefs") {
        page = new ModelPrefsPage({
          store,
          words: settings,
          head,
          make: (agent) =>
            new HostPrefs({
              agent,
              words: profile,
              english,
              calls: profileCalls,
              models: agentModels,
              prompt: () => {
                location.hash = link({ kind: "prompt", agent });
              },
              subagents:
                agent === "claude"
                  ? {
                      names: async (login) => {
                        const view = await subagentCalls(login.hubName, login.account, { operation: "list" });
                        return view.supported ? view.configuration.agents.map((agent) => agent.name) : null;
                      },
                      open: () => {
                        location.hash = link({ kind: "subagents" });
                      },
                    }
                  : undefined,
            }),
        });
        break;
      }
      page = deferredPage(section === "claude" ? (english ? enAgentLogins : zhAgentLogins).claude : (english ? enAgentLogins : zhAgentLogins).codex, async () => {
        const { AgentLoginsPage } = await import("./app/agent-logins");
        return new AgentLoginsPage({
        store,
        words: english ? enAgentLogins : zhAgentLogins,
        changeWords: english ? enAgentChange : zhAgentChange,
        access: english ? enAccess : zhAccess,
        usage: english ? enUsage : zhUsage,
        head,
        agent: section,
        machine: next.machine,
        showing: (machine, agent) => {
          // The address and the sidebar follow the machine and the agent
          // shown, without coming anew.
          place = { kind: "agents", section: agent, machine };
          keepSection(agent);
          history.replaceState(history.state, "", link(place));
          shell.mark(place);
        },
        when,
        workbench: workbenchShown.on,
        read: readAllLogins,
        scan: (machine, stop) => (live ? scanAgents(machine, stop) : specimenScan(machine, stop, specimen!.now)),
        add: (machine, agent, dir) => (live ? addAgentLogin(machine, agent, dir) : specimenTakeUp(machine, agent, dir, specimen!.now)),
        folder: (machine, dir, change) => (live ? agentFolder(machine, dir, change) : specimenFolder(machine, dir, change, specimen!.now)),
        // A phone holds no folder of the World's; a plain browser walks the
        // specimen's folders.
        pick: live && onComputer() ? pickFolder : null,
        folders: (machine, path, cursor) => (live ? foldersOf(machine, path, cursor) : specimenFolders(machine, path)),
        preview: (machine, agent, dir, into, takeBack, workbench) => (live ? previewAgentChange(machine, agent, dir, into, takeBack, workbench) : specimenPreview(machine, agent, dir, into, workbench)),
        change: (machine, agent, dir, into, raise, takeBack, expected, workbench) => (live ? changeAgentLogin(machine, agent, dir, into, raise, takeBack, expected, workbench) : specimenLoginChange(machine, agent, dir, into, workbench)),
        benched: (open) => workbenchChanged(open),
        limits: (machine, agent, dir) => (live ? readAgentLimits(machine, agent, dir) : notLive()),
        setTitle: (machine, agent, dir, on) => (live ? setAgentTitle(machine, agent, dir, on) : specimenSetTitle(machine, agent, dir, on, specimen!.now)),
        changeModels: (machine, agent, dir, change) => (live ? changeAgentModels(machine, agent, dir, change) : specimenChangeModels(machine, agent, dir, change, specimen!.now)),
        setIdleCompaction: (machine, agent, dir, setting) => (live ? setIdleCompaction(machine, agent, dir, setting) : specimenSetIdleCompaction(machine, agent, dir, setting, specimen!.now)),
        usageOf: (machine, agent, dir) => (live ? agentUsage(machine, agent, dir) : specimenUsage(machine, agent, dir, specimen!.now)),
        change_: change,
        confirm: accountConfirm,
      });
      });
      break;
    }
    case "prompt": {
      const settings = english ? enTalkSettings : zhTalkSettings;
      keepSection(next.agent);
      page = new PromptPage({ store, words: english ? enProfile : zhProfile, agent: next.agent, name: settings.agents[next.agent], head, calls: profileCalls });
      break;
    }
    case "subagents":
      keepSection("claude");
      page = new SubagentsPage({
        store,
        head,
        words: english ? enProfile : zhProfile,
        english,
        call: subagentCalls,
        models: () => agentModels("claude"),
        confirm: accountConfirm,
        close: closeWord,
      });
      break;
    case "usage": {
      page = agentsPage(next);
      break;
    }
    case "talks":
    case "archived":
      page = new TalksPage({
        store,
        words: english ? enTalks : zhTalks,
        shell: shellWords,
        head,
        town: next.kind === "talks" ? next.town : null,
        archived: next.kind === "archived",
        place: () => place,
        acts: talkActs,
        menu: talkMenu,
        menuWords: talkMenuWords,
        confirm: accountConfirm,
      });
      break;
    case "feature":
      page = new FeaturesPage({ store, words: english ? enFeatures : zhFeatures, homeWords: agentHomeWords, english, head: next.feature === "collaboration" || next.feature === "conversations" ? settingsHead(head, english ? enTalkSettings : zhTalkSettings, "collab") : next.feature === "history" ? settingsHead(head, english ? enTalkSettings : zhTalkSettings, "history") : head, feature: next.feature === "conversations" ? "collaboration" : next.feature, agents: () => agentsOn(null), confirm: accountConfirm, sentinels: { seam: sentinelSeam, machines: sentinelHomes } });
      break;
    case "activity":
      page = new ActivityPage({
        words: english ? enActivity : zhActivity,
        head,
        machines: () => (live ? bookMachines(store.world.peek()) : specimenBookMachines),
        files: english ? enFiles : zhFiles,
        read: (machine, query) => (live ? readBook(machine, query) : specimenBook(machine, query, specimen!.now.getTime())),
        named: sessionNamed,
        link: (machine, path, tab) => link({ kind: "files", machine, path, tab }),
        ...(live ? { books: { told: () => new Set(numbersOf(store.world.peek(), "book").keys()), follow: (moved: (machines: string[]) => void) => followNumbers(store.world, "book", moved) } } : {}),
        ...(live && workbenchShown.on.peek() ? { bringIn: (resident: string) => bringIn(resident).then(() => store.refresh()) } : {}),
        ...(live ? {} : { now: () => specimen!.now.getTime(), rows: specimenRowsOf }),
      });
      break;
    case "files": {
      const at = next;
      const holder: { shell: Page | null; page: FilesPage | null } = { shell: null, page: null };
      page = deferredPage((english ? enFiles : zhFiles).title, async () => {
        const { FilesPage } = await import("./files/page");
        const made = new FilesPage({
          words: english ? enFiles : zhFiles,
          head,
          machine: at.machine,
          path: at.path,
          tab: at.tab,
          folder: at.folder,
          machines: () => (live ? bookMachines(store.world.peek()) : specimenBookMachines).map(({ name, online }) => ({ name, online })),
          places: async (machine) => {
            if (!live) return specimenPlaces(machine);
            const asked = bookMachines(store.world.peek()).find((one) => one.name === machine);
            const top = await foldersOf(asked?.written ?? machine, null);
            return { home: top.home, places: top.folders.filter((folder) => folder.path !== top.home).map(({ name, path }) => ({ name, path })) };
          },
          // Machines do not list their files yet: the tree shows what was
          // changed, which the changes themselves tell.
          list: live ? null : specimenList,
          changes: machineChanges,
          ...(live ? { follow: (machine: string, read: () => void) => followBook(machine, read, FILES_AGAIN_MS) } : {}),
          seams: fileSeams(),
          link: (machine, path, tab) => link({ kind: "files", machine, path, tab }),
          moved: (to) => {
            history.replaceState(null, "", to);
            place = placeOf(to);
          },
          now: () => (live ? Date.now() : specimen!.now.getTime()),
        });
        holder.page = made;
        return made;
      });
      holder.shell = page;
      filesShown = holder;
      break;
    }
    case "login": {
      // The World's drawing, for the moment this computer is in it.
      const loginMap = new MachineMap({ words: english ? enMachines : zhMachines, storageKey: MAP_ORDER, still: true, event: () => {} });
      let marked: string | null = null;
      const drawLoginMap = () => {
        const world = store.world.peek();
        if (world) loginMap.update(stillScene(world, marked ? `m:${marked}` : null));
      };
      const stopLoginMap = effect(() => {
        store.world.get();
        drawLoginMap();
      });
      page = new LoginPage({
        store,
        words: english ? enLogin : zhLogin,
        ...(next.way ? { way: next.way } : {}),
        head,
        device: asDevice,
        setup: asDevice ? undefined : () => (live ? setupState() : Promise.reject(new Error("specimen"))),
        place: asDevice ? undefined : () => (live ? placeFastctx() : notLive()),
        login: (hub, account, password, register, name) => (live ? login(hub, account, password, register, name) : notLive()),
        loginToken: (token, name) => (live ? loginToken(token, name) : specimenJoin(token)),
        peekToken: asDevice ? undefined : (token) => (live ? peekToken(token) : specimenPeek(token)),
        remove: asDevice || !removal ? undefined : () => removal.open(true),
        openAccount: asDevice ? undefined : (hub, account, password, register, name) => (live ? openAccount(hub, account, password, register, name) : notLive()),
        addresses: asDevice ? undefined : () => (live ? hereAddresses() : Promise.resolve(specimenAddresses)),
        // A specimen pretends, so the page after it can be looked at.
        create: asDevice
          ? undefined
          : (world, admin, password, reach, register, name) =>
              live ? createWorld(world, admin, password, reach, register, name) : Promise.resolve({ hub: world, name: name ?? "desktop", account: admin, kept: { kind: "installed" as const } }),
        // A World made on a server over SSH: this computer signs in as its
        // administrator, and the server joins with a code made for it.
        remote: asDevice ? undefined : live ? (onComputer() ? remoteSeams : undefined) : specimenRemote(),
        invite: (login) => tokens.open(login),
        // A phone reads the token off the computer's screen; a specimen
        // shows the button when asked as a phone.
        scan: canScan() ? scanToken : !live && params.has("phone") ? async () => "FX5SPECIMEN" : undefined,
        deviceName: !asDevice ? undefined : live ? () => phoneSeam.status().then((status) => status.deviceName) : async () => "REDMI K80 Ultra",
        keep: asDevice ? undefined : () => (live ? keepHere() : notLive()),
        nameProblem: live ? nameProblem : specimenNameProblem,
        drawing: {
          element: loginMap.element,
          mark: (machine) => {
            marked = machine;
            drawLoginMap();
          },
          stop: () => {
            stopLoginMap();
            loginMap.dispose();
          },
        },
        enter() {
          welcomed.now();
          replacePlace(link({ kind: "home" }));
        },
      });
      break;
    }
    case "account":
      page = deferredPage((english ? enMe : zhMe).title, async () => {
        const { MePage } = await import("./app/me");
        return new MePage({
        store,
        words: english ? enMe : zhMe,
        machines: english ? enMachines : zhMachines,
        head,
        when,
        short: (until, now) => (english ? enAccess : zhAccess).moment.short(until, now),
        change,
        confirm: accountConfirm,
        say: (text, options) => talkToast.say(text, options),
      });
      });
      break;
    case "sentinel":
      page = sentinelPage(next);
      break;
    case "sentinels":
      page = sentinelsPage();
      break;
    case "file":
      page = new ReaderPage({
        words: readerWords[english ? "en" : "zh"],
        machine: next.machine,
        path: next.path,
        tail: next.tail,
        head,
        read: (machine, path, range, held) => (live ? readText(machine, path, range, held) : specimenRead(machine, path, range)),
        readBytes: (machine, path, held) => (live ? readBytes(machine, path, held) : notLive()),
        ago: (at) => homeWords.ago(Date.now() - at.getTime()),
      });
      break;
    case "sync":
      page = new SyncPage({
        store,
        words: english ? enSync : zhSync,
        head,
        read: (hub, account, hours, machine) => (live ? syncStatus(hub, account, hours, machine ?? null) : specimenSync(hub, account, hours)),
        named: (conversation) => {
          const found = residentsOf(store.world.peek(), true).find((resident) => resident.about.id === conversation);
          return found ? talkNamed({ resident: found.about.id, machine: found.about.machine }).name : null;
        },
        now: () => Date.now(),
      });
      break;
    case "data":
      page = new DataPage({
        words: english ? enData : zhData,
        head,
        data: live ? (onComputer() && !asDevice ? data : undefined) : params.has("phone") ? undefined : specimenData,
        cache: live ? { size: async () => (await keptUsage()).bytes, clear: asDevice ? keptClear : async () => { await data({ do: "clear_cache" }); } } : specimenCache,
        confirm: accountConfirm,
        now: () => new Date(),
        // Conversations are the workbench's: in Connect none are offered.
        archived: () => (workbenchShown.on.peek() ? talksOf(store.world.peek(), talkActs).archived.length : 0),
      });
      break;
    case "settings":
      page = new SettingsPage({
        store,
        words: english ? enSettings : zhSettings,
        account: () => {
          const settingsWords = english ? enSettings : zhSettings;
          const features = english ? enFeatures : zhFeatures;
          const row = (label: string, href: string, value: string) =>
            `<dt>${escapeText(label)}</dt><dd><a class="settings-link" href="${href}"><span>${escapeText(value)}</span>${glyph("chevron", 14)}</a></dd>`;
          return workbenchShown.on.peek()
            ? row(features.sentinels.name, link({ kind: "feature", feature: "sentinels" }), settingsWords.dataOpen)
            : "";
        },
        removalWords: english ? enRemoval : zhRemoval,
        head,
        language,
        chooseLanguage(chosen) {
          keepLanguage(chosen);
          const url = new URL(location.href);
          url.searchParams.delete("lang");
          if (chosen === "en") url.searchParams.set("lang", "en");
          // The device keeps it too, so the TUI speaks it.
          void (live ? setLanguage(chosen).catch((error: unknown) => console.error("keeping the language chosen", error)) : Promise.resolve()).finally(() => location.replace(url));
        },
        ago: (at, now) => homeWords.ago(now.getTime() - at.getTime()),
        renaming: {
          words: english ? enMachinePage : zhMachinePage,
          nameSaid: english ? enNameSaid : zhNameSaid,
          check: (text) => (live ? nameProblem("machine", text) : specimenNameProblem("machine", text)),
          here: async (to) => {
            if (live) return renameHere(to);
            const renamed = specimenRenameHere(store.world.peek(), to);
            if (renamed) store.world.set(renamed);
          },
        },
        phone: live ? (onPhone() ? phoneSeam : undefined) : params.has("phone") ? specimenPhone : undefined,
        copy: live ? (onPhone() ? copySeam : undefined) : params.has("phone") ? specimenCopy : undefined,
        updates: {
          updates: appUpdates,
          words: updateWords,
          view: english ? enUpdateView : zhUpdateView,
          open: () => updateCard.open(),
        },
        notifyChanged: (on) => {
          if (live && onPhone()) void configurePhone(presenceWords, on).catch((error: unknown) => console.error("telling the phone its calls", error));
        },
        computer: live
          ? onComputer()
            ? {
                setup: setupState,
                keep: keepHere,
                removing: { plan: removalPlan, run: removeHere, finish: removeApp },
                removal,
                dataSize: async () => {
                  const reply = await data({ do: "list" });
                  return reply.data === "listed" ? totalOf(reply) : 0;
                },
                proxy: { get: () => hubProxy(null, false), set: (url) => hubProxy(url, true) },
                renewing: {
                  state: renewalState,
                  // The program the interface carries is put in place,
                  // then the node is asked to hand over to it.
                  renew: async () => {
                    await placeFastctx();
                    await renewHere();
                  },
                },
              }
            : undefined
          : { ...specimenComputer(), removal },
      });
      break;
  }
  shell.show(next, page);
  shownPage = page;
  setPageBack(!inner(next) ? null : came ? () => history.back() : () => { location.hash = link(parent); });
}

/** The one page of a managed machine. */
function managedPage(): Page {
  return new ManagedPage({
    store,
    words: english ? enManaged : zhManaged,
    when: (at, now) => when(at, now),
    // Joining again starts from this computer off the network it was
    // taken off: its link there ended, and a code brings it in anew.
    rejoin: () => {
      const found = managedOf(store.world.peek()?.accounts);
      const leaving = found ? (live ? accountChange(found.hub.name, found.me.home ?? "", { change: "logout" }) : Promise.resolve(specimenLeaveManaged())) : Promise.resolve();
      void leaving
        .catch((error: unknown) => console.error("leaving the network this computer was taken off", error))
        .then(() => store.refresh())
        .then(() => {
          location.hash = link({ kind: "login", way: "code" });
        });
    },
    remove: removal ? () => removal.open() : undefined,
    // A managed machine no one signs in to is connected by its startup
    // service alone; the specimen shows it missing with `?managed=unkept`.
    service: live
      ? onComputer()
        ? { kept: async () => (await setupState()).service, keep: keepHere }
        : undefined
      : { kept: async () => params.get("managed") !== "unkept", keep: async () => ({ kind: "installed" as const }) },
  });
}

/** In the specimen, a computer that leaves the network it was a managed
 *  machine on is in none after. */
function specimenLeaveManaged(): void {
  const world = store.world.peek();
  if (!world) return;
  const hubs = world.accounts.hubs.filter((hub) => !managedOf({ ...world.accounts, hubs: [hub] }));
  store.world.set({ ...world, accounts: { ...world.accounts, hubs } });
}

/** In the specimen, joining by a code for managed machines makes this
 *  computer one, so the page after it can be looked at. */
async function specimenJoin(token: string) {
  const peeked = await specimenPeek(token);
  const world = store.world.peek();
  if (!peeked?.managed || peeked.refused || !world) return notLive();
  store.world.set(specimenAsManaged(world));
  return { hub: peeked.hub, name: world.here, account: peeked.account, kept: { kind: "installed" as const } };
}

/** In a plain browser, `?s=` names what to look at when the address does
 *  not. */
function specimenPlace(): Place | null {
  const asked = params.get("s");
  if (live || !asked || location.hash) return null;
  switch (asked) {
    case "home":
    case "new":
    case "new-project":
      return { kind: "home" };
    case "project":
      return { kind: "project", town: "mark50" };
    // `?s=journal`: a document of the project's history, its versions beside it.
    case "journal":
      return { kind: "history", town: "mark50", name: "q16-fixed-point" };
    case "machines":
      return { kind: "machines", focus: "laptop" };
    case "machine":
      return { kind: "machine", name: params.get("m") ?? "desktop" };
    case "invite":
      return { kind: "machines" };
    case "welcome":
    case "login":
      return { kind: "login" };
    case "account":
      return { kind: "account" };
    case "sync":
      return { kind: "sync" };
    case "settings":
      return { kind: "settings" };
    case "data":
      return { kind: "data" };
    case "codex":
      return { kind: "talk", address: { resident: "codex-7f3a", machine: "laptop" } };
    // `?s=solo`: a conversation in no project.
    case "solo":
      return { kind: "talk", address: { resident: "codex-6b19", machine: "desktop" } };
    case "asks":
      return { kind: "talk", address: { resident: "codex-a51c", machine: "laptop" } };
    case "stream":
      return { kind: "talk", address: { resident: "stream-1", machine: "laptop" } };
    case "steps":
      return { kind: "talk", address: { resident: "claude-5teps", machine: "laptop" } };
    case "interruptions":
      return { kind: "talk", address: { resident: "codex-order", machine: "laptop" } };
    case "trips":
      return { kind: "talk", address: { resident: "trips-1", machine: "desktop" } };
    // `?s=sealed`, `?s=stopped-good`, `?s=paused`: a conversation sealed for
    // good, one whose work stopped with it, one held by a pause.
    case "sealed":
      return { kind: "talk", address: { resident: "claude-5ea1", machine: "desktop" } };
    case "stopped-good":
      return { kind: "talk", address: { resident: "codex-5t0p", machine: "desktop" } };
    case "paused":
      return { kind: "talk", address: { resident: "claude-pa05", machine: "desktop" } };
    case "deeds":
      return { kind: "talk", address: { resident: "deeds-1", machine: "laptop" } };
    case "tour":
      return { kind: "talk", address: { resident: "claude-t0ur", machine: "laptop" } };
    case "voice":
      return { kind: "talk", address: { resident: "claude-v01c", machine: "laptop" } };
    case "decision":
      return { kind: "file", machine: "desktop", path: "D:/work/mark50/specs/控制环.md", tail: false };
    case "log":
      return { kind: "file", machine: "lab", path: "/home/me/.fastctx/world/towns/mark50/residents/codex-3c77/out/j-p0q1r2.log", tail: true };
    case "about":
      // On this machine, so the card offers its own interface too.
      return { kind: "talk", address: { resident: "codex-5e2a", machine: "desktop" } };
    default:
      return { kind: "talk", address: { resident: "claude-2b1c", machine: "laptop" } };
  }
}

const paletteWords = english ? enPalette : zhPalette;
const themeNames = (english ? enSettings : zhSettings).themes;
new Palette({
  words: paletteWords,
  items() {
    const world = store.world.peek();
    const go = (to: Place) => () => {
      location.hash = link(to);
    };
    const workbench = workbenchShown.on.peek();
    const items: PaletteItem[] = [
      ...(workbench
        ? [
            { group: paletteWords.actions, label: shellWords.newTalk, note: "Ctrl N", run: () => beginTalk() },
            { group: paletteWords.actions, label: shellWords.newProject, run: () => projectForm.open() },
          ]
        : []),
      ...loginsOf(world?.accounts).map((login) => ({
        group: paletteWords.actions,
        label: paletteWords.invite(loginLabel(login)),
        run: () => tokens.open(login),
      })),
      { group: paletteWords.actions, label: paletteWords.fold, note: "Ctrl B", run: () => shell.toggleSidebar() },
      ...(place.kind === "talk"
        ? [
            {
              group: paletteWords.actions,
              label: words.find.find,
              note: "Ctrl F",
              run: () => document.dispatchEvent(new KeyboardEvent("keydown", { key: "f", ctrlKey: true })),
            },
          ]
        : []),
      ...themes.map((theme) => ({ group: paletteWords.actions, label: paletteWords.theme(themeNames[theme]), run: () => chooseTheme(theme) })),
      ...(workbench ? [{ group: paletteWords.places, label: shellWords.world, run: go({ kind: "home" }) }] : []),
      { group: paletteWords.places, label: shellWords.activity, run: go({ kind: "activity" }) },
      ...(workbench ? (world?.towns ?? []) : []).map((town) => ({ group: paletteWords.places, label: town.record.name, note: town.town, run: go({ kind: "project", town: town.town }) })),
      { group: paletteWords.places, label: shellWords.machines, run: go({ kind: "machines" }) },
      { group: paletteWords.places, label: shellWords.settings, run: go({ kind: "settings" }) },
      ...(loginsOf(world?.accounts).length ? [{ group: paletteWords.places, label: shellWords.account, run: go({ kind: "account" }) }] : []),
      { group: paletteWords.places, label: shellWords.logIn, run: go({ kind: "login" }) },
      ...residentsOf(world)
        .filter((r) => workbench && (r.about.world_started || r.about.native_resumed) && (r.here || r.now?.waiting_for_user))
        .map((r) => ({
          group: paletteWords.agents,
          label: titleOf(r) ?? someoneSaid(r),
          note: [titleOf(r) ? someoneSaid(r) : null, r.town].filter(Boolean).join(" "),
          run: go({ kind: "talk", address: { resident: r.about.id, machine: r.about.machine } }),
        })),
      ...(inNoNetwork(world) ? [] : machinesOf(world)).map((machine) => ({
        group: paletteWords.machines,
        label: machine.written,
        note: machine.here || machine.online ? "" : shellWords.offline,
        run: go({ kind: "machine", name: machine.written }),
      })),
    ];
    return items;
  },
});

/** Whether this computer has been shown the way to log in: on its own it
 *  is shown it once, by itself, and after that from the sidebar. */
const welcomed = {
  read(): boolean {
    try {
      return localStorage.getItem("welcomed") === "1";
    } catch {
      return false;
    }
  },
  now(): void {
    try {
      localStorage.setItem("welcomed", "1");
    } catch {
      // Not kept: it is shown again next time.
    }
  },
};

if (live) {
  // A computer is useful on its own: it opens on its agents and is never
  // sent to join a network (`world-gui.md`, 账号、机器、共享与协助). Only
  // when fastctx is not on it yet is the way on to put it there.
  let decided = false;
  effect(() => {
    const trouble = store.trouble.get();
    if (!trouble || decided || store.world.peek()) return;
    decided = true;
    void setupState()
      .then((setup) => {
        if (!setup.installed && (place.kind === "home" || place.kind === "agents")) replacePlace(link({ kind: "login" }));
      })
      .catch(() => {});
  });
}
// The workbench's places go with it: the place shown follows the switch.
effect(() => {
  const workbench = workbenchShown.on.get();
  if (!workbench && WORKBENCH_PLACES.includes(place.kind)) show({ kind: "activity" });
});

// Everything that broke is tried again at once when the window comes to the
// front or the network is back (`world-network.md`, 断开不是结束).
if (live) {
  const now = () => void retryNow().catch((error: unknown) => console.error("trying again now", error));
  addEventListener("focus", now);
  addEventListener("online", now);
}

// The interface's workbench turns itself on as the user comes by a login to
// use there that this device has not seen yet (`world-layers.md`, 界面上有
// 没有工作台).
if (live) {
  effect(() => {
    const world = store.world.get();
    if (world) workbenchShown.follow(world);
  });
}

installPens();
installPresses();
installHints();
installSheetDrag();
installPointerHints();
installRules();
installAccess();
installBack();
// A specimen shows the window's frame when asked, to be looked at.
installFrame(shellWords.frame, !live && params.has("frame") ? previewSystem(params.get("frame")) : null);
nameCodeCopy(words.copyCode);
addEventListener("hashchange", () => show(placeOf(location.hash)));
// A conversation pressed with Ctrl or ⌘ held, or with the middle button,
// wherever it is listed, opens side by side rather than in place.
const besidePress = (event: MouseEvent) => {
  const link = (event.target as Element | null)?.closest<HTMLAnchorElement>('a[href^="#/talk/"]');
  if (!link) return;
  const wanted = event.type === "auxclick" ? event.button === 1 : event.button === 0 && (event.ctrlKey || event.metaKey);
  if (!wanted) return;
  const at = placeOf(link.getAttribute("href")!);
  if (at.kind !== "talk") return;
  event.preventDefault();
  event.stopPropagation();
  openBeside(at.address);
};
document.addEventListener("click", besidePress, true);
document.addEventListener("auxclick", besidePress, true);
applyTheme(() => {
  void redrawDiagrams(shell.element);
});
show(specimenPlace() ?? placeOf(location.hash));
// A device in no network any more, however it left (it logged out, the
// network was dissolved, its hub went away), has only the way in to show,
// as when it first opened (`world-gui.md`).
let deviceIn = loginsOf(store.world.peek()?.accounts).length > 0;
effect(() => {
  const world = store.world.get();
  if (!world) return;
  const inAny = loginsOf(world.accounts).length > 0;
  const left = deviceIn && !inAny;
  deviceIn = inAny;
  if (live && asDevice && left && place.kind !== "login" && place.kind !== "data") replacePlace(link({ kind: "login" }));
});
// Becoming a managed machine, or no longer being one, changes the whole
// window (`world-gui.md`, 受管机器上的界面).
let shownAlone = !!managedOf(store.world.peek()?.accounts);
effect(() => {
  const alone = !!managedOf(store.world.get()?.accounts);
  if (alone === shownAlone) return;
  shownAlone = alone;
  show(place);
});
// A device logged in nowhere has nothing to show but the way in.
if (live) {
  void connectionState().then((state) => {
    asDevice = state.mode === "device";
    // The data page shows a device only its cache, which it knows now.
    if (place.kind === "data") show(place);
    if (asDevice && !state.device?.hubs.length && (place.kind === "home" || place.kind === "agents")) replacePlace(link({ kind: "login" }));
    else if (place.kind === "login") show(place);
  });
}
if (!live && params.get("s") === "new") beginTalk(params.get("town"));
if (!live && params.get("s") === "new-project") projectForm.open();
if (!live && params.get("s") === "invite") {
  const [first] = groupsOf(specimen!.world);
  if (first) tokens.open(first.login);
}

// On a phone the app's own process calls the user, from the rules and
// words the page gives it; a tap on a call opens what it was about.
if (live && onPhone()) {
  void configurePhone(presenceWords, notifying()).catch((error: unknown) => console.error("telling the phone its calls", error));
  void routeActivations().catch((error: unknown) => console.error("opening tapped calls", error));
  const viewing = () => void tellPhoneViewing(placeOf(location.hash)).catch((error: unknown) => console.error("telling the phone what is in view", error));
  addEventListener("hashchange", viewing);
  viewing();
}

startPresence({
  store,
  words: presenceWords,
  someone: (r) => someoneSaid(r),
  stop: (address) => stop(address),
  holds: (machine) => holderOf(machine) !== null,
  sealedNotice: (conversation, machine) => riskWords.notice(conversation, machine),
});

// A network this computer or phone was on, dissolved, is said once.
noticeDissolved({
  store,
  words: english ? enMachines : zhMachines,
  close: (english ? enAccess : zhAccess).close,
  phone: asDevice,
  seen: async () => {
    if (live) return seenDissolved();
    const world = store.world.peek();
    if (world) store.world.set({ ...world, accounts: { ...world.accounts, dissolved: [] } });
  },
});

/** A picture's bytes, as a blob the viewer shows. */
function blobOf(picture: Thumbnail): Blob {
  return new Blob([Uint8Array.from(atob(picture.base64), (char) => char.charCodeAt(0))], { type: picture.mime });
}

/** Whether a save went through: a change of mind is not a failure. */
function savedOf(saved: Saved): boolean {
  if (saved.kind === "failed") throw new Error(saved.reason);
  return saved.kind === "saved";
}
