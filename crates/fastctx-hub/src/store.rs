//! What the hub keeps on disk.
//!
//! ```text
//! <hub>/hub.json              the hub's id and short name, its addresses, where it listens
//! <hub>/tls/certificate.der   the hub's certificate, pinned by every member
//! <hub>/tls/key.der
//! <hub>/login.secret          the hub's OPAQUE secrets (`fastctx_net::login::HubSecrets`)
//! <hub>/hub.sqlite3           directory, machine log, update arrangements and reports,
//!                             letter counters and records of work for conversations
//! <hub>/*.before-sqlite.json  verified legacy records retained after the one-time import
//! <hub>/outboxes/<epoch>/<seq> letters waiting for a member, one file each
//! <hub>/outbox-trash/         the letters of members taken off, set aside to be deleted
//! <hub>/counts/<epoch>        a member's count of its own letters, the last of which the hub holds
//! <hub>/ledger/<town>/<seq>.json   the projects' ledgers (`crate::ledger`)
//! <hub>/moves.json            the moves that brought the hub here (`crate::moving`)
//! <hub>/moving-out.json       a move of the hub away from here, while and after it goes
//! <hub>/called-off.json       moves called off whose new place may still hold the hub
//! ```
//!
//! Mutable records commit as SQLite rows; the remaining files are replaced
//! whole, so a crash leaves the old state or the new one. Letters are written before the numbers that count them; a hub that
//! stops in between finds the letter files and counts from the highest. A
//! member taken off loses its letters only once the directory without it is
//! kept; a hub that stops in between deletes them when it opens, as it does
//! any letters kept for no member.

use std::collections::BTreeMap;
use std::io;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use fastctx_net::directory::{Directory, Kind, Project};
use fastctx_net::envelope::Envelope;
use fastctx_net::ids::HubId;
use fastctx_net::sign::{Bytes, PublicKey};
use fastctx_platform::{Permissions, ensure_private_dir, publish, publish_new};
use fastctx_types::{AccountName, HubName, MachineName};
use jiff::Timestamp;
mod assist_ends;
mod book_edit;
mod book_rows;
pub(crate) use book_edit::BookEdit;
mod conflicts;
mod counts;
mod format;
mod hub_rows;
mod legacy;
pub(crate) mod letter_rows;
pub(crate) mod log_store;
mod migrate;
mod reading;
pub(crate) mod rows;
pub(crate) mod shelf;
mod validate;
pub use letter_rows::LetterRows;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// The hub's settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HubFile {
    pub id: HubId,
    pub name: HubName,
    /// Where machines reach the hub, written into every token.
    pub public: Vec<SocketAddr>,
    /// Where the hub listens.
    pub listen: SocketAddr,
    /// Whether anyone who reaches the hub may open an account.
    #[serde(default)]
    pub self_registration: bool,
    /// Whether every asset is sealed each time the hub starts, until the
    /// super administrator opens them (design §17 (b); off by default).
    #[serde(default)]
    pub asset_seal_at_start: bool,
    /// How many bytes a second of background sync the hub passes on between
    /// machines, at most; none for no limit (`crate::data::pace`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_rate: Option<u64>,
    /// The network was dissolved: the hub lets nobody in again, and tells
    /// every machine that was on it, as it comes, that it is gone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dissolved: Option<Dissolved>,
    /// The version the network asks for at least, and whether its managed
    /// machines update by themselves (`fastctx_types::update::Policy`).
    #[serde(default)]
    pub updates: fastctx_types::update::Policy,
    /// The updates machines away are to make once they are back, by the
    /// machine's key: a name it is renamed to keeps them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub due: Vec<Arc<DueFor>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repairs: Vec<Arc<RepairFor>>,
    /// Package targets last reported by each device; retained while it is away.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub package_targets: BTreeMap<PublicKey, PackageTargets>,
}

/// An update kept for the machine with `key` (`fastctx_types::update::Due`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DueFor {
    pub key: PublicKey,
    #[serde(flatten)]
    pub due: fastctx_types::update::Due,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub batch: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepairFor {
    pub key: PublicKey,
    #[serde(flatten)]
    pub due: fastctx_types::update::RepairDue,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageTargets {
    pub kernel: Option<String>,
    pub app: Option<String>,
}

/// Who dissolved the network, and when; and the machines and devices that
/// were on it and have not been told yet (`crate::dissolve`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dissolved {
    pub by: AccountName,
    pub at: Timestamp,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub untold: Vec<PublicKey>,
}

/// The directory as the hub keeps it: what every member sees a cut of, and
/// what only the hub holds. Like the directory's, its entries are shared by
/// the copies made of it.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Book {
    #[serde(default)]
    pub(crate) machine_log: crate::machine_log::History,
    #[serde(flatten)]
    pub directory: Directory,
    /// What setting each account's password left with the hub.
    #[serde(default)]
    pub passwords: Arc<BTreeMap<AccountName, Bytes>>,
    #[serde(default)]
    pub tokens: Vec<Arc<TokenRecord>>,
    /// Members taken off the hub, by key, so one that connects again is
    /// told so.
    #[serde(default)]
    pub removed: Vec<Arc<Removed>>,
    /// Projects of accounts that were deleted, kept whole for the super
    /// administrator to hand to another account.
    #[serde(default)]
    pub archived: Vec<Arc<Project>>,
    #[serde(default)]
    pub(crate) project_deletions: Vec<Arc<crate::project_deletions::Pending>>,
    /// Conversations being deleted from the members keeping something of
    /// them (`crate::forget`).
    #[serde(default)]
    pub(crate) forgetting: crate::forget::Forgettings,
    /// Accounts deleted, which members that stay let go of
    /// (`crate::forget::accounts`).
    #[serde(default)]
    pub(crate) account_forgetting: crate::forget::accounts::AccountForgettings,
    /// Assistances ended for good, and what is deleted of what was born
    /// under them (`crate::purges`).
    #[serde(default)]
    pub(crate) purges: crate::purges::Purges,
}

/// An enrollment token, by the public half of its key.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TokenRecord {
    pub key: PublicKey,
    pub account: AccountName,
    pub register: bool,
    /// The name the device takes; its own choice when `None`.
    pub name: Option<MachineName>,
    pub kind: Kind,
    pub expires: Timestamp,
    /// The computers that use it become managed machines of the account
    /// (`fastctx_net::directory::Member::managed`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub managed: bool,
    /// How many devices may use it, any number at zero; a record from
    /// before codes for several devices says none and is for one.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub uses: u32,
    /// What its maker called it, as 「机房 A」.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Taken back: no device comes in by it any more.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub revoked: bool,
    pub made_by: MachineName,
    pub made_at: Timestamp,
    /// The key of the first device that used it, which may use it again to
    /// the same end, as when its first try was cut off.
    pub used_by: Option<PublicKey>,
    /// Every device that used it, the first among them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub used: Vec<PublicKey>,
    /// How it is given, only to be told (`fastctx_types::accounts::TokenWay`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub way: Option<fastctx_types::accounts::TokenWay>,
}

/// The most devices one code lets in, short of any number.
pub const MOST_USES: u32 = 9999;

/// Where the letters of members taken off wait to be deleted.
pub(crate) const TRASH: &str = "outbox-trash";

/// Where the letters waiting for each member are kept: a directory for each
/// numbering of the hub's letters to it (`Letters::out_epoch`), never for
/// its name. A rename moves nothing, so a letter written as it happens goes
/// where its number says; a member that takes the name of one taken off
/// numbers its letters in a directory of its own, which nothing written for
/// the other reaches.
const BOXES: &str = "outboxes";

/// Where the letters waiting for each member were kept, by its name, before
/// 1.0.1-beta.3; moved to `BOXES` as the hub opens (`rehouse`).
const OUTBOX: &str = "outbox";

/// The directory of the letters numbered `epoch`.
fn box_path(dir: &Path, epoch: u64) -> PathBuf {
    dir.join(BOXES).join(format!("{epoch:016x}"))
}

/// How long a code no device comes in by any more is kept before it is
/// forgotten: its maker still sees which machines came in by it, and a
/// device cut off on its last use may still finish.
const SPENT_KEPT: jiff::SignedDuration = jiff::SignedDuration::from_hours(30 * 24);

fn one() -> u32 {
    1
}

fn is_one(uses: &u32) -> bool {
    *uses == 1
}

impl TokenRecord {
    /// Whether `key` used it already.
    pub fn used_by(&self, key: &PublicKey) -> bool {
        self.used_by.as_ref() == Some(key) || self.used.contains(key)
    }

    /// How many devices used it.
    pub fn used_count(&self) -> u32 {
        let mut count = self.used.len();
        if self.used_by.is_some_and(|first| !self.used.contains(&first)) {
            count += 1;
        }
        u32::try_from(count).unwrap_or(u32::MAX)
    }

    /// Why the device `key` may not come in by it now, if it may not. One
    /// that came in by it and is `inside` the hub still may come again, as
    /// when its first try was cut off, unless the code was revoked; any
    /// other, a device taken off the hub since among them, only while the
    /// code is open.
    pub fn refuses(&self, key: &PublicKey, inside: bool, now: Timestamp) -> Option<&'static str> {
        if self.revoked {
            return Some("the code was revoked");
        }
        if inside && self.used_by(key) {
            return None;
        }
        self.closed(now)
    }

    /// Whether no device has come in by it for long enough that it is
    /// forgotten: expired a month ago, or revoked or used up and made more
    /// than a month ago.
    pub fn spent(&self, now: Timestamp) -> bool {
        let Ok(month_ago) = now.checked_sub(SPENT_KEPT) else { return false };
        let used_up = self.uses != 0 && self.used_count() >= self.uses;
        self.expires < month_ago || ((self.revoked || used_up) && self.made_at < month_ago)
    }

    /// Why a device that did not use it yet may not, if it may not.
    pub fn closed(&self, now: Timestamp) -> Option<&'static str> {
        if self.revoked {
            Some("the code was revoked")
        } else if self.expires <= now {
            Some("the code has expired")
        } else if self.uses != 0 && self.used_count() >= self.uses {
            Some(if self.uses == 1 {
                "the token was used already"
            } else {
                "the code has been used as many times as it may"
            })
        } else {
            None
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Removed {
    pub key: PublicKey,
    pub name: MachineName,
    pub by: Option<AccountName>,
    pub at: Timestamp,
    pub reason: String,
    /// It went with the whole network, dissolved.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dissolved: bool,
    /// The account it was registered under.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub home: Option<AccountName>,
    /// What it was told to do then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub then: Option<fastctx_types::uninstall::Then>,
    /// What it said it could not do of that, the last time it said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<String>,
}

/// Where one member's letters stand.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Letters {
    /// The member's numbering of its own letters, and the last of them the
    /// hub holds.
    pub epoch: u64,
    pub taken: u64,
    /// The hub's numbering of its letters to the member, and the number the
    /// next one gets.
    pub out_epoch: u64,
    pub next: u64,
    /// When the member was last connected; `None` when the hub stopped
    /// while it was connected, so when it left is not known.
    pub last_seen: Option<Timestamp>,
    /// Set while the member is connected.
    pub connected_at: Option<Timestamp>,
    /// When what waited for the member was last set aside, it having been
    /// away too long (`crate::expiry`): told in its view, so whoever waits
    /// on an answer through those letters stops waiting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settled: Option<Timestamp>,
    /// The last of the hub's letters to the member settled then as not
    /// delivered: none through it is ever sent, and they go as they can,
    /// however a deletion of them was cut short (R2).
    #[serde(default)]
    pub expired_through: u64,
    /// The member's last session said it reads names of any language
    /// (`fastctx_net::wire::Intent::Session`).
    #[serde(default)]
    pub any_names: bool,
    /// The member's last session said it takes a new name the hub gives it.
    #[serde(default)]
    pub renames: bool,
    /// The member's last session said it deletes what it keeps of a
    /// conversation when told, and reads the records of that.
    #[serde(default)]
    pub forgets: bool,
    /// The member's last session said it reads visitors among the
    /// accounts (`fastctx_net::wire::Intent::Session`).
    #[serde(default)]
    pub roles: bool,
    /// The member's last session said it reads the network's versions,
    /// and the records of the update policy with them.
    #[serde(default)]
    pub versions: bool,
    /// The member's last session said it reads the records of updates due
    /// and made as another asked.
    #[serde(default)]
    pub due: bool,
    /// The member's last session said it reads the records of projects
    /// deleted.
    #[serde(default)]
    pub project_deletes: bool,
    #[serde(default)]
    pub conversation_deletions: bool,
    /// The member's last session said it deletes what was born on it under
    /// an assistance ended for good (`crate::purges`), by the key it had.
    #[serde(default)]
    pub purges: Option<fastctx_net::sign::PublicKey>,
    /// The member's last session said it reads the records of profiles
    /// written.
    #[serde(default)]
    pub profiles: bool,
    /// The member's last session said it reads the records of machines'
    /// update settings changed.
    #[serde(default)]
    pub machine_updates: bool,
    #[serde(default)]
    pub history_switch: bool,
    /// The member's last session said it reads the records of the hub's
    /// assets sealed and opened.
    #[serde(default)]
    pub asset_seals: bool,
    /// Why the hub refused letters of the member's that it may send again,
    /// by number: kept in its count's file (`Taken`), not here.
    #[serde(skip)]
    pub refused: BTreeMap<u64, String>,
}

impl Letters {
    /// The records of a member's letters as they start: its own count of its
    /// letters as its file keeps it, should one be left, and the hub's
    /// numbering of its letters to it, new.
    pub(crate) fn fresh(kept: Option<Taken>) -> io::Result<Self> {
        let (epoch, taken, refused) = match kept {
            Some(kept) => (kept.epoch, kept.taken, kept.refused),
            None => (0, 0, BTreeMap::new()),
        };
        Ok(Self {
            epoch,
            taken,
            out_epoch: u64::from_le_bytes(fastctx_net::sign::random::<8>()?),
            next: 1,
            last_seen: None,
            connected_at: None,
            settled: None,
            expired_through: 0,
            any_names: false,
            renames: false,
            forgets: false,
            roles: false,
            versions: false,
            due: false,
            project_deletes: false,
            conversation_deletions: false,
            purges: None,
            profiles: false,
            machine_updates: false,
            history_switch: false,
            asset_seals: false,
            refused,
        })
    }
}

/// A committed catalog, shared by readers without a business lock.
#[derive(Clone)]
pub struct Snapshot {
    pub(crate) dir: PathBuf,
    pub(crate) sequence: u64,
    pub hub: crate::catalog::Shared<HubFile>,
    pub book: crate::catalog::Shared<Book>,
    pub(crate) shelf: shelf::Shelf,
    pub outgoing: Option<crate::moving::Outgoing>,
    pub moves: Vec<crate::moving::Incoming>,
    pub called_off: Vec<crate::moving::Outgoing>,
    pub(crate) book_saves: u64,
    pub(crate) view_reads: Arc<std::sync::atomic::AtomicU64>,
    pub(crate) index: Arc<fastctx_net::directory_index::Index>,
    pub(crate) audience: Arc<crate::presence::Audience>,
    pub(crate) assist_ends: Arc<assist_ends::AssistEnds>,
    /// Acting rows name existing accounts and members; expired grants may remain.
    pub(crate) acting_clean: bool,
    pub(crate) tokens: Arc<std::collections::HashMap<AccountName, Vec<usize>>>,
    pub(crate) letters: crate::post::Read,
    pub(crate) worked: Arc<crate::worked::Worked>,
    /// What decides what any machine may hold, worked out once for this
    /// directory at need (`shares::basis`).
    pub(crate) basis: Arc<std::sync::OnceLock<String>>,
}

impl Snapshot {
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// What decides what any machine may hold, in this directory.
    pub(crate) fn basis(&self) -> &str {
        self.basis.get_or_init(|| crate::shares::basis(&self.book.directory))
    }
    pub(crate) fn indexed(&self) -> fastctx_net::directory_index::Indexed<'_> {
        fastctx_net::directory_index::Indexed::new(&self.book.directory, &self.index)
    }
}

pub struct Store {
    metadata: Snapshot,
    /// Where a control fact's chain head goes, outside the hub's directory,
    /// before anyone is answered (design §17, item 2); none until the
    /// asset side is open.
    pub(crate) witness: Option<Arc<crate::assets::Witness>>,
    /// The bodies' members, kept as the directory has them at each save.
    pub(crate) bodies: Option<Arc<crate::assets::bodies::Bodies>>,
    pub(crate) published: Option<Arc<arc_swap::ArcSwap<Snapshot>>>,
    pub(crate) post: Option<Arc<crate::post::Post>>,
    previous: Option<Arc<Snapshot>>,
    pub(crate) book_edit: BookEdit,
    pub letters: LetterRows,
    book_rows: book_rows::BookRows,
    hub_rows: hub_rows::HubRows,
    pub worked: std::collections::BTreeSet<(MachineName, fastctx_types::Address)>,
    pub upgraded: Vec<String>,
    pub tidied: Vec<String>,
    pub(crate) letters_changed: Arc<tokio::sync::Notify>,
    revision: u64,
    pub(crate) records: Arc<crate::records::Records>,
    counts: std::collections::HashMap<MachineName, Arc<crate::records::Fence>>,
}

impl std::ops::Deref for Store {
    type Target = Snapshot;
    fn deref(&self) -> &Snapshot {
        &self.metadata
    }
}
impl std::ops::DerefMut for Store {
    fn deref_mut(&mut self) -> &mut Snapshot {
        &mut self.metadata
    }
}

/// A sender's count of its own letters, the last of which the hub holds,
/// and why it refused those it refused that the sender has not shown it
/// heard of: kept in a small file of its own, written before the hub says
/// it holds a letter, so a letter sent again after a stop is known, and one
/// refused is told why again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Taken {
    pub epoch: u64,
    pub taken: u64,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub refused: BTreeMap<u64, String>,
}

impl Taken {
    /// `entry`'s count as it is now, with its refusals not yet heard of.
    pub(crate) fn of(entry: &Letters) -> Self {
        Self { epoch: entry.epoch, taken: entry.taken, refused: entry.refused.clone() }
    }
}

impl Store {
    fn token_index(book: &Book) -> Arc<std::collections::HashMap<AccountName, Vec<usize>>> {
        let mut by_account: std::collections::HashMap<AccountName, Vec<usize>> = Default::default();
        for (at, token) in book.tokens.iter().enumerate() {
            by_account.entry(token.account.clone()).or_default().push(at);
        }
        Arc::new(by_account)
    }

    pub(crate) fn metadata(&self) -> &Snapshot {
        &self.metadata
    }

    pub(crate) fn reset_committed(&mut self) {
        self.book_edit = BookEdit::Full;
        if let Some(published) = &self.published {
            self.metadata = (**published.load()).clone();
        }
    }

    pub(crate) fn snapshot(&self) -> Snapshot {
        self.metadata.clone()
    }

    pub(crate) fn enable_runtime(&mut self) -> io::Result<Arc<crate::post::Post>> {
        let post = crate::post::Post::new(self.dir.clone(), self.shelf.clone(), &self.book.directory, &self.letters);
        self.metadata.letters = post.view(&self.book.directory);
        self.metadata.audience = Arc::new(crate::presence::Audience::new(&self.metadata.indexed()));
        self.post = Some(post.clone());
        self.metadata.worked = crate::worked::Worked::new(self.shelf.clone(), std::mem::take(&mut self.worked))?;
        Ok(post)
    }

    fn refresh_edit(&mut self, edit: &BookEdit) {
        match edit {
            BookEdit::Full | BookEdit::Relations(_) => self.refresh(),
            BookEdit::Tokens => self.metadata.tokens = Self::token_index(&self.book),
            BookEdit::Audit | BookEdit::Account(_) | BookEdit::Groups(_) => {}
        }
    }

    fn check_acting(&mut self) {
        let index = self.indexed();
        self.acting_clean = self
            .book
            .directory
            .acting
            .iter()
            .all(|acting| index.member(&acting.machine).is_some() && index.account(&acting.account).is_some());
    }

    pub(crate) fn refresh(&mut self) {
        self.metadata.index = Arc::new(fastctx_net::directory_index::Index::new(&self.book.directory));
        self.metadata.basis = Arc::default();
        self.metadata.assist_ends = Arc::new(assist_ends::AssistEnds::new(&self.book.directory));
        self.check_acting();
        self.metadata.tokens = Self::token_index(&self.book);
        if let Some(post) = &self.post {
            self.metadata.letters = post.view(&self.book.directory);
        }
        self.metadata.audience = Arc::new(crate::presence::Audience::new(&self.metadata.indexed()));
    }

    fn publish(&mut self, book: bool, hub: bool, moves: bool) {
        self.publish_edit(book, hub, moves, &BookEdit::Full);
    }

    fn publish_edit(&mut self, book: bool, hub: bool, moves: bool, edit: &BookEdit) {
        if book {
            self.refresh_edit(edit);
        }
        if let Some(published) = &self.published {
            let previous = published.load_full();
            let mut next = (*previous).clone();
            next.sequence = previous.sequence.checked_add(1).expect("catalog sequence exhausted");
            self.metadata.sequence = next.sequence;
            if book {
                next.book = self.book.clone();
                next.index = self.index.clone();
                next.basis = Arc::default();
                next.tokens = self.tokens.clone();
                next.audience = self.audience.clone();
                next.assist_ends = self.assist_ends.clone();
                next.acting_clean = self.acting_clean;
                next.letters = self.metadata.letters.clone();
                next.book_saves = self.book_saves;
            }
            if hub {
                next.hub = self.hub.clone();
            }
            if moves {
                next.moves = self.moves.clone();
                next.outgoing = self.outgoing.clone();
                next.called_off = self.called_off.clone();
            }
            self.previous = Some(previous);
            published.store(Arc::new(next));
        }
    }

    /// Reads settings without starting recovery or changing presence records.
    pub fn read_hub(dir: &Path) -> io::Result<HubFile> {
        reading::hub(dir)
    }

    pub(crate) fn read_directory(dir: &Path) -> io::Result<Directory> {
        reading::directory(dir)
    }

    pub fn hub_file(dir: &Path) -> PathBuf {
        dir.join("hub.json")
    }

    pub fn certificate_file(dir: &Path) -> PathBuf {
        dir.join("tls").join("certificate.der")
    }

    pub fn key_file(dir: &Path) -> PathBuf {
        dir.join("tls").join("key.der")
    }

    pub fn secrets_file(dir: &Path) -> PathBuf {
        dir.join("login.secret")
    }

    pub fn directory_file(dir: &Path) -> PathBuf {
        dir.join("directory.json")
    }

    /// Creates a hub's files in `dir`, which must not hold a hub already.
    pub fn create(
        dir: &Path,
        hub: &HubFile,
        certificate: &fastctx_net::tls::HubCertificate,
        secrets: &[u8],
        book: &Book,
    ) -> io::Result<()> {
        if fastctx_platform::disk::exists(dir.join(shelf::FILE))? {
            return Err(io::Error::new(io::ErrorKind::AlreadyExists, "the directory already holds a hub database"));
        }
        ensure_private_dir(dir)?;
        ensure_private_dir(&dir.join("tls"))?;
        publish_new(&Self::certificate_file(dir), &certificate.certificate, Permissions::Private)?;
        publish_new(&Self::key_file(dir), &certificate.key, Permissions::Private)?;
        publish_new(&Self::secrets_file(dir), secrets, Permissions::Private)?;
        publish_new(&Self::directory_file(dir), &json(book)?, Permissions::Private)?;
        // Last: a directory with `hub.json` is a hub.
        publish_new(&Self::hub_file(dir), &json(hub)?, Permissions::Private)
    }

    pub fn open(dir: &Path) -> io::Result<Self> {
        Self::open_logged(dir, None)
    }

    pub(crate) fn open_logged(dir: &Path, log: Option<Arc<crate::log::Log>>) -> io::Result<Self> {
        let shelf = shelf::Shelf::open(dir, log)?;
        let (hub, hub_rows) = hub_rows::HubRows::load(&shelf, read(&Self::hub_file(dir))?)?;
        let (book, book_rows) = book_rows::BookRows::load(&shelf)?;
        let mut upgraded: Vec<String> = shelf.meta("upgraded")?.unwrap_or_default();
        let mut letters = BTreeMap::new();
        for (name, _, entry) in shelf.rows("letters")? {
            letters.insert(name.parse().map_err(io::Error::other)?, entry);
        }
        let mut changed = counts::migrate(dir, &book.directory, &mut letters, &shelf)?;
        let (rehoused, conflicts) = rehouse(dir, &book.directory, &mut letters, &shelf)?;
        changed |= rehoused;
        upgraded.extend(conflicts);
        for entry in letters.values_mut() {
            // A member connected when the hub stopped left at a time the
            // hub never saw.
            if entry.connected_at.take().is_some() {
                entry.last_seen = None;
                changed = true;
            }
            // A letter written just before a stop may not be counted yet.
            if let Some(highest) = box_entries(dir, entry.out_epoch)?.last().map(|(seq, _)| *seq)
                && highest >= entry.next
            {
                entry.next = highest + 1;
                changed = true;
            }
            // A sender's count is kept in a file of its own, written before
            // the hub said it holds a letter; the records may be older.
            if let Some(kept) = read_count(dir, entry.out_epoch)? {
                if (kept.epoch, kept.taken) != (entry.epoch, entry.taken) {
                    entry.epoch = kept.epoch;
                    entry.taken = kept.taken;
                    changed = true;
                }
                entry.refused = kept.refused;
            }
        }
        let worked = shelf.rows("worked")?.into_iter().map(|(_, _, row)| row).collect();
        let outgoing = match read(&dir.join(crate::moving::OUTGOING)) {
            Ok(outgoing) => Some(outgoing),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error),
        };
        let moves = read_or_default(&dir.join(crate::moving::MOVES))?;
        let called_off = read_or_default(&dir.join(crate::moving::CALLED_OFF))?;
        let letters = LetterRows::new(letters, changed);
        let mut store = Self {
            metadata: Snapshot {
                dir: dir.to_path_buf(),
                sequence: 0,
                hub: hub.into(),
                index: Arc::new(fastctx_net::directory_index::Index::new(&book.directory)),
                basis: Arc::default(),
                audience: Arc::default(),
                assist_ends: Arc::new(assist_ends::AssistEnds::new(&book.directory)),
                acting_clean: false,
                tokens: Self::token_index(&book),
                book: book.into(),
                shelf,
                outgoing,
                moves,
                called_off,
                book_saves: 0,
                view_reads: Arc::new(std::sync::atomic::AtomicU64::new(0)),
                letters: crate::post::Read::default(),
                worked: Arc::new(Default::default()),
            },
            witness: None,
            bodies: None,
            published: None,
            post: None,
            previous: None,
            book_edit: BookEdit::Full,
            letters,
            book_rows,
            hub_rows,
            worked,
            upgraded,
            tidied: Vec::new(),
            letters_changed: std::sync::Arc::new(tokio::sync::Notify::new()),
            revision: 0,
            records: std::sync::Arc::new(crate::records::Records::new()),
            counts: std::collections::HashMap::new(),
        };
        store.check_acting();
        if changed {
            store.save_letters_now()?;
        }
        // A hub stopped between keeping a rename and moving what it keeps
        // for the machine finishes that now.
        let moved = store.settle_names()?;
        store.upgraded.extend(moved);
        // And one stopped between keeping a removal and setting the letters
        // aside sets them aside now; nothing of it keeps the hub from opening.
        store.tidied = store.forget_strays();
        if let Err(error) = Self::clear_trash(dir) {
            store.tidied.push(format!("emptying the letters set aside: {error}; tried again when the hub opens next"));
        }
        Ok(store)
    }

    /// Sets aside the letters kept for no member of the directory, and
    /// forgets the records of those letters; says what it did.
    fn forget_strays(&mut self) -> Vec<String> {
        let mut said = Vec::new();
        let members: std::collections::BTreeSet<String> = self
            .book
            .directory
            .members
            .iter()
            .flat_map(|member| [member.name.file_name().into_owned(), member.name.key().to_string()])
            .collect();
        let strays: Vec<MachineName> =
            self.letters.keys().filter(|name| self.book.directory.member(name).is_none()).cloned().collect();
        let abandoned: std::collections::BTreeSet<String> = strays
            .iter()
            .filter_map(|name| self.letters.get(name))
            .map(|entry| format!("{:016x}", entry.out_epoch))
            .collect();
        for name in strays {
            self.letters.remove(&name);
            said.push(format!("forgot the letter records of {name}, no member of the hub"));
        }
        if !said.is_empty()
            && let Err(error) = self.save_letters_now()
        {
            said.push(format!("recording that: {error}"));
        }
        if let Ok(counts) = fastctx_platform::disk::read_dir(self.dir.join(TAKEN)) {
            for count in counts.flatten() {
                let name = count.file_name().to_string_lossy().into_owned();
                if !name.starts_with('.')
                    && !members.contains(&name)
                    && let Err(error) = fastctx_platform::disk::remove_file(count.path())
                {
                    said.push(format!("deleting the count of {name}, no member of the hub: {error}"));
                }
            }
        }
        // Kept by name, as before 1.0.1-beta.3: a member's were moved as the
        // hub opened, so what is left is no member's.
        let outbox = self.dir.join(OUTBOX);
        match fastctx_platform::disk::read_dir(&outbox) {
            Ok(entries) => {
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if name.starts_with('.') {
                        continue;
                    }
                    match self.set_aside(&entry.path(), &name) {
                        Ok(()) => said.push(format!("set aside the letters kept for {name}, no member of the hub")),
                        Err(error) => said.push(format!("setting aside the letters kept for {name}: {error}")),
                    }
                }
                let _ = fastctx_platform::disk::remove_dir(&outbox);
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => said.push(format!("reading {}: {error}", outbox.display())),
        }
        let numberings: std::collections::BTreeSet<String> =
            self.letters.values().map(|entry| format!("{:016x}", entry.out_epoch)).collect();
        match fastctx_platform::disk::read_dir(self.dir.join(COUNTS)) {
            Ok(entries) => {
                for entry in entries {
                    let entry = match entry {
                        Ok(entry) => entry,
                        Err(error) => {
                            said.push(format!("reading a sender count: {error}"));
                            continue;
                        }
                    };
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if !name.starts_with('.')
                        && !numberings.contains(&name)
                        && let Err(error) = fastctx_platform::disk::remove_file(entry.path())
                    {
                        said.push(format!("deleting the count of removed numbering {name}: {error}"));
                    }
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => said.push(format!("reading sender counts: {error}")),
        }
        let boxes = self.dir.join(BOXES);
        match fastctx_platform::disk::read_dir(&boxes) {
            Ok(entries) => {
                for entry in entries.flatten() {
                    let numbering = entry.file_name().to_string_lossy().into_owned();
                    if numbering.starts_with('.') || numberings.contains(&numbering) {
                        continue;
                    }
                    if abandoned.contains(&numbering) {
                        match self.set_aside(&entry.path(), &numbering) {
                            Ok(()) => {
                                said.push(format!("set aside the letters numbered {numbering}, its member removed"))
                            }
                            Err(error) => said.push(format!("setting aside the letters numbered {numbering}: {error}")),
                        }
                    } else {
                        said.push(format!(
                            "preserved {}: its numbering has no recorded owner; it may be an interrupted migration",
                            entry.path().display()
                        ));
                    }
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => said.push(format!("reading {}: {error}", boxes.display())),
        }
        said
    }

    /// Moves the letters at `path`, kept for `name`, to the trash.
    fn set_aside(&self, path: &Path, name: &str) -> io::Result<()> {
        let trash = self.dir.join(TRASH);
        ensure_private_dir(&trash)?;
        let unique = u64::from_le_bytes(fastctx_net::sign::random::<8>()?);
        match fastctx_platform::disk::rename(path, trash.join(format!("{name}.{unique:016x}"))) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }

    /// Deletes the letters set aside. A long removal is not done under any
    /// lock: whoever sets letters aside empties the trash after letting go.
    pub fn clear_trash(dir: &Path) -> io::Result<()> {
        match fastctx_platform::disk::remove_dir_all(dir.join(TRASH)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    /// Moves what is kept for a member under a name it had to its name now:
    /// its letters and where they stand, and the work it was called to do.
    /// A rename does this once the directory that says it is kept, and a
    /// hub stopped in between does it when it opens. Says what moved.
    pub fn settle_names(&mut self) -> io::Result<Vec<String>> {
        if self.post.is_some() {
            // The directory transaction moves SQL names. Member actors retain
            // their epoch, and resolve the committed name on every write.
            self.metadata.worked.rename(self.book.directory.clone())?;
            return Ok(Vec::new());
        }
        let directory = &self.book.directory;
        let mut said = Vec::new();
        let renamed: Vec<(MachineName, MachineName)> = self
            .letters
            .keys()
            .filter_map(|kept| {
                let member = directory.member(kept)?;
                (member.name != *kept || member.name.as_str() != kept.as_str())
                    .then(|| (kept.clone(), member.name.clone()))
            })
            .collect();
        for (old, new) in renamed {
            // The same name spelled anew keeps its records where they are.
            if old != new && self.letters.contains_key(&new) {
                // The current member still owns its old-name record. The
                // occupied destination belongs to a removed member.
                let removed = self.letters[&new].out_epoch;
                let discarded = self.forget_letters(&new);
                said.push(format!(
                    "{new} was reused by {old}; retired the removed member's numbering {removed:016x} at {}",
                    box_path(&self.dir, removed).display()
                ));
                if let Err(error) = discarded {
                    said.push(format!("preserved remnants of removed numbering {removed:016x}: {error}"));
                }
            }
            // Its letters stay in the directory of their numbering, and what
            // is known of them goes on under the new name, those being
            // written among them; its session ended with the rename. What was
            // counting its own letters under the old name counts no more.
            if let Some(fence) = self.counts.remove(&old) {
                // Pending writes keep the same path and ordering across a rename.
                self.counts.insert(new.clone(), fence);
            }
            let entry = self.letters.remove(&old).expect("listed above");
            self.letters.insert(new.clone(), entry);
            // A rename commits the latest count too, even when an earlier
            // asynchronous write has not entered its fence yet.
            if let Some((taken, revision, fence, numbering)) = self.count_of(&new) {
                Self::write_count(&self.dir, numbering, &taken, &fence, revision)?;
            }
            said.push(format!("the letters for {old} are kept for {new}, as it is called now"));
        }
        let directory = &self.book.directory;
        let worked: std::collections::BTreeSet<(MachineName, fastctx_types::Address)> = self
            .worked
            .iter()
            .map(|(machine, resident)| {
                let resident = fastctx_types::Address {
                    machine: directory.canonical(&resident.machine).clone(),
                    resident: resident.resident.clone(),
                };
                (directory.canonical(machine).clone(), resident)
            })
            .collect();
        let worked_moved = worked.iter().zip(&self.worked).any(|(now, before)| {
            now.0.as_str() != before.0.as_str() || now.1.machine.as_str() != before.1.machine.as_str()
        }) || worked.len() != self.worked.len();
        if !said.is_empty() {
            self.save_letters_now()?;
        }
        if worked_moved {
            let mut changes = rows::Changes::default();
            for before in &self.worked {
                let now = worked.get(before);
                let spelling_changed = now.is_some_and(|now| {
                    before.0.as_str() != now.0.as_str() || before.1.machine.as_str() != now.1.machine.as_str()
                });
                if now.is_none() || spelling_changed {
                    changes.deleted.push(("worked", rows::composite(before).into()));
                }
                if let Some(now) = now.filter(|_| spelling_changed) {
                    changes.put.push(rows::Put {
                        kind: "worked",
                        key: rows::composite(now).into(),
                        position: 0,
                        body: rows::body(now)?,
                    });
                }
            }
            for added in worked.difference(&self.worked) {
                changes.put.push(rows::Put {
                    kind: "worked",
                    key: rows::composite(added).into(),
                    position: 0,
                    body: rows::body(added)?,
                });
            }
            self.shelf.write(changes)?;
            self.worked = worked;
        }
        Ok(said)
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn save_outgoing(&mut self) -> io::Result<()> {
        let path = self.dir.join(crate::moving::OUTGOING);
        let result = match &self.outgoing {
            Some(outgoing) => publish(&path, &json(outgoing)?, Permissions::Private),
            None => match fastctx_platform::disk::remove_file(&path) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
                _ => Ok(()),
            },
        };
        result?;
        self.publish(false, false, true);
        Ok(())
    }

    pub fn save_called_off(&mut self) -> io::Result<()> {
        publish(&self.dir.join(crate::moving::CALLED_OFF), &json(&self.called_off)?, Permissions::Private)?;
        self.publish(false, false, true);
        Ok(())
    }

    pub fn save_moves(&mut self) -> io::Result<()> {
        publish(&self.dir.join(crate::moving::MOVES), &json(&self.moves)?, Permissions::Private)?;
        self.publish(false, false, true);
        Ok(())
    }

    /// Keeps the one package target changed by a device's version report.
    pub(crate) fn save_package_target(&mut self, key: &PublicKey) -> io::Result<()> {
        self.hub_rows.save_target(&self.metadata.shelf, &self.metadata.hub, key)?;
        self.publish(false, true, false);
        Ok(())
    }

    pub fn save_hub(&mut self) -> io::Result<()> {
        self.hub_rows.save(&self.metadata.shelf, &self.metadata.hub)?;
        self.publish(false, true, false);
        Ok(())
    }

    pub fn save_book(&mut self) -> io::Result<()> {
        self.renew_shares()?;
        let edit = std::mem::take(&mut self.book_edit);
        let changes = rows::Changes { bodies: self.body_changes(&edit)?, ..rows::Changes::default() };
        let edit = self.book_rows.save_with(&self.metadata.shelf, &mut self.metadata.book, changes, &edit)?;
        self.metadata.book_saves += 1;
        self.witness_control()?;
        self.publish_edit(true, false, false, &edit);
        Ok(())
    }

    /// The chain head a control fact just committed reaches the witness and
    /// the disk before the fact is published or anyone answered.
    fn witness_control(&self) -> io::Result<()> {
        let Some(witness) = &self.witness else { return Ok(()) };
        let latest = self.metadata.shelf.0.read_now(crate::assets::chain::latest).map_err(io::Error::other)?;
        match latest {
            Some((seq, head)) => witness.advanced(seq, &head),
            None => Ok(()),
        }
    }

    /// Commits settings and their audit records together, including a batch
    /// of arrangements. Neither durable baseline advances on failure.
    /// Bodies' members as the directory about to be saved has them, where an
    /// edit may have changed them (design §6.2): a whole save, or one of the
    /// shares or the machines; an account's own edit keeps who it is.
    fn body_changes(&self, edit: &BookEdit) -> io::Result<Vec<crate::assets::bodies::BodyChange>> {
        match &self.bodies {
            Some(bodies) if edit.may_change_bodies() => bodies.changes(&self.book.directory),
            _ => Ok(Vec::new()),
        }
    }

    /// New shares waiting, and those whose basis this directory no longer
    /// has, wait at a revision of this save (design §6.3).
    fn renew_shares(&mut self) -> io::Result<()> {
        // This save takes the chain's next number.
        let seq = self
            .metadata
            .shelf
            .0
            .read_now(crate::assets::chain::latest)
            .map_err(io::Error::other)?
            .map_or(0, |(seq, _)| seq)
            + 1;
        if crate::shares::renew(&mut self.book.directory, seq) {
            self.book_edit = BookEdit::Full;
        }
        Ok(())
    }

    pub(crate) fn save_hub_and_book(&mut self) -> io::Result<()> {
        self.renew_shares()?;
        let mut changes = rows::Changes { bodies: self.body_changes(&self.book_edit)?, ..rows::Changes::default() };
        let next = self.hub_rows.stage(&self.metadata.hub, &mut changes)?;
        let edit = std::mem::take(&mut self.book_edit);
        let edit = match self.book_rows.save_with(&self.metadata.shelf, &mut self.metadata.book, changes, &edit) {
            Ok(edit) => edit,
            Err(error) => {
                self.hub_rows.lost();
                return Err(error);
            }
        };
        self.hub_rows.committed(next);
        self.metadata.book_saves += 1;
        self.witness_control()?;
        self.publish_edit(true, true, false, &edit);
        Ok(())
    }

    /// Notes that `machine` was called to work for `resident`.
    pub fn note_worked(&mut self, machine: &MachineName, resident: fastctx_types::Address) -> io::Result<()> {
        if self.post.is_some() {
            return self.metadata.worked.note(machine, resident);
        }
        let entry = (machine.clone(), resident);
        if !self.worked.contains(&entry) {
            let mut changes = rows::Changes::default();
            changes.put.push(rows::Put {
                kind: "worked",
                key: rows::composite(&entry).into(),
                position: 0,
                body: rows::body(&entry)?,
            });
            self.shelf.write(changes)?;
            self.worked.insert(entry);
        }
        Ok(())
    }

    /// Has the records of where the letters stand kept: by their writer, off
    /// this lock, soon after (`crate::mailbox::keep_records`).
    pub fn save_letters(&mut self) -> io::Result<()> {
        self.revision += 1;
        self.letters_changed.notify_one();
        Ok(())
    }

    /// Keeps the records of where the letters stand now, before this lock
    /// is let go: as the hub opens, stops, renames a member or hands itself
    /// over, and before deleting letters only the records then number past.
    pub fn save_letters_now(&mut self) -> io::Result<()> {
        self.revision += 1;
        let letters = self.letters.snapshot(self.records.written_changes());
        self.records.write(self.revision, &self.shelf, &letters)
    }

    /// `name`'s count as it is now, its revision, and the fence it is
    /// written through, to write it off this lock (`write_count`).
    pub(crate) fn count_of(
        &mut self,
        name: &MachineName,
    ) -> Option<(Taken, u64, std::sync::Arc<crate::records::Fence>, u64)> {
        let entry = self.letters.get(name)?;
        let numbering = entry.out_epoch;
        let taken = Taken::of(entry);
        self.revision += 1;
        let fence =
            self.counts.entry(name.clone()).or_insert_with(|| std::sync::Arc::new(crate::records::Fence::new()));
        Some((taken, self.revision, fence.clone(), numbering))
    }

    /// Writes the count of member storage `numbering`, as of `revision`, through `fence`:
    /// before the hub says it holds the letters it counts. One of an
    /// earlier revision that comes late is passed over.
    pub(crate) fn write_count(
        dir: &Path,
        numbering: u64,
        taken: &Taken,
        fence: &crate::records::Fence,
        revision: u64,
    ) -> io::Result<()> {
        fence
            .write(revision, || {
                ensure_private_dir(&dir.join(COUNTS))?;
                publish(&count_path(dir, numbering), &json(taken)?, Permissions::Private)
            })
            .map(|_| ())
    }

    /// Forgets which machines were called to work for the conversation at
    /// `conversation`, deleted.
    pub fn forget_worked(&mut self, conversation: &fastctx_types::Address) -> io::Result<()> {
        if self.post.is_some() {
            return self.metadata.worked.delete(conversation);
        }
        let gone: Vec<_> = self.worked.iter().filter(|(_, worked)| worked == conversation).cloned().collect();
        let mut changes = rows::Changes::default();
        for entry in &gone {
            changes.deleted.push(("worked", rows::composite(entry).into()));
        }
        self.shelf.write(changes)?;
        for entry in gone {
            self.worked.remove(&entry);
        }
        Ok(())
    }

    /// Sets aside every letter waiting for `name` and forgets its letter
    /// records, once it is taken off the hub and the directory that says so
    /// is kept (`clear_trash` deletes them).
    pub fn forget_letters(&mut self, name: &MachineName) -> io::Result<()> {
        if self.post.is_some() {
            if let Some(member) = self.previous.as_ref().and_then(|previous| previous.letters.member(name)) {
                member.retire();
            }
            return Ok(());
        }
        let entry = self.letters.remove(name);
        if let Some(fence) = self.counts.remove(name) {
            fence.close();
        }
        self.save_letters()?;
        match fastctx_platform::disk::remove_file(taken_path(&self.dir, name)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        self.set_aside(&name.entry_in(&self.dir.join(OUTBOX))?, &name.file_name())?;
        if let Some(entry) = entry {
            match fastctx_platform::disk::remove_file(count_path(&self.dir, entry.out_epoch)) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                _ => {}
            }
            self.set_aside(&box_path(&self.dir, entry.out_epoch), &format!("{:016x}", entry.out_epoch))?;
        }
        Ok(())
    }
}

/// Writes numberings allocated by a legacy import before it moves letters.
fn keep_legacy_letters(shelf: &shelf::Shelf, letters: &BTreeMap<MachineName, Letters>) -> io::Result<()> {
    let mut changes = rows::Changes::default();
    for (name, entry) in letters {
        changes.put.push(rows::Put {
            kind: "letters",
            key: name.to_string().into(),
            position: 0,
            body: rows::body(entry)?,
        });
    }
    shelf.write(changes)
}

/// Where the counts of each sender's letters are kept (`Store::write_taken`).
const TAKEN: &str = "taken";
const COUNTS: &str = "counts";

fn count_path(dir: &Path, numbering: u64) -> PathBuf {
    dir.join(COUNTS).join(format!("{numbering:016x}"))
}

/// Reads only the immutable storage identity after the one-time import.
fn read_count(dir: &Path, numbering: u64) -> io::Result<Option<Taken>> {
    match read(&count_path(dir, numbering)) {
        Ok(taken) => Ok(Some(taken)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn taken_path(dir: &Path, name: &MachineName) -> PathBuf {
    dir.join(TAKEN).join(&*name.file_name())
}

/// `name`'s count of its own letters as its file keeps it, if it has one.
fn read_taken(dir: &Path, name: &MachineName) -> io::Result<Option<Taken>> {
    match read(&taken_path(dir, name)) {
        Ok(taken) => Ok(Some(taken)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Writes the letter `message` to `path` (`Store::next_letter`), off any
/// lock: the hub holds it once this returns. Its size.
pub(crate) fn write_letter(path: &Path, message: &Envelope) -> io::Result<u64> {
    if let Some(directory) = path.parent() {
        ensure_private_dir(directory)?;
    }
    let bytes = json(message)?;
    publish(path, &bytes, Permissions::Private)?;
    Ok(bytes.len() as u64)
}

/// The numbers of the letter files in `directory`, from their names alone.
pub(crate) fn letter_numbers(directory: &Path) -> io::Result<Vec<u64>> {
    let entries = match fastctx_platform::disk::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut found = Vec::new();
    for entry in entries {
        let entry = entry?;
        // Temporary files of an interrupted write start with a dot.
        if let Some(seq) = entry.file_name().to_str().and_then(|name| name.parse::<u64>().ok()) {
            found.push(seq);
        }
    }
    Ok(found)
}

/// The lowest number among the letter files in `directory` and how many
/// there are, from their names alone.
pub(crate) fn letter_span(directory: &Path) -> io::Result<(Option<u64>, usize)> {
    let entries = match fastctx_platform::disk::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok((None, 0)),
        Err(error) => return Err(error),
    };
    let (mut lowest, mut count) = (None::<u64>, 0);
    for entry in entries {
        if let Some(seq) = entry?.file_name().to_str().and_then(|name| name.parse::<u64>().ok()) {
            lowest = Some(lowest.map_or(seq, |lowest| lowest.min(seq)));
            count += 1;
        }
    }
    Ok((lowest, count))
}

/// The size of the letter numbered `seq` in `directory`; none when it is
/// not there.
pub(crate) fn letter_size(directory: &Path, seq: u64) -> io::Result<Option<u64>> {
    match fastctx_platform::disk::metadata(directory.join(format!("{seq:020}"))) {
        Ok(metadata) => Ok(Some(metadata.len())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// The letter numbered `seq` in `directory`; none when it is not there.
pub(crate) fn read_letter(directory: &Path, seq: u64) -> io::Result<Option<Envelope>> {
    match read(&directory.join(format!("{seq:020}"))) {
        Ok(message) => Ok(Some(message)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// The letter files waiting for `name`, by number.
/// Moves the letters kept by name, as before 1.0.1-beta.3, to the directory
/// of their numbering: those of each member's records, under the name the
/// records are kept for and under the member's name now, either of which a
/// rename stopped halfway may have left them under; and those of a member
/// with no records yet, as a stop before its first were kept left, which it
/// gets now. Whether the records changed.
fn rehouse(
    dir: &Path,
    directory: &Directory,
    letters: &mut BTreeMap<MachineName, Letters>,
    shelf: &shelf::Shelf,
) -> io::Result<(bool, Vec<String>)> {
    let outbox = dir.join(OUTBOX);
    if !fastctx_platform::disk::exists(&outbox)? {
        return Ok((false, Vec::new()));
    }
    let mut changed = false;
    let mut conflicts = Vec::new();
    for member in &directory.members {
        let recorded =
            letters.keys().any(|kept| directory.member(kept).is_some_and(|recorded| recorded.key == member.key));
        if !recorded {
            let mut found = false;
            for name in std::iter::once(&member.name).chain(&member.was) {
                found |= fastctx_platform::disk::exists(name.entry_in(&outbox)?)?;
            }
            if found {
                letters.insert(member.name.clone(), Letters::fresh(None)?);
                changed = true;
            }
        }
    }
    if changed {
        // A moved directory must already have a durable owner on the next start.
        keep_legacy_letters(shelf, letters)?;
    }
    for (name, entry) in letters.iter() {
        let names: std::collections::BTreeSet<&MachineName> = std::iter::once(name)
            .chain(
                directory.member(name).into_iter().flat_map(|member| std::iter::once(&member.name).chain(&member.was)),
            )
            .collect();
        for alias in names {
            // A directly recorded name belongs to that record even when a
            // different current member now has it as an alias.
            if alias != name && letters.contains_key(alias) {
                continue;
            }
            let old = alias.entry_in(&outbox)?;
            if !fastctx_platform::disk::exists(&old)? {
                continue;
            }
            let new = box_path(dir, entry.out_epoch);
            ensure_private_dir(&new)?;
            for (seq, path) in numbered_in(&old)? {
                let to = new.join(format!("{seq:020}"));
                let bytes = fastctx_platform::disk::read(&path)?;
                match fastctx_platform::disk::read(&to) {
                    Ok(kept) if kept != bytes => {
                        let record = conflicts::keep(dir, entry.out_epoch, seq, &path, &bytes, &to, &kept)?;
                        conflicts.push(format!(
                            "{} and {} disagree under letter {seq}; both copies and their locations are preserved in {}",
                            path.display(), to.display(), record.display()
                        ));
                        fastctx_platform::disk::remove_file(&path)?;
                        continue;
                    }
                    Ok(_) => {}
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                    Err(error) => return Err(error),
                }
                // Reconfirm an existing copy too: visibility after an interrupted
                // publication does not prove the durability needed to delete its source.
                publish(&to, &bytes, Permissions::Private)?;
                fastctx_platform::disk::remove_file(&path)?;
            }
            // Only hidden temporary files may remain; startup cleanup owns those.
            match fastctx_platform::disk::remove_dir(&old) {
                Err(error) if error.kind() != io::ErrorKind::DirectoryNotEmpty => return Err(error),
                _ => {}
            }
        }
    }
    Ok((changed, conflicts))
}

fn box_entries(dir: &Path, epoch: u64) -> io::Result<Vec<(u64, PathBuf)>> {
    numbered_in(&box_path(dir, epoch))
}

/// The letters in `directory`, by number.
fn numbered_in(directory: &Path) -> io::Result<Vec<(u64, PathBuf)>> {
    let entries = match fastctx_platform::disk::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut found = Vec::new();
    for entry in entries {
        let path = entry?.path();
        // Temporary files of an interrupted write start with a dot.
        if let Some(seq) = path.file_name().and_then(|name| name.to_str()).and_then(|name| name.parse::<u64>().ok()) {
            found.push((seq, path));
        }
    }
    found.sort();
    Ok(found)
}

pub(crate) fn json(value: &impl Serialize) -> io::Result<Vec<u8>> {
    let mut bytes = serde_json::to_vec_pretty(value).map_err(io::Error::other)?;
    bytes.push(b'\n');
    Ok(bytes)
}

pub(crate) fn read<T: DeserializeOwned>(path: &Path) -> io::Result<T> {
    let bytes = fastctx_platform::disk::read(path)?;
    serde_json::from_slice(&bytes)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, format!("{}: {error}", path.display())))
}

pub(crate) fn read_or_default<T: DeserializeOwned + Default>(path: &Path) -> io::Result<T> {
    match read(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(T::default()),
        other => other,
    }
}
