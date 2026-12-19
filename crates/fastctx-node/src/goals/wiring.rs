//! Connects the goal runtime to the account records and named context the
//! records line provides: a goal is a `goal`-kind account record keyed by its
//! conversation, and its live state rides a "goal" context block.

use std::sync::{Arc, Weak};

use fastctx_net::link::Link;
use fastctx_net::link::account_records::RecordWatch;
use fastctx_types::ResidentId;
use fastctx_types::access::HubAccount;
use fastctx_types::account_records::{Request, Response, Watched};
use fastctx_types::ipc::Failure;
use serde_json::Value;

use super::context::Context;
use super::records::{Changed, Changes, Exchanged, Record, Records, Reply};
use crate::Node;

/// Account records reached through this machine's link to the account's hub.
struct AccountRecords {
    node: Weak<Node>,
}

impl AccountRecords {
    fn link(&self, account: &HubAccount) -> Result<Arc<Link>, Failure> {
        let node = self.node.upgrade().ok_or_else(|| Failure::new("the node has gone"))?;
        node.link_of(&account.hub).ok_or_else(|| Failure::not_run("the account's network is not connected"))
    }
}

impl Records for AccountRecords {
    fn available(&self) -> bool {
        true
    }

    fn read<'a>(&'a self, account: &'a HubAccount, kind: &'a str, key: &'a str) -> Reply<'a, Option<Record>> {
        Box::pin(async move {
            let link = self.link(account)?;
            match crate::record_access::ask(&link, account, Request::Read { kind: kind.into(), key: key.into() })
                .await?
            {
                Response::Read { record: Some(record) } => Ok(Some(Record {
                    version: record.metadata.version,
                    body: if record.metadata.deleted { None } else { Some(record.body) },
                })),
                Response::Read { record: None } => Ok(None),
                _ => Err(Failure::new("the hub answered another account-records reply")),
            }
        })
    }

    fn list<'a>(&'a self, account: &'a HubAccount, kind: &'a str) -> Reply<'a, Vec<Changed>> {
        Box::pin(async move {
            let link = self.link(account)?;
            match crate::record_access::ask(&link, account, Request::List { kind: kind.into() }).await? {
                Response::Listed { entries } => {
                    Ok(entries.into_iter().map(|m| Changed { key: m.key, version: m.version }).collect())
                }
                _ => Err(Failure::new("the hub answered another account-records reply")),
            }
        })
    }

    fn exchange<'a>(
        &'a self,
        account: &'a HubAccount,
        kind: &'a str,
        key: &'a str,
        expected: Option<u64>,
        body: Option<Value>,
    ) -> Reply<'a, Exchanged> {
        Box::pin(async move {
            let link = self.link(account)?;
            let request = match body {
                Some(body) => Request::Write { kind: kind.into(), key: key.into(), expected, body },
                None => Request::Delete { kind: kind.into(), key: key.into(), expected },
            };
            match crate::record_access::ask(&link, account, request).await? {
                Response::Written { metadata } => Ok(Exchanged::Written { version: metadata.version }),
                Response::Conflict { current } => Ok(Exchanged::Conflict { current: current.map(|m| m.version) }),
                _ => Err(Failure::new("the hub answered another account-records reply")),
            }
        })
    }

    fn watch<'a>(&'a self, account: &'a HubAccount, kind: &'a str) -> Reply<'a, Box<dyn Changes>> {
        Box::pin(async move {
            let link = self.link(account)?;
            let watch = link.watch_account_records(account.account.clone(), kind.into()).map_err(Failure::new)?;
            let given =
                (!self.node.upgrade().is_some_and(|node| node.earlier.goal_lists_whole())).then(Default::default);
            Ok(Box::new(RecordChanges { watch, given, whole_at: None }) as Box<dyn Changes>)
        })
    }
}

/// How long a goal watch goes giving only the keys whose version moved, before
/// it gives every key again whatever its version.
const GIVEN_WHOLE: std::time::Duration = std::time::Duration::from_secs(6 * 60 * 60);

/// The account-records watch, as the goal runtime's change stream: a reconnect
/// or a lag begins again with the current keys. The watch lists them all
/// afresh at every reconnect and every change of the directory, on every
/// machine at once; of each such list only the keys whose version moved since
/// they were last given are given again, and every key now and then
/// (`GIVEN_WHOLE`), as what reading one of them decides may hang on others.
struct RecordChanges {
    watch: RecordWatch,
    /// The version each key was last given at; none where every list is
    /// given whole (`earlier-ways.json`, `goal_lists`).
    given: Option<std::collections::HashMap<String, u64>>,
    /// When every key was last given whatever its version.
    whole_at: Option<std::time::Instant>,
}

impl Changes for RecordChanges {
    fn next(&mut self) -> Reply<'_, Vec<Changed>> {
        Box::pin(async move {
            match self.watch.next().await.map_err(Failure::new)? {
                Watched::Reload => Err(Failure::new("expected a goal list")),
                Watched::Current { entries } => {
                    let rows: Vec<Changed> =
                        entries.into_iter().map(|m| Changed { key: m.key, version: m.version }).collect();
                    let Some(given) = self.given.as_mut() else { return Ok(rows) };
                    let whole = self.whole_at.is_none_or(|at| at.elapsed() >= GIVEN_WHOLE);
                    if whole {
                        self.whole_at = Some(std::time::Instant::now());
                    }
                    let was = std::mem::replace(given, rows.iter().map(|row| (row.key.clone(), row.version)).collect());
                    let mut changed: Vec<_> =
                        rows.into_iter().filter(|row| whole || was.get(&row.key) != Some(&row.version)).collect();
                    // A withdrawal may be the only event missed during a
                    // disconnect. Re-read its authoritative tombstone.
                    changed.extend(
                        was.into_keys().filter(|key| !given.contains_key(key)).map(|key| Changed { key, version: 0 }),
                    );
                    Ok(changed)
                }
                Watched::Changed { metadata } => {
                    let Some(given) = self.given.as_mut() else {
                        return Ok(vec![Changed { key: metadata.key, version: metadata.version }]);
                    };
                    if metadata.deleted {
                        given.remove(&metadata.key);
                        return Ok(vec![Changed { key: metadata.key, version: metadata.version }]);
                    }
                    if given.insert(metadata.key.clone(), metadata.version) == Some(metadata.version) {
                        return Ok(Vec::new());
                    }
                    // Every key given again with the first change after its
                    // time came, no list having come meanwhile to give them.
                    if self.whole_at.is_some_and(|at| at.elapsed() >= GIVEN_WHOLE) {
                        self.whole_at = Some(std::time::Instant::now());
                        return Ok(given
                            .iter()
                            .map(|(key, version)| Changed { key: key.clone(), version: *version })
                            .collect());
                    }
                    Ok(vec![Changed { key: metadata.key, version: metadata.version }])
                }
            }
        })
    }
}

/// The conversation's named context, through the records line's context blocks.
struct NamedContext {
    node: Weak<Node>,
}

impl Context for NamedContext {
    fn available(&self) -> bool {
        true
    }

    fn set<'a>(&'a self, resident: &'a ResidentId, name: &'a str, text: &'a str, fact: &'a str) -> Reply<'a, ()> {
        Box::pin(async move {
            let node = self.node.upgrade().ok_or_else(|| Failure::new("the node has gone"))?;
            let (resident, name, text, fact) = (resident.clone(), name.to_string(), text.to_string(), fact.to_string());
            fastctx_platform::task::spawn_blocking(move || {
                let change = crate::context::Change { by: None, version: "", fact: &fact, full: true };
                // An archived conversation still has its goal block taken down.
                if text.is_empty() {
                    crate::context::clear(&node, &resident, &name, change)
                } else {
                    crate::context::set(&node, &resident, &name, &text, change)
                }
            })
            .await
            .map_err(|error| Failure::new(error.to_string()))?
            .map_err(|error| Failure::new(error.to_string()))
        })
    }
}

/// The goal services, with their records and context connected to this node.
pub(crate) fn connected(node: Weak<Node>) -> super::Services {
    super::Services {
        records: Arc::new(AccountRecords { node: node.clone() }),
        context: Arc::new(NamedContext { node: node.clone() }),
        reviewer: Arc::new(super::review::Review(node)),
        ..Default::default()
    }
}
