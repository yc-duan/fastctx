//! A topic and the directory that addresses it belong to one account stream.
//! Only the directory is projected as a public account record. A failed
//! publication therefore recovers through the ordinary staged record path.

use super::{AccountSettings, Assets, Item, KindRecord, NotTaken, Place, Record, State, scopes};
use fastctx_content::v2::Kind;
use fastctx_types::{
    AccountName,
    memories::{Entry, topic_key as key},
};
use jiff::Timestamp;
use std::collections::BTreeSet;

#[derive(Default)]
pub(crate) struct Edits {
    pub put: Vec<Entry>,
    pub remove: BTreeSet<u64>,
}

impl Edits {
    pub fn is_empty(&self) -> bool {
        self.put.is_empty() && self.remove.is_empty()
    }
}

pub(crate) fn fetch(
    assets: &Assets,
    account: &AccountName,
    opened: Timestamp,
    record: &Record,
    heading: &Entry,
) -> Result<Entry, String> {
    if heading.reference.is_none() {
        return Ok(heading.clone());
    }
    let mut metadata = record.metadata.clone();
    metadata.key = key(&metadata.key, heading.id);
    let probe = Record { metadata, body: serde_json::Value::Null };
    let stored = super::held_record(assets, account, opened, &probe)?.ok_or("the topic is not available yet")?;
    if stored.metadata.key != probe.metadata.key
        || stored.metadata.kind != probe.metadata.kind
        || stored.metadata.deleted
    {
        return Err("the stored topic has another identity".into());
    }
    let entry: Entry = serde_json::from_value(stored.body).map_err(|e| e.to_string())?;
    if !heading.accepts(&entry) {
        return Err("the stored topic does not match this directory revision".into());
    }
    Ok(entry)
}

pub(crate) fn take<G>(
    assets: &Assets,
    place: &Place,
    directory: &Record,
    edits: Edits,
    verify: impl FnOnce() -> Result<G, String>,
) -> Result<(), NotTaken> {
    if edits.is_empty() {
        return super::take_first_if(assets, std::slice::from_ref(place), std::slice::from_ref(directory), verify);
    }
    let bad = NotTaken::Refused;
    if place.stream != AccountSettings::STREAM || directory.metadata.kind != fastctx_types::memories::KIND {
        return Err(bad("topic contents must accompany their own directory".into()));
    }
    let library = scopes::library(assets, &place.scope).map_err(bad)?;
    let _writing = super::writing(place.key());
    if super::held_version(&library, place).map_err(bad)?.is_some_and(|v| v >= directory.metadata.version) {
        return Err(bad("a newer memory directory is already committed; read it again".into()));
    }
    let mut taken = Vec::with_capacity(1 + edits.put.len() + edits.remove.len());
    let mut leases = Vec::new();
    let limit = (fastctx_content::FRAME_BYTES / (edits.put.len() + 1) / 2).min(super::BODY_MOST);
    let mut store = |record: &Record| -> Result<(), NotTaken> {
        let bytes = serde_json::to_vec(record).map_err(|e| bad(e.to_string()))?;
        let (body, objects, lease) = super::fit(&library, bytes, limit).map_err(bad)?;
        leases.extend(lease);
        let item = super::item_of(&format!("{}/{}", record.metadata.kind, record.metadata.key));
        taken.push(KindRecord {
            kind: place.number,
            schema: 1,
            record: Item { item: item.clone(), order: item, state: State::Is { body, objects } },
        });
        Ok(())
    };
    store(directory)?;
    for entry in edits.put {
        let mut metadata = directory.metadata.clone();
        metadata.key = key(&metadata.key, entry.id);
        store(&Record { metadata, body: serde_json::to_value(entry).map_err(|e| bad(e.to_string()))? })?;
    }
    for id in edits.remove {
        let item = super::item_of(&format!("{}/{}", directory.metadata.kind, key(&directory.metadata.key, id)));
        taken.push(KindRecord {
            kind: place.number,
            schema: 1,
            record: Item { item: item.clone(), order: item, state: State::Gone },
        });
    }
    super::apply_checked(assets, &place.scope, &library, place.stream, taken, true, verify)
}
