//! Project records are projected per reader. A write replaces only locations
//! visible to that editor; previously hidden locations never cross the wire.

use super::{Entry, Hub, Prepared};
use fastctx_net::directory_index::Indexed;
use fastctx_net::ledger::ProjectEdit;
use fastctx_types::access::TownId;
use fastctx_types::project::{Record, record_path, version_of};
use fastctx_types::{AccountName, MachineName};
use std::collections::BTreeSet;
use std::sync::Arc;

pub(super) struct Visibility {
    // An omission in a legacy edit means removal only where all possible
    // editors could see it. Explicit locations identify which readers fit.
    editors: Vec<Arc<BTreeSet<MachineName>>>,
    previous: BTreeSet<MachineName>,
}

impl Visibility {
    fn new(directory: &Indexed<'_>, from: &MachineName, town: &TownId, account: Option<&AccountName>) -> Self {
        let accounts = account.map_or_else(|| directory.acts_for(from), |a| BTreeSet::from([a.clone()]));
        let editors = accounts
            .into_iter()
            .filter(|a| directory.authorize(a, fastctx_net::authorization::Action::Project(town)).is_ok())
            .filter_map(|a| directory.ledger_reader(&a).map(|reader| reader.machines.clone()))
            .collect();
        Self { editors, previous: BTreeSet::new() }
    }

    pub(super) fn already_spanned(&self, machine: &MachineName) -> bool {
        self.previous.contains(machine)
    }

    pub(super) fn check(
        &self,
        directory: &Indexed<'_>,
        from: &MachineName,
        town: &TownId,
        account: Option<&AccountName>,
    ) -> Result<(), String> {
        if self.editors != Self::new(directory, from, town, account).editors {
            return Err("project access changed during this edit; read the project again".into());
        }
        Ok(())
    }
}

fn merge<T: Clone>(original: &[T], proposed: &mut Vec<T>, visible: impl Fn(&T) -> bool) {
    if original.iter().all(&visible) {
        return;
    }
    let mut new = std::mem::take(proposed).into_iter().filter(&visible);
    for item in original {
        if !visible(item) {
            proposed.push(item.clone());
        } else if let Some(next) = new.next() {
            proposed.push(next);
        }
    }
    proposed.extend(new);
}

fn revision(entry: &Entry) -> Option<u32> {
    let [file] = entry.files.as_slice() else { return None };
    let version = version_of(file.path.strip_prefix("project/")?)?;
    (version > 1 && record_path(version) == file.path).then_some(version)
}

/// Runs under the project writer, never holding the directory over disk I/O.
pub(super) async fn complete(
    hub: &Arc<Hub>,
    from: &MachineName,
    mut proposed: Prepared,
    edit: Option<ProjectEdit>,
) -> Result<Prepared, String> {
    let Some(version) = revision(&proposed.entry) else {
        if edit.is_some() {
            return Err("an edit must contain one project revision".into());
        }
        return Ok(proposed);
    };
    if let Some(edit) = &edit {
        proposed.account = Some(edit.account.clone());
    }
    let entry = &proposed.entry;
    let prior = record_path(version - 1);
    let (at, mut visibility) = {
        let store = hub.store();
        let dir = &store.book.directory;
        if dir.member(from).is_none_or(|member| member.key != entry.key)
            || !dir.same(&entry.author, from)
            || !dir.member_in_project(from, &entry.town)
        {
            return Err("the author cannot edit this project".into());
        }
        if let Some(account) = &proposed.account {
            super::requests::authorize(
                dir,
                &crate::origin::Origin { name: from.clone(), key: entry.key },
                account,
                &entry.town,
                false,
            )?;
        }
        let visibility = Visibility::new(&store.indexed(), from, &entry.town, proposed.account.as_ref());
        let ledgers = hub.ledgers.lock();
        let Some(seq) = ledgers.towns.get(&entry.town).and_then(|ledger| ledger.sequences.get(&prior)) else {
            if edit.is_none() {
                return Ok(proposed);
            }
            return Err("the preceding project version is missing".into());
        };
        (ledgers.entry_at(&entry.town, *seq), visibility)
    };
    let signing = hub.assets.clone();
    fastctx_platform::task::spawn_blocking(move || {
        let entry = &mut proposed.entry;
        let previous = fastctx_net::ledger::open(&at.read().map_err(|e| e.to_string())?, &entry.hub, &entry.town)?;
        let file = previous.files.iter().find(|file| file.path == prior).ok_or("missing project record")?;
        let old: Record = serde_json::from_slice(&file.bytes.0).map_err(|e| e.to_string())?;
        let mut next: Record = serde_json::from_slice(&entry.files[0].bytes.0).map_err(|e| e.to_string())?;
        if next.version != version || old.version != version - 1 {
            return Err("the project version does not match its entry".into());
        }
        visibility.previous.extend(old.machines.iter().cloned());
        let editors: Vec<_> = visibility
            .editors
            .iter()
            .filter(|view| {
                edit.is_some()
                    || next
                        .machines
                        .iter()
                        .chain(next.places.iter().map(|p| &p.location.machine))
                        .all(|machine| view.contains(machine))
            })
            .collect();
        if editors.is_empty() {
            return Err("the editor cannot write the proposed project locations".into());
        }
        let visible = |machine: &MachineName| editors.iter().all(|reader| reader.contains(machine));
        if edit.as_ref().is_some_and(|e| !e.machines) {
            next.machines = old.machines;
        } else {
            if edit.is_some() && next.machines.iter().any(|m| !visible(m)) {
                return Err("a machine is outside the editor's project view".into());
            }
            merge(&old.machines, &mut next.machines, visible);
        }
        if edit.as_ref().is_some_and(|e| !e.places) {
            next.places = old.places;
        } else {
            if edit.is_some() && next.places.iter().any(|p| !visible(&p.location.machine)) {
                return Err("a place is outside the editor's project view".into());
            }
            merge(&old.places, &mut next.places, |p| visible(&p.location.machine));
        }
        if edit.is_some() || old.canon.as_ref().is_some_and(|c| !visible(&c.machine)) {
            next.canon = old.canon;
        }
        proposed.locations = Some(visibility);
        let original: Record = serde_json::from_slice(&entry.files[0].bytes.0).map_err(|e| e.to_string())?;
        if original != next || entry.machines.as_ref() != Some(&next.machines) {
            let original_signed: fastctx_net::sign::Signed =
                serde_json::from_slice(&proposed.bytes).map_err(|e| e.to_string())?;
            entry.submission = Some(fastctx_net::ledger::Submission::new(entry, original, original_signed.sig)?);
            entry.machines = Some(next.machines.clone());
            entry.files[0].bytes.0 = serde_json::to_vec(&next).map_err(|e| e.to_string())?;
            let signed = signing.keys().sign_entry(entry.clone());
            fastctx_net::ledger::open(&signed, &entry.hub, &entry.town)?;
            if fastctx_net::ledger::handed_size(&signed) > fastctx_net::wire::PARTS_AT_MOST {
                return Err("the completed project record is too large".into());
            }
            proposed.bytes = super::json(&signed).map_err(|e| e.to_string())?;
        }
        Ok(proposed)
    })
    .await
    .map_err(|e| format!("completing project locations: {e}"))?
}
