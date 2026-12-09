//! The account's skill sources as its records keep them
//! (`fastctx_types::skill_sources`), read and changed over a link. What a
//! source holds is the word of the computer it is on, in as many records as
//! its list takes; which sources the account uses and which of their skills
//! it turned off is one record of the account's own, the skills it picked
//! one by one another. A node answers what is asked of them for its
//! computer, and a device with no node of its own answers the same, both
//! from here.

use super::Link;
use fastctx_types::AccountName;
use fastctx_types::account_records::{Request, Response};
use fastctx_types::skill_sources::{
    self as sources, Listed, PICKS_KEY, Picks, SETTINGS_KEY, SETTINGS_KIND, SOURCE_KIND, Settings, Source,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::{BTreeMap, HashMap};

/// The records of sources read for one account, by key: the version read and
/// what it holds. Kept by whoever asks, so a record is read again only once
/// its version moved.
pub type Read = HashMap<String, (u64, Source)>;

/// The account's own word on its sources as last read: which it uses, and
/// the skills it picked, each with the version it stood at. Kept by whoever
/// asks, so each is read again only once its version moved.
#[derive(Clone, Debug, Default)]
pub struct Said {
    settings: Option<(Option<u64>, Settings)>,
    picks: Option<(Option<u64>, Picks)>,
}

/// How many times a change of the account's word is made over the version
/// standing now before it is given up.
const TRIES: usize = 3;

/// One record of the account's word, and the version it is at.
async fn read<T: DeserializeOwned + Default>(
    link: &Link,
    account: &AccountName,
    key: &str,
) -> Result<(T, Option<u64>), String> {
    let request = Request::Read { kind: SETTINGS_KIND.into(), key: key.into() };
    match link.account_records(account, request).await? {
        Response::Read { record: Some(record) } if !record.metadata.deleted => {
            Ok((serde_json::from_value(record.body).unwrap_or_default(), Some(record.metadata.version)))
        }
        Response::Read { record } => Ok((T::default(), record.map(|record| record.metadata.version))),
        other => Err(format!("the hub answered reading the skill sources with {other:?}")),
    }
}

/// Makes `edit` to one record of the account's word, over the version
/// standing now; nothing is written where the edit changes nothing.
async fn change_at<T: Serialize + DeserializeOwned + Default + PartialEq + Clone>(
    link: &Link,
    account: &AccountName,
    key: &str,
    edit: impl Fn(&mut T),
) -> Result<(), String> {
    for _ in 0..TRIES {
        let (before, expected) = read::<T>(link, account, key).await?;
        let mut after = before.clone();
        edit(&mut after);
        if after == before {
            return Ok(());
        }
        let body = serde_json::to_value(&after).map_err(|error| error.to_string())?;
        let request = Request::Write { kind: SETTINGS_KIND.into(), key: key.into(), expected, body };
        match link.account_records(account, request).await? {
            Response::Written { .. } => return Ok(()),
            Response::Conflict { .. } => continue,
            other => return Err(format!("the hub answered writing the skill sources with {other:?}")),
        }
    }
    Err("the account's skill sources changed meanwhile; try again".into())
}

/// The account's settings of its sources, and the version they are at.
pub async fn settings(link: &Link, account: &AccountName) -> Result<(Settings, Option<u64>), String> {
    read(link, account, SETTINGS_KEY).await
}

/// Makes `edit` to the account's settings of its sources, over the version
/// standing now.
pub async fn change(link: &Link, account: &AccountName, edit: impl Fn(&mut Settings)) -> Result<(), String> {
    change_at(link, account, SETTINGS_KEY, edit).await
}

/// Brings `said` to the account's word as it stands — one listing, and a
/// reading of each record only where its version moved — and gives it with
/// a word that changes when it does.
pub async fn said(link: &Link, account: &AccountName, said: &mut Said) -> Result<(Settings, Picks, String), String> {
    let entries = match link.account_records(account, Request::List { kind: SETTINGS_KIND.into() }).await? {
        Response::Listed { entries } => entries,
        other => return Err(format!("the hub answered listing the skill sources' settings with {other:?}")),
    };
    let standing =
        |key: &str| entries.iter().find(|entry| entry.key == key).map(|entry| (entry.version, entry.deleted));
    let settings = one(link, account, SETTINGS_KEY, standing(SETTINGS_KEY), said.settings.take()).await?;
    let picks = one(link, account, PICKS_KEY, standing(PICKS_KEY), said.picks.take()).await?;
    let word = format!("{}.{}", settings.0.unwrap_or_default(), picks.0.unwrap_or_default());
    let told = (settings.1.clone(), picks.1.clone(), word);
    said.settings = Some(settings);
    said.picks = Some(picks);
    Ok(told)
}

/// One record of the account's word as it stands at the hub: what was held
/// of it where its version did not move, read otherwise.
async fn one<T: DeserializeOwned + Default>(
    link: &Link,
    account: &AccountName,
    key: &str,
    standing: Option<(u64, bool)>,
    held: Option<(Option<u64>, T)>,
) -> Result<(Option<u64>, T), String> {
    match standing {
        None => Ok((None, T::default())),
        Some((version, true)) => Ok((Some(version), T::default())),
        Some((version, false)) => match held {
            Some((Some(read), value)) if read == version => Ok((Some(version), value)),
            _ => read::<T>(link, account, key).await.map(|(value, at)| (at, value)),
        },
    }
}

/// The records of sources standing at the hub, by key: their versions, and
/// whether each was taken away.
pub async fn standing(link: &Link, account: &AccountName) -> Result<BTreeMap<String, (u64, bool)>, String> {
    match link.account_records(account, Request::List { kind: SOURCE_KIND.into() }).await? {
        Response::Listed { entries } => {
            Ok(entries.into_iter().map(|entry| (entry.key, (entry.version, entry.deleted))).collect())
        }
        other => Err(format!("the hub answered listing the skill sources with {other:?}")),
    }
}

/// Brings `held` to every record of a source in `standing` not taken away,
/// each read where its version moved since it was last read.
pub async fn read_all(
    link: &Link,
    account: &AccountName,
    standing: &BTreeMap<String, (u64, bool)>,
    held: &mut Read,
) -> Result<(), String> {
    held.retain(|key, _| standing.get(key).is_some_and(|(_, deleted)| !deleted));
    for (key, (version, deleted)) in standing {
        if *deleted || held.get(key).is_some_and(|(read, _)| read == version) {
            continue;
        }
        // What was held of it stood for a version that is no more.
        held.remove(key);
        let request = Request::Read { kind: SOURCE_KIND.into(), key: key.clone() };
        if let Response::Read { record: Some(record) } = link.account_records(account, request).await? {
            if record.metadata.deleted {
                continue;
            }
            // A source is its computer's word alone: one another wrote of it,
            // as the hub tells who wrote it, is not taken.
            if let Ok(source) = serde_json::from_value::<Source>(record.body)
                && record.metadata.by.as_ref() == Some(&source.machine)
            {
                held.insert(key.clone(), (record.metadata.version, source));
            }
        }
    }
    Ok(())
}

/// Every source found on the account's computers, each with every part of
/// its list together; a list not all here yet is taken as far as it is.
pub async fn found(link: &Link, account: &AccountName, held: &mut Read) -> Result<Vec<Source>, String> {
    let standing = standing(link, account).await?;
    read_all(link, account, &standing, held).await?;
    // Written with the key its computer has now: one reinstalled since
    // tells its sources anew.
    let view = link.view();
    let current =
        |source: &Source| view.member(&source.machine).is_some_and(|member| member.key.to_string() == source.from);
    let mut by_id: BTreeMap<String, Vec<Source>> = BTreeMap::new();
    for (_, source) in held.values().filter(|(_, source)| current(source)) {
        by_id.entry(source.id.clone()).or_default().push(source.clone());
    }
    Ok(by_id
        .into_values()
        .map(|mut parts| {
            parts.sort_by_key(|part| part.part);
            let mut whole = parts.remove(0);
            for part in parts {
                // The parts of a source are one computer's word of one place:
                // one that says otherwise is no part of it.
                if part.machine == whole.machine
                    && part.from == whole.from
                    && part.kind == whole.kind
                    && part.location == whole.location
                {
                    whole.items.extend(part.items);
                }
            }
            whole.part = 0;
            whole.parts = 1;
            whole
        })
        .collect())
}

/// Whether the account uses `source` as a whole: it said so, or it is a
/// folder the account named.
pub fn in_use(settings: &Settings, source: &Source) -> bool {
    settings.enabled.contains(&source.id)
        || (source.kind == "folder"
            && settings.folders.iter().any(|folder| folder.machine == source.machine && folder.path == source.location))
}

/// Whether the skill `name` of `source` is on: not turned off where the
/// source is used whole, picked where it is not.
pub fn on(settings: &Settings, picks: &Picks, source: &Source, name: &str) -> bool {
    let key = format!("{}/{name}", source.id);
    if in_use(settings, source) { !settings.off.contains(&key) } else { picks.on.contains(&key) }
}

/// The sources found and whether the account uses each, with its settings
/// and the skills it picked.
pub async fn listed(
    link: &Link,
    account: &AccountName,
    held: &mut Read,
    kept: &mut Said,
) -> Result<(Vec<Listed>, Settings, Picks), String> {
    let (settings, picks, _) = said(link, account, kept).await?;
    let sources = found(link, account, held)
        .await?
        .into_iter()
        .map(|source| Listed { enabled: in_use(&settings, &source), source })
        .collect();
    Ok((sources, settings, picks))
}

/// The source `word` names: its number, the start of it, or a word of its
/// label or place found in one alone.
pub fn resolve(found: &[Source], word: &str) -> Result<String, String> {
    if let Some(source) = found.iter().find(|source| source.id == word) {
        return Ok(source.id.clone());
    }
    let lower = word.to_lowercase();
    let matching: Vec<&Source> = found
        .iter()
        .filter(|source| {
            (word.len() >= 4 && source.id.starts_with(word))
                || source.label.to_lowercase().contains(&lower)
                || source.location.to_lowercase().contains(&lower)
        })
        .collect();
    match matching.as_slice() {
        [one] => Ok(one.id.clone()),
        [] => Err(sources::words::unknown(word)),
        _ => Err(format!(
            "{word} names more than one source: {}",
            matching.iter().map(|source| source.id.as_str()).collect::<Vec<_>>().join(", ")
        )),
    }
}

/// `settings` with the source `id` in use or not; with `off`, the skills of
/// it turned off are those named, in place of the ones turned off before.
pub fn used(settings: &mut Settings, id: &str, enabled: bool, off: Option<&[String]>) {
    settings.enabled.retain(|one| one != id);
    if enabled {
        settings.enabled.push(id.to_string());
    }
    if let Some(off) = off {
        let of_it = format!("{id}/");
        settings.off.retain(|one| !one.starts_with(&of_it));
        settings.off.extend(off.iter().map(|name| format!("{of_it}{name}")));
    }
}

/// Says whether the account uses the source `id` as a whole, with `off` the
/// skills of it turned off from then on. Nothing of it stays picked apart:
/// used whole, a pick says nothing more; no longer used, nothing of it is.
pub async fn use_source(
    link: &Link,
    account: &AccountName,
    id: &str,
    enabled: bool,
    off: Option<&[String]>,
) -> Result<(), String> {
    change(link, account, |settings| used(settings, id, enabled, off)).await?;
    let of_it = format!("{id}/");
    change_at::<Picks>(link, account, PICKS_KEY, |picks| picks.on.retain(|one| !one.starts_with(&of_it))).await
}

/// Turns the skill `name` of `source` on or off, as the account's word
/// stands now: where the source is used whole, the skill is turned off or
/// no longer, and the source is used no longer once every skill of it is
/// off; where it is not, the skill is picked or no longer. Only that
/// skill's own entry is written, so two who switch different skills of one
/// source at once both stand.
pub async fn switch(link: &Link, account: &AccountName, source: &Source, name: &str, on: bool) -> Result<(), String> {
    let key = format!("{}/{name}", source.id);
    let (settings, _) = settings(link, account).await?;
    if in_use(&settings, source) {
        change(link, account, |settings| {
            switched(settings, &key, on);
            // A source none of whose skills is left on is used no longer,
            // nothing of it left turned off, so what it gains later is not
            // on either. A folder the account named is one while it is named.
            let none_left =
                || source.items.iter().all(|item| settings.off.contains(&format!("{}/{}", source.id, item.name)));
            if !on && source.kind != "folder" && none_left() {
                used(settings, &source.id, false, Some(&[]));
            }
        })
        .await
    } else {
        change_at::<Picks>(link, account, PICKS_KEY, |picks| {
            picks.on.retain(|one| one != &key);
            if on {
                picks.on.push(key.clone());
            }
        })
        .await
    }
}

/// The skill among `found` that `name` names, its source's number and its
/// own name there: by its own name, or with its computer's before it.
pub fn skill_of(found: &[Source], name: &str) -> Option<(String, String)> {
    found.iter().find_map(|source| {
        source
            .items
            .iter()
            .find(|item| item.name == name || format!("{}:{}", source.machine, item.name) == name)
            .map(|item| (source.id.clone(), item.name.clone()))
    })
}

/// `settings` with the skill written `key` turned on, or off.
pub fn switched(settings: &mut Settings, key: &str, on: bool) {
    settings.off.retain(|one| one != key);
    if !on {
        settings.off.push(key.to_string());
    }
}
