//! What each machine's node keeps of its agents' logins
//! (`world-agent-logins.md`): what the last scan found there, which logins
//! the World lists and uses, which are only candidates, the folders the user
//! chose and what their searches found, and how far a scan, a search or a
//! change has got. Every page reads this record; reading it starts no
//! process. A scan happens only when the user asks for one.
//!
//! A login is a directory: Codex's `CODEX_HOME`, Claude Code's
//! `CLAUDE_CONFIG_DIR`. The World lists exactly the logins its tools are put
//! into (`fastctx apply`); putting them in lists a candidate, taking them
//! out (removing it) returns it to the candidates.

pub mod idle;
pub mod models;

use std::collections::BTreeMap;
use std::path::PathBuf;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::agents::{AgentLimits, AgentModel, Fact, Integration};
use crate::{AgentName, MachineName};

/// A login of an agent on one machine as the node knows it for good,
/// whatever its directory is called: chosen at random the first time the
/// login is used, and kept in the node's `login-ids.json`. Written `l-` and
/// sixteen hex digits.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct LoginId(String);

impl LoginId {
    pub fn from_bytes(bytes: [u8; 8]) -> Self {
        Self(format!("l-{}", bytes.iter().map(|byte| format!("{byte:02x}")).collect::<String>()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for LoginId {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        let ok = text.len() == 18
            && text.starts_with("l-")
            && text[2..].bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        if ok { Ok(Self(text)) } else { Err(format!("{text:?} is not a login id")) }
    }
}

impl From<LoginId> for String {
    fn from(id: LoginId) -> String {
        id.0
    }
}

impl std::fmt::Display for LoginId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::fmt::Debug for LoginId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(&self.0, f)
    }
}

/// The record of every machine asked: this one, or each the asker may use.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorldLogins {
    pub machine: MachineName,
    pub machines: Vec<MachineLoginsHeard>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum MachineLoginsHeard {
    Answered {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        observation: Option<crate::observation::Observation>,
        logins: Box<MachineLogins>,
    },
    Offline {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        observation: Option<crate::observation::Observation>,
        machine: MachineName,
        since: Option<Timestamp>,
    },
    NoAnswer {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        observation: Option<crate::observation::Observation>,
        machine: MachineName,
        reason: String,
    },
    /// Not heard from lately and asked now, told so to a reader that takes
    /// what is known at once (`crate::calls::Call::AgentLogins::at_once`),
    /// which reads again once the machine answered (`crate::topics::LOGINS`).
    Asking {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        observation: Option<crate::observation::Observation>,
        machine: MachineName,
    },
}

/// One machine's record of its agents' logins.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineLogins {
    pub machine: MachineName,
    /// The scan running now, or the last one; none before the first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scan: Option<Scan>,
    pub codex: AgentLogins,
    pub claude: AgentLogins,
    /// Whether this machine's node keeps the workbench by login
    /// (`Login::workbench`); an earlier one keeps it by account alone.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_login: bool,
    /// This node can run independent, restricted Codex assignments.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub background_codex: bool,
    /// Accepts the selected Codex provider's own model IDs in background assignments.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub codex_providers: bool,
    /// Can coordinate a scheduled, exclusive archive consolidation.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub memory_dream: bool,
    /// Can run a background assignment without becoming its data holder.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub task_handoff: bool,
    /// The other agents found here, connected through their configuration
    /// alone (`world-layers.md`, 支持尽可能多的智能体), by name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub others: BTreeMap<AgentName, AgentLogins>,
    /// The folders the user chose on this machine for logins kept below
    /// them, each searched by the names in it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<Folder>,
}

impl MachineLogins {
    pub fn of(&self, agent: &str) -> Option<&AgentLogins> {
        match agent {
            "codex" => Some(&self.codex),
            "claude" => Some(&self.claude),
            other => self.others.iter().find(|(name, _)| name.as_str() == other).map(|(_, logins)| logins),
        }
    }

    pub fn of_mut(&mut self, agent: &str) -> Option<&mut AgentLogins> {
        match agent {
            "codex" => Some(&mut self.codex),
            "claude" => Some(&mut self.claude),
            other => self.others.iter_mut().find(|(name, _)| name.as_str() == other).map(|(_, logins)| logins),
        }
    }
}

/// One agent on a machine: its programs, and its logins in three groups.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentLogins {
    /// How an agent of `MachineLogins::others` is named, as its description
    /// names it; interfaces name Codex and Claude Code themselves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Its programs installed here, as their manifests and version
    /// information say, none of them run; empty before the first scan.
    pub programs: Vec<FoundProgram>,
    /// The logins the World lists and uses: those its tools are put into.
    pub listed: Vec<Login>,
    /// The other logins a scan found in the usual places, or the user
    /// added: each can be put into the list.
    pub candidates: Vec<Login>,
    /// Always empty: what a folder's search finds is in its machine's
    /// `folders`. Interfaces from before folders read this.
    #[serde(default)]
    pub elsewhere: Vec<LooksLike>,
}

/// Which part of a login retains an earlier reading while its refresh is retried.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RefreshPending {
    Inventory,
    Usage,
}

/// One login: a directory of an agent's own, and what is known of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Login {
    /// As this machine writes it.
    pub dir: PathBuf,
    /// The one the agent's programs use when nothing names another: from
    /// `CODEX_HOME` or `CLAUDE_CONFIG_DIR` in the user's environment, else
    /// `~/.codex`, `~/.claude`.
    pub default: bool,
    pub found: Found,
    /// Who is logged in, as the agent itself said when it was last asked;
    /// none before it was asked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<Identified>,
    /// Its usage windows as last read on this machine, with when; never
    /// read is unavailable, never 0% used.
    pub limits: Fact<AgentLimits>,
    /// The programs of this agent here that use this login (indexes into
    /// `AgentLogins::programs`): putting the World's tools into the login
    /// gives every one of them the World's `run`.
    pub programs: Vec<u32>,
    /// Whether the World's tools are in: `In` for every listed login; a
    /// candidate is `Out`, or `Old` where an old fastctx put its own in.
    pub integration: Integration,
    /// For Claude Code: whether the World's conversations start in it
    /// without asking for approvals (its `skipDangerousModePermissionPrompt`),
    /// which putting the World's tools in grants.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unattended: Option<bool>,
    /// For Codex: whether the World names a new conversation in it the way
    /// the official client does; off by default (`world-agent-logins.md`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub auto_title: bool,
    /// For Codex and Claude Code: whether a week the vendor cleared before
    /// its reset counts anew from then, for the account and those it
    /// assists; off unless its owner turned it on (`world-usage.md`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reset_in_place: bool,
    /// The login's week in quota dollars as its owner set it, which an
    /// assistance's share and the whole login's Fable line are reckoned of
    /// (用户 2026-11-15: 我们只支持自己定，暂时不做自动校准。默认3000刀); none is
    /// the World's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub week: Option<crate::usage::Usd>,
    /// How far a week's own figure may stand from that, in percent either
    /// way, as its owner set it; none is the World's default
    /// (`UsageReckoning`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub swing: Option<u8>,
    /// The program the World starts for this login, as it would start it
    /// now; none when there is none to start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launcher: Option<Launcher>,
    /// From the same projection as the new-chat program check. Unknown
    /// does not exclude a login. Older snapshots have no such check.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program_ready: Option<bool>,
    /// The models a conversation in it can start on, as last read.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<AgentModel>,
    /// For Claude Code: what those who hold the machine changed in the
    /// models it offers (`models`); none from a node that cannot change
    /// them, and for other agents, whose models are their own to list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_edits: Option<models::ModelEdits>,
    /// Only present on workbenches that support a targeted model refresh.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_discovery: Option<models::ModelDiscovery>,
    /// For Codex and Claude Code: compacting a conversation idle a while,
    /// as the account asking set it for this login; none where it never set
    /// it, and from a node that cannot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idle_compaction: Option<idle::IdleCompaction>,
    /// The change running in it now, or the last one since the node
    /// started, step by step.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change: Option<LoginChange>,
    /// Where the World's tools in a listed login stand against what this
    /// fastctx writes, when that waits for the user; none when they are as
    /// it writes them (`world-agent-logins.md`, 接入跟着版本走).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drift: Option<Drift>,
    /// The workbench is open in it (`world-layers.md`, 工作台：在一个登录上
    /// 打开): the World starts and drives conversations with it, reads its
    /// limits and asks its models. Only a listed Codex, Claude Code or
    /// Antigravity login.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub workbench: bool,
    /// The login's week as its ledger reckons it, for those
    /// who see the login whole; none from a node that does not tell it, and
    /// where its ledger could not be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ledger: Option<LedgerWeek>,
    /// What the asking account used of the login's week,
    /// told to one the login assists with a part of it, who sees no more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mine: Option<MyWeek>,
    /// The pauses in force on it (`agent-pause-risk-control`): every one for
    /// those who hold the machine, the asking account's own for one it
    /// assists; none from a node that does not tell them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pauses: Vec<crate::risk::PauseState>,
    /// Whether a holder of the machine turned off the automatic pausing
    /// Claude's safety classifier sets on it; told to those who hold the
    /// machine alone, and never by a node that does not tell it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub auto_off: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_pending: Option<RefreshPending>,
}

/// A metered login's week as its ledger reckons it, rounded to what the
/// pages show of it: the login's record changes only where they would.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LedgerWeek {
    /// Weekly baseline for a metered Codex subscription, before calibration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub codex_base: Option<crate::usage::Usd>,
    /// A current reading for the login's whole-week gauge, available
    /// independently of the annual chart. Older nodes omit it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<WeekEstimate>,
    /// How far Fable came toward the whole login's line, of a hundred of the
    /// line; past a hundred once it is crossed.
    pub fable: u16,
    /// Whether the line holds Fable back for the whole login now.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fable_held: bool,
    /// What each account the login assists used of its week.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shares: Vec<WeekShare>,
    /// When the week the ledger reckons by ends; none where no reading of
    /// the vendor's told it, and the week is the last seven days.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ends: Option<Timestamp>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeekEstimate {
    pub figure: crate::usage::Usd,
    /// Rounded for the gauge to avoid sending a changed login on every call.
    pub spent: crate::usage::Usd,
}

/// What one account a login assists used of its week, in quota dollars,
/// each of a thousand of the week's figure.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeekShare {
    pub account: crate::access::HubAccount,
    /// All it used.
    pub week: u16,
    /// What of that it used with Fable.
    pub fable: u16,
}

/// What the asking account used of a login's week, in quota dollars, each
/// of a thousand of the week's figure, and when that week ends, as
/// `LedgerWeek` tells it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MyWeek {
    /// The denominator of the share, without other accounts' usage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub figure: Option<crate::usage::Usd>,
    pub week: u16,
    pub fable: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ends: Option<Timestamp>,
}

/// Why the World's tools in a login were not brought up to date by
/// themselves.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Drift {
    /// The World's tools could not be brought up to date by themselves:
    /// where, and why. An older fastctx said so of what the user changed.
    Changed { location: String, reason: String },
    /// Said by an older fastctx: bringing them up to date raises Codex's
    /// shared output limit, which it left to the user.
    Asks { limit: OutputLimit },
}

/// How the World knows of a login.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Found {
    /// The agent's default login.
    Default,
    /// A directory directly in the user's home, named and kept like the
    /// agent's.
    Home,
    /// One the user chose.
    Added,
    /// One a folder's search found, which the user then took up.
    Elsewhere,
}

/// What the agent said when asked who is logged in, and when.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Identified {
    pub at: Timestamp,
    pub who: Fact<Identity>,
}

/// Who is logged in to a login, as its agent says without anyone reading
/// its credentials.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Identity {
    pub logged_in: bool,
    /// How, as the agent names it: Codex `chatgpt`, `apiKey` or `apiProvider`; Claude
    /// Code `claude.ai` (a `/login` subscription login) or `oauth_token` (a
    /// long-lived token from the environment, such as `setup-token`'s, which
    /// names no account and no plan), and others as it names them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub organization: Option<String>,
    /// The plan, as the agent names it: `plus`, `pro`, `max`, ….
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
}

impl Identity {
    /// Weekly quota equivalents for the personal subscriptions Codex identifies.
    pub fn codex_week(&self) -> Option<crate::usage::Usd> {
        if !self.logged_in || !matches!(self.method.as_deref(), Some("chatgpt" | "chatgptAuthTokens")) {
            return None;
        }
        let amount = match self.plan.as_deref()?.to_ascii_lowercase().as_str() {
            "plus" => 110,
            "prolite" | "pro_100" | "pro100" => 1100,
            "pro" | "pro_200" | "pro200" => 2200,
            "promax" | "pro_500" | "pro500" => 5500,
            _ => return None,
        };
        Some(crate::usage::Usd(amount * 1_000_000))
    }
}

/// The program the World starts for a login.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Launcher {
    pub path: PathBuf,
    /// Its version, as it said itself when last started (Codex), or as the
    /// program's own records say (Claude Code); none when neither did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Whether it is the program a desktop app keeps for itself.
    pub desktop_app: bool,
}

/// A program of an agent installed on a machine, as found without running
/// it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoundProgram {
    /// The command-line program itself; none where what it comes inside
    /// holds none yet (a desktop app that downloads it when first used).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<PathBuf>,
    pub how: Installed,
    /// The command-line program's own version, as its package manifest or
    /// its file's version information says; none when neither says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// The editor extension or desktop app it comes inside, with that one's
    /// own version, which is not the program's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub within: Option<Within>,
    /// Whether typing the agent's command in a terminal here runs it.
    pub on_path: bool,
}

/// How a program came to be installed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Installed {
    Npm,
    Pnpm,
    Yarn,
    Bun,
    /// The agent's own installer.
    Official,
    Winget,
    Scoop,
    Chocolatey,
    Homebrew,
    /// Inside a desktop app.
    DesktopApp,
    /// Inside an editor's extension.
    Extension,
    /// Found on the search path, by no manager the World knows.
    Path,
}

/// What a program comes inside.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Within {
    /// The editor or app, as people call it: `VS Code`, `Cursor`,
    /// `ChatGPT`, `Claude`.
    pub name: String,
    /// The extension's or package's own identifier: `openai.chatgpt`.
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Where the extension or app is.
    pub path: PathBuf,
}

/// A directory that looks like a login, and the names in it that make it
/// look so.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LooksLike {
    pub dir: PathBuf,
    pub traces: Vec<String>,
}

/// A scan of a machine for its agents: the usual places, each login there
/// asked who it is; the folders the user chose are searched again with it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scan {
    pub started_at: Timestamp,
    /// The agents' default logins, the first level of the user's home and
    /// the directories the user chose, each asked who is logged in there;
    /// and the agents' programs in the places they are installed.
    pub usual: Stage,
    /// Places the scan could not look into, and why: what is there was not
    /// found, which is not to say nothing is.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unreadable: Vec<String>,
}

/// A folder the user chose, for the logins kept below it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Folder {
    pub dir: PathBuf,
    /// Its search, running or the last one; none before the first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search: Option<FolderSearch>,
}

/// What the user does with a folder of a machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "change")]
pub enum FolderChange {
    /// Chooses it for logins: a folder that is a login is taken up as a
    /// candidate and asked who is logged in there; any other is kept among
    /// the folders searched, and searched now.
    Choose,
    /// Stops its search; what it found so far stays.
    Stop,
    /// No longer searches it: its search stops, and what it found goes.
    Forget,
}

/// A search of everything below a folder, by the names in it, at the
/// lowest priority; the user can stop it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderSearch {
    pub stage: Stage,
    /// Directories listed so far.
    pub directories: u64,
    /// Directories that could not be listed, such as another user's.
    pub unreadable: u64,
    /// What looks like a login below the folder, that the World does not
    /// know yet; no one has asked who is logged in there.
    pub found: Vec<FoundIn>,
}

/// A directory below a folder that looks like a login of `agent`, and the
/// names in it that make it look so.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoundIn {
    pub agent: AgentName,
    /// Relative to the folder.
    pub path: PathBuf,
    pub traces: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "state")]
pub enum Stage {
    Running,
    Done {
        at: Timestamp,
    },
    /// The user stopped it.
    Stopped {
        at: Timestamp,
    },
    Failed {
        at: Timestamp,
        reason: String,
    },
}

/// Putting the World's tools into a login, or taking them out, as the node
/// of its machine does it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoginChange {
    /// Putting in (apply), or taking out (unapply, which removes the login
    /// from the list).
    pub into: bool,
    pub started_at: Timestamp,
    pub steps: Vec<ChangeStep>,
    /// How it ended; none while it runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<ChangeEnd>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeStep {
    pub step: Step,
    pub state: StepState,
}

/// One step of a change, in the order they run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "step")]
pub enum Step {
    /// The World's program put where the agents start it from.
    Program,
    /// One of Claude Code's own commands, as it runs.
    Command { command: String },
    /// Every file of the change written at once, with the record of what
    /// was written; the files once they are.
    Files {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        changed: Vec<PathBuf>,
    },
    /// The agent's own tools that the World's replace checked to be off.
    Check { scope: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "state")]
pub enum StepState {
    Running,
    Done,
    Failed { reason: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "end")]
pub enum ChangeEnd {
    Done {
        at: Timestamp,
        /// The effective state after committing this login, independent
        /// of the host's post-install check. Absent on older nodes.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        workbench: Option<bool>,
        /// Cleanup failures after a successful commit.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        leftovers: Vec<String>,
        /// What stayed as the user had it.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        kept: Vec<Kept>,
    },
    Failed {
        at: Timestamp,
        reason: String,
        /// The change needs Codex's shared output limit raised, which only
        /// the user's explicit word does.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output_limit: Option<OutputLimit>,
    },
}

/// Something a change leaves as the user has it, and why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    pub location: String,
    pub reason: String,
}

/// Codex's `tool_output_token_limit`, which every tool shares, set lower by
/// the user than the World's answers need.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputLimit {
    pub location: String,
    pub current: i64,
    pub requested: u64,
}

/// What a change would do, worked out from the files as they are now, with
/// nothing written.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangePreview {
    pub agent: AgentName,
    pub dir: PathBuf,
    pub into: bool,
    /// Every file it would write, and each item in it that would change.
    pub files: Vec<FilePreview>,
    /// Claude Code's own commands it would run, which write Claude Code's
    /// plugin settings themselves.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commands: Vec<String>,
    /// Set when putting the tools in needs Codex's shared output limit
    /// raised: the change then raises it only when the user says so, and
    /// `files` shows it raised.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_limit: Option<OutputLimit>,
    /// What it would leave as the user has it: for taking out, what the
    /// user changed since the tools were put in.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kept: Vec<Kept>,
    /// The same change told as the window before it shows it: one card each
    /// kind of change, in the order it is made, each with the lines it adds
    /// and takes out (`world-layers.md`, 接入之前讲清楚做了什么). Empty from
    /// a node that does not tell it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cards: Vec<ChangeCard>,
    /// What the change was worked out from, for the change to be refused
    /// when the files moved on since: what was shown is what is done.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fingerprint: Option<String>,
    /// Connecting cannot turn the agent's own shell off: it runs commands
    /// both ways, and only those through `run` are in the activity.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub keeps_shell: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilePreview {
    pub path: PathBuf,
    pub how: FileHow,
    pub items: Vec<ItemChange>,
}

/// Whether a file or an item would be created, changed or removed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileHow {
    Created,
    Changed,
    Removed,
}

/// One item of a file that would change: a setting by its key path
/// (`features.shell_tool`, `env.MAX_MCP_OUTPUT_TOKENS`), or the World's
/// section of a guidance file. Values are shown only for what the World
/// itself writes there; a value that might be the user's secret is withheld
/// and only its key is shown.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemChange {
    pub item: String,
    pub how: FileHow,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub withheld: bool,
}

/// One kind of change connecting a login makes, as the window before it tells
/// it in plain words.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    /// The World's MCP server, which gives the agent `run`.
    Tools,
    /// The agent's limits on what one tool answer or description holds,
    /// raised so that `run`'s reach the model whole.
    Limits,
    /// The agent's own shell, turned off: its commands go through `run`.
    Shell,
    /// The passage in its instructions that teaches it when to use `run`.
    Guidance,
    /// The World's plugin, put in through the agent's own commands.
    Plugin,
    /// Leave for the conversations Fastctx opens to run without asking.
    Consent,
    /// What an earlier fastctx left, taken over or put away.
    Legacy,
}

/// The lines of one file a kind of change touches.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileDiff {
    pub path: PathBuf,
    pub how: FileHow,
    /// The changed lines with a little around them. A value that might be a
    /// secret, on a line the World does not write, is masked.
    pub lines: Vec<crate::run_facts::DiffLine>,
    /// Set when there were more lines than one card holds; how many more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub more: Option<u64>,
}

/// One kind of change, with what it does to each file and the agent's own
/// commands it runs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeCard {
    pub change: Change,
    pub files: Vec<FileDiff>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commands: Vec<String>,
}

impl Login {
    /// A stale ledger left during a refresh cannot authorize a new share.
    pub fn codex_budget(&self) -> bool {
        self.workbench
            && self.refresh_pending.is_none()
            && self.ledger.as_ref().is_some_and(|l| l.codex_base.is_some())
            && self
                .identity
                .as_ref()
                .is_some_and(|id| matches!(&id.who, Fact::Known{value} if value.codex_week().is_some()))
    }
}
