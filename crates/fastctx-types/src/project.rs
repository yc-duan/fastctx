//! A town's shared ledger as files: the versions of its record (立项属性) and
//! its journals (`world-projects.md`, `world-journals.md`, `world-map.md`).
//!
//! ```text
//! project/v000001.json                               the town's record, one file a version
//! journals/<journal>/description/v000001.json        a journal's description, one file a version
//! journals/<journal>/entries/<entry>/entry.json      an entry's stamp
//! journals/<journal>/entries/<entry>/text.md         its text
//! journals/<journal>/entries/<entry>/attachments/…   the attachments it carries
//! ```
//!
//! Each version or entry is one entry of the ledger, so the latest version
//! of anything is the one with the highest number, and two writers of the
//! same version cannot both succeed.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::residents::Host;
use crate::{Address, AgentName, EntryId, JournalName, MachineName, TownName};

/// Who wrote something into a town's ledger, as the World saw it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Writer {
    Page {
        page: Box<crate::pages::PageSource>,
    },
    /// The user, at a terminal of one of their machines.
    User,
    Resident {
        address: Address,
    },
    /// An agent's session the World has no resident for, from what its host
    /// put in the environment of the command it ran.
    Session {
        agent: AgentName,
    },
    /// A conversation, or a page, on a machine whoever reads this may not
    /// work on: they are told no more than which (`world-network.md`,
    /// 共享机器与智能体协助). Never written down; only what a reader is shown.
    Elsewhere {
        page: bool,
    },
}

impl Writer {
    /// This writer as told to someone who may work only on the machines
    /// `usable` admits: a conversation or a page on any other machine is
    /// told as no more than `Elsewhere`.
    pub fn for_reader(&mut self, usable: &dyn Fn(&MachineName) -> bool) {
        let hidden = match self {
            Writer::Resident { address } => !usable(&address.machine),
            Writer::Page { page } => {
                let mut by = (*page.by).clone();
                by.for_reader(usable);
                !usable(&page.on)
                    || !usable(&page.opened_on)
                    || matches!(&page.identity, Some(crate::pages::PageIdentity::Local { machine }) if !usable(machine))
                    || by != *page.by
            }
            Writer::User | Writer::Session { .. } | Writer::Elsewhere { .. } => false,
        };
        if hidden {
            *self = Writer::Elsewhere { page: matches!(self, Writer::Page { .. }) };
        }
    }
}

impl Stamp {
    /// This stamp as told to someone who may work only on the machines
    /// `usable` admits: the machine it was written on is named only when it
    /// is one of them (`Writer::for_reader`).
    pub fn for_reader(&mut self, usable: &dyn Fn(&MachineName) -> bool) {
        if self.on.as_ref().is_some_and(|on| !usable(on)) {
            self.on = None;
        }
        self.by.for_reader(usable);
    }
}

/// One version of a town's record: what a resident coming in must know.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub version: u32,
    /// The project's name, in any words.
    pub name: String,
    /// The user's instructions for all work in the project, which every agent
    /// working in it is given: its CLAUDE.md and AGENTS.md. Only the user
    /// writes them.
    pub what: String,
    /// The project as it stands, in one coherent account the agents working
    /// in it write and keep current; given whole to each of them.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// The machines the town spans.
    pub machines: Vec<MachineName>,
    /// Where things are: an address book, not a boundary.
    pub places: Vec<Listing>,
    /// Where the town's canon is: a directory of documents.
    pub canon: Option<Location>,
    pub by: Writer,
    /// The machine it was written on; left out where whoever reads it may
    /// not work on that machine. Always written down.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<MachineName>,
    pub at: Timestamp,
}

impl Record {
    /// This version as told to someone who may work only on the machines
    /// `usable` admits: of its machines, the places in its address book and
    /// its canon, only those on such machines, and its stamp as
    /// `Stamp::for_reader` tells it (`world-network.md`, 共享机器与智能体协助).
    pub fn for_reader(&mut self, usable: &dyn Fn(&MachineName) -> bool) {
        self.machines.retain(|machine| usable(machine));
        self.places.retain(|place| usable(&place.location.machine));
        if self.canon.as_ref().is_some_and(|canon| !usable(&canon.machine)) {
            self.canon = None;
        }
        if self.on.as_ref().is_some_and(|on| !usable(on)) {
            self.on = None;
        }
        self.by.for_reader(usable);
    }
}

/// A path on a machine, written the way that machine writes it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Location {
    pub machine: MachineName,
    pub path: String,
}

/// One line of a town's address book.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listing {
    pub what: String,
    #[serde(flatten)]
    pub location: Location,
}

/// Who wrote something, where and when.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stamp {
    pub by: Writer,
    /// As a record's `on`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<MachineName>,
    pub at: Timestamp,
}

/// What a version of a town's record says, before the World stamps it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordFields {
    /// Version the editor opened. Scripts can leave it out for a change to
    /// the current record.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<u32>,
    pub name: Option<String>,
    pub what: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub machines: Option<Vec<MachineName>>,
    /// The whole address book, replacing the one before.
    pub places: Option<Vec<Listing>>,
    pub canon: Option<Location>,
}

/// One version of a journal's description: what the journal covers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Description {
    pub version: u32,
    pub text: String,
    pub by: Writer,
    pub on: MachineName,
    pub at: Timestamp,
}

/// The World's stamp on a journal entry, beside its text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntryStamp {
    pub id: EntryId,
    pub at: Timestamp,
    pub machine: MachineName,
    pub by: Writer,
    /// The agent program and version, when the writer is a resident the
    /// World knows.
    pub agent: Option<Host>,
    pub model: Option<Model>,
    /// The session or thread on its host, when known.
    pub session: Option<String>,
    /// Earlier entries this one answers.
    pub cites: Vec<EntryId>,
    pub attachments: Vec<Attachment>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Model {
    pub name: String,
    /// The resident said so; its host did not tell the World.
    pub self_reported: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attachment {
    pub name: String,
    pub kind: AttachmentKind,
    pub bytes: u64,
    pub sha256: String,
    pub kept: Kept,
}

/// What an attachment's bytes are, as the World read them when it took it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttachmentKind {
    /// UTF-8 text.
    Text,
    Image,
    Pdf,
    Binary,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Kept {
    /// In the entry's `attachments` directory, on every machine.
    InEntry,
    /// Too large for the ledger: a copy kept on the machine that wrote the
    /// entry.
    OnMachine { location: Location },
}

/// A town as `fastctx project list` shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TownSummary {
    pub town: TownName,
    pub record: Record,
    pub journals: usize,
}

/// One journal as the map and `fastctx journal list` show it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JournalSummary {
    pub journal: JournalName,
    pub description: Option<Description>,
    pub entries: usize,
    /// How many residents, the user among them, wrote its entries.
    pub writers: usize,
    pub latest: Option<EntryStamp>,
}

/// One document of a town's canon, as the map shows it: its title and the
/// paragraph that says what it covers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CanonHead {
    /// The file's name in the canon's directory.
    pub file: String,
    pub title: String,
    pub scope: String,
}

/// What a town's map is made of (`world-map.md`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapView {
    /// Generated project-memory block. Absent when the account has disabled it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<String>,
    pub town: TownName,
    /// The town's ledger on the machine that made the map.
    pub ledger: String,
    pub record: Record,
    /// Who opened the town: the writer of its first version.
    pub opened: Stamp,
    /// Most recently added to first.
    pub journals: Vec<JournalSummary>,
    /// Empty: what an interface before beta.18 reads as the project's pages,
    /// which it requires.
    #[serde(default)]
    pub pages: RetiredPages,
    /// The canon's documents, or why they could not be read.
    pub canon: Option<Result<Vec<CanonHead>, String>>,
}

/// What a reader of a release before beta.18 required as a project's pages:
/// written as an empty list, and whatever an earlier node sent read as
/// nothing. Pages are no more (beta.18).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RetiredPages;

impl Serialize for RetiredPages {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeSeq as _;
        serializer.serialize_seq(Some(0))?.end()
    }
}

impl<'de> Deserialize<'de> for RetiredPages {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        serde::de::IgnoredAny::deserialize(deserializer)?;
        Ok(RetiredPages)
    }
}

/// One entry as it is read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntryView {
    pub stamp: EntryStamp,
    pub text: String,
    /// Later entries that cite this one.
    pub mentioned_by: Vec<EntryId>,
}

/// A part of a journal as `fastctx journal read` gives it: the latest
/// entries that fit, in order, before the one it was asked to read before.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JournalView {
    pub town: TownName,
    pub journal: JournalName,
    /// The journal's directory on the machine that read it.
    pub directory: String,
    pub description: Option<Description>,
    /// Its position among all entries, from 1.
    pub first: usize,
    pub entries: Vec<EntryView>,
    pub total: usize,
    pub writers: usize,
}

/// The most a project's description holds: a bound well within what one
/// entry of the ledger carries (`fastctx_net::wire::PARTS_AT_MOST`), and far
/// past what anyone writes. Every agent working in the project is given it
/// whole, as one block of its context holds about as much.
pub const MAX_DESCRIPTION_BYTES: usize = 4 * 1024 * 1024;

/// The file each computer keeping a project keeps its description in,
/// beside its ledger.
pub const DESCRIPTION_FILE: &str = "description.md";

pub fn record_path(version: u32) -> String {
    format!("project/v{version:06}.json")
}

pub fn description_path(journal: &JournalName, version: u32) -> String {
    format!("journals/{journal}/description/v{version:06}.json")
}

/// The directory of an entry, relative to the ledger.
pub fn entry_path(journal: &JournalName, id: &EntryId) -> String {
    format!("journals/{journal}/entries/{id}")
}

/// The version a file such as `v000003.json` holds.
pub fn version_of(file_name: &str) -> Option<u32> {
    file_name.strip_prefix('v')?.strip_suffix(".json")?.parse().ok()
}
