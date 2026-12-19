//! One decision for desktop and embedded replicas. Read the small account
//! preferences once per pass. All conversation readers still have to meet
//! the current directory and holding rules before this selection applies.

use fastctx_content::ObjectRef;
use fastctx_content::v2::{AccountSettings, ConversationMeta, Kind as _, Library, item_of};
use fastctx_net::{link::Link, storage::id};
use fastctx_types::{
    AccountName, ResidentId,
    storage::{History, KEY, KIND, Policy},
};
use std::collections::BTreeMap;

#[derive(Clone)]
pub struct Preference {
    pub policy: Policy,
    pub at: jiff::Timestamp,
    pub version: u64,
}

pub fn preferences(
    library: &Library,
    hub: &str,
    account: &AccountName,
    opened: i64,
) -> Result<Option<Preference>, String> {
    match preference(library, hub, account, opened)? {
        Local::Read(value) => Ok(value),
        Local::Missing(..) => Err(PENDING.into()),
    }
}

const PENDING: &str = "the storage preferences have not arrived yet";

enum Local {
    Read(Option<Preference>),
    Missing(String, ObjectRef),
}

fn preference(library: &Library, hub: &str, account: &AccountName, opened: i64) -> Result<Local, String> {
    let scope = fastctx_types::assets::records_key(hub, account, opened);
    let Some(entry) =
        library.item(&scope, AccountSettings::STREAM, &item_of(&format!("{KIND}/{KEY}"))).map_err(|e| e.to_string())?
    else {
        return Ok(Local::Read(None));
    };
    let body = match entry.objects.as_slice() {
        [] => entry.body,
        [object] if object.size <= (fastctx_types::storage::POLICY_BYTES + 4096) as u64 => {
            match library.size(&object.hash).map_err(|e| e.to_string())? {
                Some(size) if size == object.size => library.read_whole(object).map_err(|e| e.to_string())?,
                Some(_) => return Err("storage preferences have an unexpected length".into()),
                None => return Ok(Local::Missing(scope, *object)),
            }
        }
        _ => return Err("invalid storage preferences object".into()),
    };
    let record: fastctx_types::account_records::Record = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
    if record.metadata.deleted {
        return Ok(Local::Read(None));
    }
    if record.metadata.kind != KIND || record.metadata.key != KEY {
        return Err("unexpected account storage preferences".into());
    }
    let policy: Policy = serde_json::from_value(record.body).map_err(|e| e.to_string())?;
    policy.validate()?;
    Ok(Local::Read(Some(Preference { policy, at: record.metadata.at, version: record.metadata.version })))
}

#[derive(Default)]
pub struct Selection {
    pub device: String,
    accounts: BTreeMap<(String, i64), Preference>,
    active: BTreeMap<ResidentId, Option<i64>>,
    pending: BTreeMap<(String, i64), (String, ObjectRef)>,
}

impl Selection {
    /// Cache removal needs the selection of every reader, including pins.
    pub fn read(library: &Library, link: &Link) -> Result<Self, String> {
        let selection = Self::inspect(library, link)?;
        selection.require_complete()?;
        Ok(selection)
    }

    pub fn require_complete(&self) -> Result<(), String> {
        if self.pending.is_empty() { Ok(()) } else { Err(PENDING.into()) }
    }

    /// Replication must keep pulling essential records while the policy's
    /// own object is in transit. Never infer a default from a missing object.
    pub fn inspect(library: &Library, link: &Link) -> Result<Self, String> {
        let view = link.view();
        let mut selection = Self::default();
        let Some(me) = view.me() else { return Ok(selection) };
        selection.device = id(me);
        if view.storage {
            for name in &me.logins {
                let Some(account) = view.account(name).filter(|a| !a.locked) else { continue };
                let opened = account.opened.as_millisecond();
                match preference(library, view.hub.as_str(), name, opened)? {
                    Local::Read(Some(pref)) => {
                        selection.accounts.insert((name.to_string(), opened), pref);
                    }
                    Local::Read(None) => {}
                    Local::Missing(scope, object) => {
                        selection.pending.insert((name.to_string(), opened), (scope, object));
                    }
                }
            }
        }
        if selection.accounts.values().any(|p| matches!(p.policy.history_on(&selection.device), History::Recent { .. }))
        {
            for state in link.afoot_now().into_values() {
                for resident in state.seen.residents.into_values() {
                    let at = crate::town::latest(&resident).as_millisecond();
                    // When two sources advertise the same resident name,
                    // rely on each scope's own activity record instead.
                    selection.active.entry(resident.about.id).and_modify(|time| *time = None).or_insert(Some(at));
                }
            }
        }
        Ok(selection)
    }

    /// The writer assigns a new version to each account policy change.
    pub fn same_policies(&self, other: &Self) -> bool {
        self.device == other.device
            && self.pending == other.pending
            && self.accounts.len() == other.accounts.len()
            && self
                .accounts
                .iter()
                .all(|(key, value)| other.accounts.get(key).is_some_and(|entry| entry.version == value.version))
    }

    pub fn waiting(&self, name: &str, opened: i64) -> bool {
        self.pending.contains_key(&(name.to_owned(), opened))
    }

    pub(crate) fn missing(&self) -> Vec<(String, ObjectRef)> {
        self.pending.values().cloned().collect()
    }

    pub fn preference(&self, name: &str, opened: i64) -> Option<&Preference> {
        self.accounts.get(&(name.to_owned(), opened))
    }

    pub fn follows(&self, library: &Library, scope: &str, name: &str, opened: i64) -> Option<bool> {
        let policy = &self.preference(name, opened)?.policy;
        let id = ResidentId::try_from(scope.rsplit('/').next()?).ok()?;
        let at = if matches!(policy.history_on(&self.device), History::Recent { .. }) {
            self.active.get(&id).copied().flatten().or_else(|| last_activity(library, scope))
        } else {
            None
        };
        Some(policy.follows(&self.device, scope, at, jiff::Timestamp::now().as_millisecond()))
    }
}

pub fn last_activity(library: &Library, scope: &str) -> Option<i64> {
    let here = library.item(scope, ConversationMeta::STREAM, b"place").ok()??;
    let value = serde_json::from_slice::<serde_json::Value>(&here.body).ok()?;
    value["active_ms"].as_i64()
}

pub use fastctx_content::v2::history_cache::essential;

/// Only shared hashes need a source comparison. A hub-owned reference
/// or a connected ordering machine can supply the bytes now.
pub fn reachable(link: &Link) -> impl FnMut(&str, &str, Option<[u8; 32]>) -> bool + use<> {
    let direct = link.asset_version() >= fastctx_types::assets::DIRECT;
    let view = link.view();
    let online = std::cell::OnceCell::new();
    move |scope, stream, orderer| {
        !direct
            || !fastctx_types::assets::of_conversation(scope)
            || fastctx_content::v2::hub_orders(stream)
            || orderer.is_some_and(|key| {
                online
                    .get_or_init(|| {
                        view.directory
                            .members
                            .iter()
                            .filter(|member| member.online && member.name != view.me)
                            .map(|member| *member.key.as_bytes())
                            .collect::<std::collections::HashSet<_>>()
                    })
                    .contains(&key)
            })
    }
}
