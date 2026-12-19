//! Select conversation history by account, device, activity and explicit
//! pins. Opening the app or reading an individual page changes no setting.
//! The directory, notes and plans are followed independently of history.
//!
//! A scope once paused owes a whole pull: however it comes to be taken in
//! again — a change of selection, another reader here
//! taking it in, the conversation coming to live here — it is marked not
//! pulled whole before it is read here again, and pulled by itself from
//! where each of its streams stands here (`settle`). What is owed is kept,
//! so a machine stopped short owes it still.
//!
//! What is kept is by hub, account and when the account was opened, in
//! `copies.json` beside the library: one made again under the same name
//! starts as a new one would.
//!
//! Clearing storage releases only inactive history. Metadata and
//! documents continue to follow their current readers.

use crate::Node;
mod earlier;
mod expiry;
pub(super) use earlier::adopt;
pub(super) use expiry::expire;
use fastctx_content::v2::HeldScope;
use fastctx_platform::sync::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

const FILE: &str = "copies.json";

/// What is paused is worked out again at a pass no sooner than this after
/// the last time; at once as an account's word is set.
const SETTLE_AGAIN: Duration = Duration::from_secs(30);

/// Legacy two-position controls map to all history or on-demand.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum State {
    On,
    Paused,
}

/// Only explicit owner choices from older installations survive migration.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Source {
    /// As this machine was found installed, by an earlier release.
    Install,
    /// The application was opened here as the account, by an earlier
    /// release.
    App,
    /// The machine's owner pinned it so.
    Owner,
}

/// One account's word here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Entry {
    pub(crate) hub: String,
    pub(crate) account: String,
    /// When the account was opened, in milliseconds.
    pub(crate) opened: i64,
    pub(crate) state: State,
    pub(crate) source: Source,
    /// A legacy client can still change the local override until the
    /// account starts using shared preferences or this node restarts.
    #[serde(skip)]
    recent: bool,
    pub(crate) at: jiff::Timestamp,
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Kept {
    #[serde(default)]
    accounts: Vec<Entry>,
    /// The scopes paused here since they were last pulled whole.
    #[serde(default)]
    owed: BTreeSet<String>,
}

/// What was asked of an account's copies here, and what came of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Set {
    /// It changed, from paused to on or back.
    Changed,
    /// It was so already.
    Unchanged,
}

pub(crate) struct Copies {
    path: PathBuf,
    kept: Mutex<Kept>,
    /// The file could not be read: nothing is paused, and nothing is
    /// written over it.
    broken: bool,
    /// What is taken in here no more, as last settled; what was owed as the
    /// node starts, before that.
    paused: Mutex<Arc<BTreeSet<String>>>,
    /// One settling at a time, and when the last one was.
    settling: Mutex<Option<Instant>>,
    /// Held while copies are let go (`clear`), an account is taken in again
    /// (`set_here`) or a listing holds anew what was let go (`hold_listed`):
    /// none of these goes between another's looking and doing.
    clearing: Mutex<()>,
    /// The scopes taken in again since they were last pulled whole, each
    /// with the count of takings-in it was at: read here as no copy until a
    /// pull begun after that marks it pulled whole (`pulled_since`).
    released: Mutex<BTreeMap<String, u64>>,
    releases: std::sync::atomic::AtomicU64,
    selections: Mutex<BTreeMap<String, Arc<fastctx_client::history_storage::Selection>>>,
    listed: Mutex<std::collections::HashMap<String, u64>>,
}

impl Copies {
    /// What is kept in `dir`, the asset library's.
    pub(crate) fn open(dir: &Path) -> Self {
        let path = dir.join(FILE);
        let (kept, broken) = match fastctx_platform::disk::read(&path) {
            Ok(bytes) => match serde_json::from_slice::<Kept>(&bytes) {
                Ok(kept) => (kept, false),
                Err(_) => (Kept::default(), true),
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => (Kept::default(), false),
            Err(_) => (Kept::default(), true),
        };
        let paused = Arc::new(kept.owed.clone());
        Self {
            path,
            kept: Mutex::new(kept),
            broken,
            paused: Mutex::new(paused),
            settling: Mutex::new(None),
            clearing: Mutex::new(()),
            released: Mutex::new(BTreeMap::new()),
            releases: std::sync::atomic::AtomicU64::new(0),
            selections: Mutex::new(BTreeMap::new()),
            listed: Mutex::new(std::collections::HashMap::new()),
        }
    }

    /// Where `scope` stands in being taken in again: what a pull notes as it
    /// begins, and gives back as it ends (`pulled_since`).
    pub(crate) fn release_mark(&self, scope: &str) -> Option<u64> {
        self.released.lock().get(scope).copied()
    }

    /// Whether a pull of `scope` begun at `mark` may mark it pulled whole: it
    /// was taken in again no later than that. If so, it is no longer kept as
    /// taken in again.
    pub(crate) fn pulled_since(&self, scope: &str, mark: Option<u64>) -> bool {
        let mut released = self.released.lock();
        if released.get(scope).copied() != mark {
            return false;
        }
        released.remove(scope);
        true
    }

    /// Marks `scope` pulled whole in `holding` (`Library::pulled`), its pull
    /// begun at `mark`, unless it was taken in again since: judged and marked
    /// under the lock taking in again holds, so neither goes between the
    /// other's looking and doing. Whether it was marked.
    pub(crate) fn mark_pulled(
        &self,
        library: &fastctx_content::v2::Library,
        scope: &str,
        holding: i64,
        mark: Option<u64>,
    ) -> Result<bool, String> {
        let _settling = self.settling.lock();
        if self.release_mark(scope) != mark {
            return Ok(false);
        }
        library.pulled(scope, holding).map_err(|error| error.to_string())?;
        self.pulled_since(scope, mark);
        Ok(true)
    }

    fn mark_released(&self, scope: &str) {
        let mark = self.releases.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        self.released.lock().insert(scope.to_string(), mark);
    }

    fn is_released(&self, scope: &str) -> bool {
        self.released.lock().contains_key(scope)
    }

    /// What is taken in here no more, as last settled: looked up, nothing
    /// read, on whatever thread.
    pub(crate) fn paused_now(&self) -> Arc<BTreeSet<String>> {
        self.paused.lock().clone()
    }

    fn selected(&self, hub: &str) -> Option<Arc<fastctx_client::history_storage::Selection>> {
        self.selections.lock().get(hub).cloned()
    }

    pub(super) fn awaiting_preferences(&self, hub: &str) -> bool {
        self.selected(hub).is_some_and(|s| s.require_complete().is_err())
    }

    fn follows(
        &self,
        library: &fastctx_content::v2::Library,
        hub: &str,
        scope: &str,
        account: &str,
        opened: i64,
    ) -> bool {
        if let Some(selection) = self.selected(hub)
            && let Some(follows) = selection.follows(library, scope, account, opened)
        {
            return follows;
        }
        self.state(hub, account, opened) == State::On
    }

    pub(crate) fn state(&self, hub: &str, account: &str, opened: i64) -> State {
        if let Some(selection) = self.selected(hub) {
            if selection.waiting(account, opened) {
                return State::Paused;
            }
            if let Some(pref) = selection.preference(account, opened) {
                return if pref.policy.history_on(&selection.device) == fastctx_types::storage::History::All {
                    State::On
                } else {
                    State::Paused
                };
            }
        }
        if self.broken {
            return State::On;
        }
        pinned(&self.kept.lock(), hub, account, opened).map_or(State::Paused, |p| p.state)
    }

    pub(crate) fn skips(&self, scope: &str, stream: &str) -> bool {
        !fastctx_client::history_storage::essential(stream) && self.paused_now().contains(scope)
    }

    /// Whether the owner pinned the account's state, and since when.
    pub(crate) fn pinned_at(&self, hub: &str, account: &str, opened: i64) -> Option<jiff::Timestamp> {
        pinned(&self.kept.lock(), hub, account, opened).map(|entry| entry.at)
    }

    /// Pins the state of `account@opened` of `hub` at the owner's word, or,
    /// `state` none, returns it to the default. Kept on disk before
    /// it holds; whether what it takes in changed.
    pub(crate) fn pin(&self, hub: &str, account: &str, opened: i64, state: Option<State>) -> std::io::Result<Set> {
        if self.broken {
            return Err(std::io::Error::other(format!("{} could not be read", self.path.display())));
        }
        let mut kept = self.kept.lock();
        let was = pinned(&kept, hub, account, opened).map_or(State::Paused, |entry| entry.state);
        let mut next = kept.clone();
        next.accounts.retain(|entry| !(entry.hub == hub && entry.account == account && entry.opened == opened));
        if let Some(state) = state {
            next.accounts.push(Entry {
                hub: hub.to_string(),
                account: account.to_string(),
                opened,
                state,
                source: Source::Owner,
                recent: true,
                at: jiff::Timestamp::now(),
            });
        }
        let after = state.unwrap_or(State::Paused);
        if next.accounts != kept.accounts {
            self.write(&next)?;
            *kept = next;
        }
        Ok(if after == was { Set::Unchanged } else { Set::Changed })
    }

    /// Whether the scopes `hub` lists this machine may hold, `keys` in
    /// order, are other than when last asked.
    pub(crate) fn listed_anew<'a>(&self, hub: &str, keys: impl Iterator<Item = &'a str>) -> bool {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        for key in keys {
            key.hash(&mut hasher);
        }
        let digest = hasher.finish();
        self.listed.lock().insert(hub.to_string(), digest) != Some(digest)
    }

    fn write(&self, kept: &Kept) -> std::io::Result<()> {
        let bytes = serde_json::to_vec_pretty(kept).map_err(std::io::Error::other)?;
        fastctx_platform::publish(&self.path, &bytes, fastctx_platform::Permissions::Private)
    }

    /// The scopes of the conversations on this machine found now and whole,
    /// one removed and not gone yet among them; an error where that of any
    /// cannot be told.
    fn hosted_now(&self, node: &Node) -> Result<BTreeSet<String>, String> {
        let mut scopes = BTreeSet::new();
        for record in node.residents.everyone() {
            match crate::timeline::scope_of(node, &record.id) {
                Ok(Some((_, scope))) => {
                    scopes.insert(scope);
                }
                Ok(None) => {}
                Err(failure) => return Err(format!("finding which conversations live here: {}", failure.message)),
            }
        }
        Ok(scopes)
    }
}

/// The owner's word on `account@opened` of `hub`, where it pinned one.
fn pinned<'a>(kept: &'a Kept, hub: &str, account: &str, opened: i64) -> Option<&'a Entry> {
    kept.accounts.iter().find(|entry| {
        entry.hub == hub && entry.account == account && entry.opened == opened && entry.source == Source::Owner
    })
}

/// Who the hub last listed as reading a scope held here, as the driver
/// keeps it (`session::discover`): `{"of": ["account@opened", …], …}`.
#[derive(Deserialize)]
struct Listed {
    #[serde(default)]
    of: Vec<String>,
}

/// The accounts a scope's readers here are, as the hub last listed them,
/// each with when it was opened; none where that cannot be read.
fn readers(scope: &HeldScope) -> Vec<(String, i64)> {
    let Some(listed) = scope.readers.as_deref().and_then(|text| serde_json::from_str::<Listed>(text).ok()) else {
        return Vec::new();
    };
    listed
        .of
        .iter()
        .filter_map(|one| {
            let (account, opened) = one.rsplit_once('@')?;
            Some((account.to_string(), opened.parse().ok()?))
        })
        .collect()
}

/// Whether `account@opened` is among the readers of `scope` here.
fn read_by(scope: &HeldScope, account: &str, opened: i64) -> bool {
    readers(scope).iter().any(|(one, at)| one == account && *at == opened)
}

/// The readers of `scope` the hub listed that are logged in here now, each
/// the account opened when it was listed.
fn readers_here(node: &Node, scope: &HeldScope) -> Vec<(String, i64)> {
    let Some(link) = node.links().into_iter().find(|link| Some(link.membership().id.as_str()) == scope.hub.as_deref())
    else {
        return Vec::new();
    };
    let view = link.view();
    let logins: std::collections::BTreeMap<String, i64> = node
        .accounts_on(&link, &fastctx_types::access::Acting::Here)
        .into_iter()
        .filter_map(|account| {
            let opened = view.directory.account(&account)?.opened.as_millisecond();
            Some((account.to_string(), opened))
        })
        .collect();
    readers(scope).into_iter().filter(|(account, opened)| logins.get(account) == Some(opened)).collect()
}

/// Whether nothing of `scope` is to be taken in here now: a conversation's,
/// every reader of which logged in here paused it, which does not live here
/// and is not being taken over here. `only`, where given, is the one
/// account it is read as: whether that one paused it decides. Where
/// anything of it cannot be told, it is taken in. Call on a thread that may
/// block: it reads the library, and may keep a first word.
fn paused(node: &Node, scope: &HeldScope, only: Option<&fastctx_types::AccountName>) -> bool {
    let Some(assets) = node.assets.as_ref() else { return false };
    // A conversation's alone, a machine's or a body's: a body's log and
    // records, the hub's log and what an account keeps are taken in as
    // before.
    if !fastctx_types::assets::of_conversation(&scope.key) {
        return false;
    }
    let Some(hub) = scope.hub.as_deref() else { return false };
    let mut readers = readers_here(node, scope);
    if let Some(only) = only {
        readers.retain(|(account, _)| account == only.as_str());
    }
    if readers.is_empty() {
        return false;
    }
    if readers.iter().any(|(account, opened)| assets.copies.follows(&assets.library, hub, &scope.key, account, *opened))
    {
        return false;
    }
    // A first listing can precede the first timeline frame. A cached set of
    // homes could pause a new local conversation until the next full pull.
    if lives_here(node, &scope.key) {
        return false;
    }
    // A job run here need not pull its parent. A timeline handed over
    // only partly, however, must be settled by its publisher.
    assets.library.orderer(&scope.key, "timeline").is_ok_and(|owner| owner != Some(assets.device()))
}

/// Works out again what is taken in here no more, and keeps what that owes:
/// a scope paused now owes a whole pull; one owing it that is taken in again
/// is marked not pulled whole, then read here no more as a copy until it is
/// pulled whole again, each stream from where it stands here; one not held
/// any more owes nothing. What is owed is kept on disk before what is
/// paused is published: where it cannot be, what was published stays, and
/// why is said. The scopes paused, as published. Call on a thread that may
/// block.
pub(crate) fn settle(node: &Arc<Node>, now_rather: bool) -> Result<Arc<BTreeSet<String>>, String> {
    let Some(assets) = node.assets.as_ref() else { return Ok(Default::default()) };
    let mut last = assets.copies.settling.lock();
    if !now_rather && last.is_some_and(|at| at.elapsed() < SETTLE_AGAIN) {
        return Ok(assets.copies.paused_now());
    }
    *last = Some(Instant::now());
    let mut selections = BTreeMap::new();
    for link in node.links() {
        let selection = fastctx_client::history_storage::Selection::inspect(&assets.library, &link)?;
        selections.insert(link.hub().to_string(), Arc::new(selection));
    }
    *assets.copies.selections.lock() = selections;
    let held = assets.library.held_scopes().map_err(|error| format!("listing the scopes held here: {error}"))?;
    let held_keys: BTreeSet<&str> = held.iter().map(|scope| scope.key.as_str()).collect();
    let mut now: BTreeSet<String> =
        held.iter().filter(|scope| paused(node, scope, None)).map(|scope| scope.key.clone()).collect();
    let owed = assets.copies.kept.lock().owed.clone();
    let mut released = BTreeSet::new();
    // Those that could not be marked stay paused, and are said.
    let mut unmarked: Option<(usize, String)> = None;
    for key in &owed {
        if !held_keys.contains(key.as_str()) || now.contains(key) {
            continue;
        }
        // Taken in again: not read here before it is pulled whole again, by
        // a pull begun from now on.
        match assets.library.forget_pulled_of(key) {
            Ok(()) => {
                assets.copies.mark_released(key);
                released.insert(key.clone());
            }
            Err(error) => {
                now.insert(key.clone());
                let (count, _) = unmarked.get_or_insert_with(|| (0, error.to_string()));
                *count += 1;
            }
        }
    }
    let still: BTreeSet<String> = owed.iter().filter(|key| held_keys.contains(key.as_str())).cloned().collect();
    let next_owed: BTreeSet<String> =
        still.into_iter().filter(|key| !released.contains(key)).chain(now.iter().cloned()).collect();
    if next_owed != owed && !assets.copies.broken {
        let mut kept = assets.copies.kept.lock();
        let mut next = kept.clone();
        next.owed = next_owed;
        // Not kept, nothing newly paused is published: a scope passed by
        // while what it owes was not kept would be read whole after.
        assets.copies.write(&next).map_err(|error| format!("keeping what the copies here owe: {error}"))?;
        *kept = next;
    }
    let now = Arc::new(now);
    // Swapped alone under the lock; compared, and the last let go, outside.
    let was = std::mem::replace(&mut *assets.copies.paused.lock(), now.clone());
    let changed = *was != *now;
    drop(was);
    if !released.is_empty() {
        let mut relook = assets.relook.lock();
        relook.extend(released.iter().cloned());
    }
    if changed {
        assets.metadata_moved.send_modify(|count| *count = count.wrapping_add(1));
    }
    if !released.is_empty() {
        for link in node.links() {
            super::session::wake(node, link.hub(), "copies_released");
        }
    }
    if let Some((count, first)) = unmarked {
        return Err(format!(
            "{count} conversations stay paused, as they could not be marked to be pulled again: {first}"
        ));
    }
    Ok(now)
}

/// Whether nothing of `scope` is taken in here now, for a reader on
/// whatever thread it runs: what was last settled is looked up, and
/// nothing is read from the disk or the library.
pub(crate) fn paused_here(node: &Node, scope: &HeldScope) -> bool {
    // Taken in again and not pulled whole since: what was looked up of it
    // before it was taken in may say pulled whole still.
    node.assets
        .as_ref()
        .is_some_and(|assets| assets.copies.paused_now().contains(&scope.key) || assets.copies.is_released(&scope.key))
}

/// Install a current directory entry, including for a conversation
/// whose local history was cleared. Do not reintroduce deleted homes.
pub(crate) fn hold_listed(
    node: &Node,
    scope: &str,
    (network, description, revision): (&fastctx_content::v2::Network, Vec<u8>, i64),
    (holds, said): (&str, &str),
) -> Result<bool, String> {
    let assets = node.assets.as_ref().ok_or("the asset library is unavailable")?;
    let _clearing = assets.copies.clearing.lock();
    // A conversation of this machine's deleted here, or being: not held anew.
    if let Some(id) = conversation_of(scope)
        && born_here(node, scope)
        && (node.residents.is_deleting(&id) || node.residents.deleted(&id).is_some())
    {
        return Ok(false);
    }
    let here = assets.library.held_listing(scope).map_err(|error| error.to_string())?;
    if here.as_ref().map(|listing| listing.description.as_slice()) != Some(description.as_slice()) {
        if assets
            .library
            .install_listed(network, scope, description, revision)
            .map_err(|error| error.to_string())?
            .is_none()
        {
            return Ok(false);
        }
        // Held again: a timeline that waited for it is brought now
        // (`timeline::tail::Produced::waits_listing`).
        if here.is_none()
            && let Some(id) = conversation_of(scope)
        {
            crate::timeline::described(node, &id);
        }
    }
    let listed = here.as_ref().map(|listing| (listing.allowed.as_deref(), listing.readers.as_deref()));
    if listed != Some((Some(holds), Some(said))) {
        assets.library.allow(scope, holds, said).map_err(|error| error.to_string())?;
    }
    Ok(true)
}

/// Whether `scope` may be of a conversation born on this machine: under its
/// name now or one it had on that network (`c/hub/machine/id`), or one born
/// on no machine named (`c/hub/-/account/id`), whose account and id another
/// machine's meets no more than it meets this one's.
fn born_here(node: &Node, scope: &str) -> bool {
    let mut parts = scope.split('/');
    let (Some("c"), Some(hub), Some(machine)) = (parts.next(), parts.next(), parts.next()) else { return false };
    if machine == "-" || node.machine().as_str() == machine {
        return true;
    }
    node.links().into_iter().filter(|link| link.hub().as_str() == hub).any(|link| {
        let me = link.membership().name.clone();
        me.as_str() == machine
            || link
                .view()
                .directory
                .member(&me)
                .is_some_and(|member| member.was.iter().any(|was| was.as_str() == machine))
    })
}

/// The conversation a conversation's scope is of, by the end of its key.
fn conversation_of(scope: &str) -> Option<fastctx_types::ResidentId> {
    if !fastctx_types::assets::of_conversation(scope) {
        return None;
    }
    fastctx_types::ResidentId::try_from(scope.rsplit('/').next()?).ok()
}

/// Whether the conversation of `scope` lives here now, or is being taken in
/// to live here: as found now, not as last found.
fn lives_here(node: &Node, scope: &str) -> bool {
    let Some(assets) = node.assets.as_ref() else { return false };
    conversation_of(scope).is_some_and(|id| node.residents.knows(&id))
        || assets.adopting.lock().contains(scope)
        || assets.takeovers.lock().iter().any(|(taken, _)| taken == scope)
}

/// Release only history that all readers stopped following. A caller
/// confirming a preview can name only those exact holding periods.
pub(crate) fn clear(
    node: &Arc<Node>,
    hub: &str,
    account: &str,
    apply: bool,
    only: Option<&BTreeSet<(String, i64)>>,
    still: Option<&dyn Fn() -> Result<(), String>>,
) -> Result<fastctx_types::data::Cleared, String> {
    let assets = node.assets.as_ref().ok_or("the asset library is unavailable")?;
    let link = node
        .links()
        .into_iter()
        .find(|link| link.hub().as_str() == hub)
        .ok_or_else(|| format!("this machine is on no network of the hub {hub}"))?;
    let name = fastctx_types::AccountName::try_from(account.to_string()).map_err(|error| error.to_string())?;
    let opened = link
        .view()
        .directory
        .account(&name)
        .map(|found| found.opened.as_millisecond())
        .ok_or_else(|| format!("there is no account {account} on {hub}"))?;
    let _clearing = assets.copies.clearing.lock();
    let _settling = assets.copies.settling.lock();
    if link.view().storage {
        let current = fastctx_client::history_storage::Selection::read(&assets.library, &link)?;
        let settled = assets.copies.selected(hub).ok_or("the history selection is not ready")?;
        settled.require_complete()?;
        if !settled.same_policies(&current) {
            return Err("the storage preferences changed; try again after synchronization".into());
        }
    }
    if let Some(still) = still {
        still()?;
    }
    let living = assets.copies.hosted_now(node)?;
    let held = assets.library.held_scopes().map_err(|error| error.to_string())?;
    let eligible = held.iter().filter(|scope| {
        scope.hub.as_deref() == Some(hub)
            && only.is_none_or(|only| only.contains(&(scope.key.clone(), scope.holding)))
            && !living.contains(&scope.key)
            && read_by(scope, account, opened)
            && paused(node, scope, None)
    });
    let cleared = fastctx_client::history_cache::clear(&assets.library, eligible, assets.device(), apply, |scope| {
        !lives_here(node, &scope.key) && paused(node, scope, None)
    })?;
    drop(_settling);
    drop(_clearing);
    if apply && cleared.scopes > 0 {
        super::upkeep::wake(node);
    }
    if apply && (still.is_none() || cleared.scopes > 0) {
        fastctx_client::cache::Cache::under(&node.root)
            .and_then(|cache| {
                cache.withdraw_last_pages(link.hub(), |page| {
                    page.account != name
                        || page.opened != opened
                        || only.is_some_and(|set| !set.contains(&(page.scope.clone(), page.holding)))
                })
            })
            .map_err(|error| error.to_string())?;
    }
    Ok(cleared)
}

/// What the machine's owner asks of the copies here (`RemoteCall::Copies`,
/// or the user here by `Call::MachineCopies`): asked over the network of
/// `through`, only that network's copies are answered for or changed — its
/// hub vouched for the asker, no other did. Call on a thread that may block.
pub(crate) fn asked(
    node: &Arc<Node>,
    ask: fastctx_types::data::CopiesAsk,
    through: Option<(&fastctx_types::access::HubId, &fastctx_types::AccountName)>,
) -> Result<fastctx_types::data::CopiesAnswer, String> {
    use fastctx_types::data::{CopiesAnswer, CopiesAsk};
    let within = |hub: &str| match through {
        Some((through, _)) if through.as_str() != hub => {
            Err(format!("asked over the network of {}, only its copies are managed from there", through.as_str()))
        }
        _ => Ok(()),
    };
    // Asked from afar, as the machine's owner: so still as it is done.
    let still = || match through {
        Some((hub, caller)) => owned_by(node, hub, caller),
        None => Ok(()),
    };
    let reported = || {
        let mut accounts = report(node);
        if let Some((through, _)) = through {
            accounts.retain(|one| one.hub == through.as_str());
        }
        accounts
    };
    match ask {
        CopiesAsk::Report => Ok(CopiesAnswer::Report { accounts: reported() }),
        CopiesAsk::Set { hub, account, on, auto } => {
            within(&hub)?;
            let state = (!auto).then_some(if on { State::On } else { State::Paused });
            set_here_as(node, &hub, &account, None, state, Some(&still))?;
            Ok(CopiesAnswer::Report { accounts: reported() })
        }
        CopiesAsk::Clear { hub, account, apply, only } => {
            within(&hub)?;
            let only: Option<BTreeSet<(String, i64)>> =
                only.map(|held| held.into_iter().map(|one| (one.scope, one.holding)).collect());
            clear(node, &hub, &account, apply, only.as_ref(), Some(&still)).map(CopiesAnswer::Cleared)
        }
    }
}

/// Whether this machine is `caller`'s on the network of `hub`, as its
/// directory says now, and why not: a view from before the link was last
/// made again is no word on it.
fn owned_by(
    node: &Node,
    hub: &fastctx_types::access::HubId,
    caller: &fastctx_types::AccountName,
) -> Result<(), String> {
    let Some(link) = node.links().into_iter().find(|link| link.hub() == hub) else {
        return Err("this machine is not on that network now".into());
    };
    if !link.view_current() {
        return Err("this machine is connecting to its hub again: ask again in a moment".into());
    }
    let me = link.membership().name.clone();
    if link.view().directory.member(&me).is_some_and(|member| member.home.as_ref() == Some(caller)) {
        Ok(())
    } else {
        Err(format!("this machine is no longer {caller}'s"))
    }
}

/// The same of `machine`, this one or another of the network's: there,
/// only its owner is answered (`admission`).
pub(crate) async fn machine(
    node: &Arc<Node>,
    acting: &fastctx_types::access::Acting,
    machine: fastctx_types::access::Written,
    ask: fastctx_types::data::CopiesAsk,
) -> Result<fastctx_types::data::CopiesAnswer, fastctx_types::ipc::Failure> {
    use fastctx_types::ipc::Failure;
    if node.is_here(&machine) {
        let asking = node.clone();
        return fastctx_platform::task::spawn_blocking(move || asked(&asking, ask, None))
            .await
            .map_err(|error| Failure::new(error.to_string()))?
            .map_err(Failure::not_run);
    }
    let call = fastctx_types::remote::RemoteCall::Copies { ask };
    match node
        .call(acting, &machine, fastctx_types::access::Purpose::Hands, call)
        .await
        .map_err(|error| Failure::new(error.to_string()))??
    {
        fastctx_types::remote::RemoteReply::Copies(answer) => Ok(answer),
        _ => Err(Failure::new(format!("{machine} answered something other than its copies"))),
    }
}

/// Each account logged in here, on each hub: whether it takes in its copies,
/// and how many of the scopes it reads are taken in here no more. Call on a
/// thread that may block.
pub(crate) fn report(node: &Node) -> Vec<fastctx_types::data::CopiesOf> {
    let Some(assets) = node.assets.as_ref() else { return Vec::new() };
    let held = assets.library.held_scopes().unwrap_or_default();
    let paused = assets.copies.paused_now();
    let mut found = Vec::new();
    for link in node.links() {
        let hub = link.hub().as_str().to_string();
        let view = link.view();
        let Some(me) = view.me() else { continue };
        for account in &me.logins {
            let Some(opened) = view.directory.account(account).map(|found| found.opened.as_millisecond()) else {
                continue;
            };
            let state = assets.copies.state(&hub, account.as_str(), opened);
            let chosen = assets.copies.selected(&hub);
            let setting = chosen.as_ref().and_then(|s| s.preference(account.as_str(), opened));
            let pinned = setting.map(|p| p.at).or_else(|| assets.copies.pinned_at(&hub, account.as_str(), opened));
            let paused_here: Vec<&HeldScope> = held
                .iter()
                .filter(|scope| scope.hub.as_deref() == Some(hub.as_str()) && paused.contains(&scope.key))
                .filter(|scope| read_by(scope, account.as_str(), opened))
                .collect();
            let paused_scopes = paused_here.len();
            let paused_bytes = paused_here
                .iter()
                .filter_map(|scope| assets.library.history_size(scope).ok())
                .map(|size| size.bytes())
                .sum();
            found.push(fastctx_types::data::CopiesOf {
                hub: hub.clone(),
                account: account.to_string(),
                opened,
                selection: (view.storage && fastctx_net::storage::owned(me, account)).then(|| {
                    use fastctx_types::storage::History;
                    let device = fastctx_net::storage::id(me);
                    let policy = setting.map(|s| &s.policy);
                    fastctx_types::data::CopySelection {
                        history: policy
                            .map_or(if state == State::On { History::All } else { History::OnDemand }, |p| {
                                p.history_on(&device)
                            }),
                        pinned: policy.and_then(|p| p.pinned.get(&device)).map_or(0, BTreeSet::len),
                        archive: policy.is_some_and(|p| p.archive.as_deref() == Some(&device)),
                        device,
                    }
                }),
                on: state == State::On,
                source: Some(if pinned.is_some() { "owner" } else { "used" }.into()),
                at: pinned,
                paused_scopes: paused_scopes as u64,
                paused_bytes,
            });
        }
    }
    found
}

/// Pins whether `account` of the hub `hub`, logged in here, takes in all its
/// copies here or only those requested. Passing `None` restores the default.
/// Settle what follows
/// before it answers: paused, nothing more of them comes down from now on,
/// but for what is under way already; taken in again, they are pulled whole
/// before they are read here. `opened`, where given, is when the account the
/// asker means was opened: one made again since is not it. Call on a thread
/// that may block.
pub(crate) fn set_here(
    node: &Arc<Node>,
    hub: &str,
    account: &str,
    opened: Option<i64>,
    state: Option<State>,
) -> Result<Set, String> {
    set_here_as(node, hub, account, opened, state, None)
}

/// Settings have arrived through the account mirror. Reconsider even
/// scopes explicitly cleared before the user selected them again.
pub(crate) fn changed(node: &Arc<Node>, hub: &fastctx_types::access::HubId) {
    let (node, hub) = (node.clone(), hub.clone());
    fastctx_platform::task::spawn(async move {
        let (checking, network) = (node.clone(), hub.clone());
        let settled = fastctx_platform::task::blocking(move || {
            let (Some(assets), Some(link)) = (&checking.assets, checking.link_of(&network)) else { return Ok(false) };
            let previous = assets.copies.selected(network.as_str());
            let current = fastctx_client::history_storage::Selection::inspect(&assets.library, &link)?;
            if previous.is_none_or(|was| !was.same_policies(&current)) {
                settle(&checking, true)?;
                return Ok::<bool, String>(true);
            }
            Ok(false)
        })
        .await;
        match settled {
            Ok(true) => (),
            Ok(false) => return,
            Err(why) => {
                node.log.line(format_args!("applying storage preferences: {why}"));
                return;
            }
        }
        if let Some(assets) = node.assets.as_ref() {
            assets.forget_listing(&hub);
            super::session::wake(&node, &hub, "storage_preferences");
            super::upkeep::wake(&node);
        }
    });
}

/// `set_here`, whoever asked from afar asked still as its turn comes
/// (`still`), under the lock a clearing holds.
fn set_here_as(
    node: &Arc<Node>,
    hub: &str,
    account: &str,
    opened: Option<i64>,
    state: Option<State>,
    still: Option<&dyn Fn() -> Result<(), String>>,
) -> Result<Set, String> {
    let Some(assets) = node.assets.as_ref() else { return Err("the asset library is unavailable".into()) };
    let link = node
        .links()
        .into_iter()
        .find(|link| link.hub().as_str() == hub)
        .ok_or_else(|| format!("this machine is on no network of the hub {hub}"))?;
    let name = fastctx_types::AccountName::try_from(account.to_string()).map_err(|error| error.to_string())?;
    let now = {
        let view = link.view();
        if !view.me().is_some_and(|me| me.logins.contains(&name)) {
            return Err(format!("{account} is not logged in here on {hub}"));
        }
        view.directory
            .account(&name)
            .map(|found| found.opened.as_millisecond())
            .ok_or_else(|| format!("there is no account {account} on {hub}"))?
    };
    if opened.is_some_and(|opened| opened != now) {
        return Err(format!("{account} on {hub} was made again since"));
    }
    let set = {
        // Not while copies are let go: one that found the account paused
        // lets none go after it is taken in again.
        let _clearing = assets.copies.clearing.lock();
        if let Some(still) = still {
            still()?;
        }
        if link.view().storage
            && fastctx_client::history_storage::preferences(&assets.library, hub, &name, now)?.is_some()
        {
            return Err("history is managed in Storage & sync for this account".into());
        }
        assets.copies.pin(hub, account, now, state).map_err(|error| error.to_string())?
    };
    // Kept; what follows is settled again at every pass should it not be now.
    let settled = settle(node, true);
    // A legacy client that chose full history expects a new listing.
    if assets.copies.state(hub, account, now) == State::On && set == Set::Changed {
        assets.forget_listing(link.hub());
        super::session::wake(node, link.hub(), "copies_taken_in");
    }
    settled.map_err(|error| format!("kept, but what follows is not settled yet: {error}"))?;
    Ok(set)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("fastctx-copies-{name}-{}", std::process::id()));
        let _ = fastctx_platform::disk::remove_dir_all(&dir);
        fastctx_platform::disk::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn what_is_owed_is_paused_as_the_node_starts() {
        let dir = dir("owed");
        let kept = Kept { owed: ["c/h/m/r".to_string()].into_iter().collect(), ..Kept::default() };
        fastctx_platform::disk::write(dir.join(FILE), serde_json::to_vec(&kept).unwrap()).unwrap();
        let copies = Copies::open(&dir);
        assert!(copies.paused_now().contains("c/h/m/r"));
        let _ = fastctx_platform::disk::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_not_read_pauses_nothing() {
        let dir = dir("broken");
        fastctx_platform::disk::write(dir.join(FILE), b"not json").unwrap();
        let copies = Copies::open(&dir);
        assert_eq!(copies.state("h", "a", 1), State::On);
        assert!(copies.pin("h", "a", 1, Some(State::Paused)).is_err());
        assert!(copies.paused_now().is_empty());
        assert_eq!(fastctx_platform::disk::read(dir.join(FILE)).unwrap(), b"not json");
        let _ = fastctx_platform::disk::remove_dir_all(&dir);
    }

    #[test]
    fn readers_as_the_driver_keeps_them() {
        let scope = HeldScope {
            key: "c/h/m/r".into(),
            holding: 1,
            pulled: Some(1),
            allowed: None,
            // As `session::discover` keeps it.
            readers: Some(r#"{"of":["ada@12","bob@34","not one"],"frozen":false}"#.into()),
            hub: Some("h".into()),
            description: None,
        };
        assert_eq!(readers(&scope), vec![("ada".to_string(), 12), ("bob".to_string(), 34)]);
        assert!(read_by(&scope, "bob", 34));
        assert!(!read_by(&scope, "bob", 35));
        // Kept otherwise, read as no one.
        let plain = HeldScope { readers: Some("ada@12".into()), ..scope };
        assert!(readers(&plain).is_empty());
    }
}
