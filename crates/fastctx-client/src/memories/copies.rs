//! The account stream already brings topics to eligible devices. Tell
//! the hub which exact bodies we have, never which ones it should allow.
use fastctx_content::v2::{AccountSettings, Kind as _, Library, item_of};
use fastctx_net::{link::Link, memories::private};
use fastctx_types::{
    AccountName,
    account_records::{Record, Request, Response},
    memories::{EDIT_BYTES, Entry, KIND, topic_key},
};

fn scope(link: &Link, account: &AccountName) -> Option<String> {
    let view = link.view();
    if !link.view_current() || !view.automatic_memory || !private(&view, account, &view.me) {
        return None;
    }
    let user = view.account(account).filter(|u| !u.locked)?;
    Some(fastctx_types::assets::records_key(link.membership().id.as_str(), account, user.opened.as_millisecond()))
}

fn copied(library: &Library, scope: &str, key: &str, id: u64, remaining: &mut usize) -> Option<Entry> {
    let name = topic_key(key, id);
    let item = item_of(&format!("{KIND}/{name}"));
    let row = library.item(scope, AccountSettings::STREAM, &item).ok()??;
    let bytes = match row.objects.as_slice() {
        [] => row.body.len(),
        [object] => usize::try_from(object.size).ok()?,
        _ => return None,
    };
    *remaining = remaining.checked_sub(bytes)?;
    let whole = crate::records_copy::whole_body(library, &row)?;
    let Record { metadata, body } = serde_json::from_slice(&whole).ok()?;
    if metadata.kind != KIND || metadata.key != name || metadata.deleted {
        return None;
    }
    let entry: Entry = serde_json::from_value(body).ok()?;
    (entry.id == id && entry.reference.is_none()).then_some(entry)
}

/// For a reader that already holds a live directory supplied by the hub.
/// Any missing or stale item will still be fetched by the caller.
pub async fn fill_local(
    library: &Library,
    link: &Link,
    account: &AccountName,
    book: &mut fastctx_types::memories::Book,
) {
    let Some(scope) = scope(link, account) else {
        return;
    };
    let library = library.clone();
    let mut entries = std::mem::take(&mut book.entries);
    let key = book.key().to_owned();
    book.entries = fastctx_platform::task::blocking(move || {
        let mut remaining = EDIT_BYTES;
        for heading in &mut entries {
            if heading.reference.is_some()
                && let Some(item) = copied(&library, &scope, &key, heading.id, &mut remaining)
                && heading.accepts(&item)
            {
                fastctx_platform::readings::counter("memories.topic.local").add(1);
                *heading = item;
            }
        }
        entries
    })
    .await;
}

/// A UI does not hold an authoritative live grant. Ask for a checked page
/// even when all its bodies are present. Never fall back to the replica
/// alone on disconnect, rejected access, expiry or a version change.
pub async fn records(
    link: &Link,
    account: &AccountName,
    replica: Option<&Library>,
    request: Request,
) -> Result<Response, String> {
    let Request::MemoryPage { key, version, ids, .. } = &request else {
        return link.account_records(account, request).await;
    };
    request.validate()?;
    let (Some(library), Some(owner)) = (replica, scope(link, account)) else {
        return link.account_records(account, request).await;
    };
    let library = library.clone();
    let collection = key.clone();
    let list = ids.clone();
    let address = owner.clone();
    let (held, known) = fastctx_platform::task::blocking(move || {
        let mut remaining = EDIT_BYTES;
        let mut held = Vec::with_capacity(list.len());
        let mut known = Vec::with_capacity(list.len());
        for id in list {
            let content = copied(&library, &address, &collection, id, &mut remaining);
            known.push(content.as_ref().map(Entry::stamp).unwrap_or_default());
            held.push(content);
        }
        (held, known)
    })
    .await;
    if known.iter().all(String::is_empty) {
        return link.account_records(account, request).await;
    }
    let checked = Request::MemoryPage { key: key.clone(), version: *version, ids: ids.clone(), known };
    let mut reply = link.account_records(account, checked).await?;
    let Response::Read { record: Some(record) } = &mut reply else { return Ok(reply) };
    if scope(link, account).as_ref() != Some(&owner)
        || record.metadata.key != *key
        || record.metadata.version != *version
        || record.metadata.kind != KIND
        || record.metadata.deleted
    {
        return Err("this memory directory changed while it was being read".into());
    }
    let Some(rows) = record.body.as_array_mut().filter(|values| values.len() <= ids.len()) else {
        return Err("invalid topic page".into());
    };
    for ((id, value), entry) in ids.iter().zip(rows).zip(held) {
        if value.get("reference").is_none() {
            continue;
        }
        let heading: Entry = serde_json::from_value(value.take()).map_err(|e| e.to_string())?;
        let item = entry.filter(|item| heading.id == *id && heading.accepts(item)).ok_or("the cached topic changed")?;
        *value = serde_json::to_value(item).map_err(|e| e.to_string())?;
        fastctx_platform::readings::counter("memories.topic.reused").add(1);
    }
    Ok(reply)
}
