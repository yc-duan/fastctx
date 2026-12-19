//! Install the newest part of a long conversation before backfilling older
//! frames. A source page is signed by the current ordering device. The
//! backfill must meet that very chain head before it counts as complete.

use fastctx_content::ObjectRef;
use fastctx_content::v2::{Installed, Kind as _, Library, Timeline, WINDOW_ITEMS, Window};
use fastctx_net::sign::{Domain, PublicKey, Signature};
use fastctx_types::asset_peers::Window as Signed;
use fastctx_types::assets as wire;

pub(crate) fn entry(entry: wire::Entry) -> Result<fastctx_content::v2::Entry, String> {
    Ok(fastctx_content::v2::Entry {
        item: entry.item.0,
        order: entry.order.0,
        revision: entry.revision,
        kind: entry.kind,
        schema: entry.schema,
        body: entry.body.0,
        objects: entry
            .objects
            .into_iter()
            .map(|(hash, size)| Ok(ObjectRef { hash: hash.array().ok_or("an object's hash is 32 bytes")?, size }))
            .collect::<Result<_, String>>()?,
        local: 0,
    })
}

/// Called on a blocking thread. Check both the expected peer and its
/// authority in the current holding before installing the page.
pub fn install(
    library: &Library,
    scope: &str,
    holding: i64,
    peer: PublicKey,
    page: Signed,
) -> Result<Option<u64>, String> {
    if page.entries.len() > WINDOW_ITEMS
        || page.next == 0
        || page.next > i64::MAX as u64
        || page.entries.iter().any(|e| {
            e.kind != Timeline::KIND
                || e.schema != Timeline::SCHEMA
                || e.revision >= page.next
                || e.body.0.len() > fastctx_content::RECORD_BYTES
        })
    {
        return Err("invalid entries in a source timeline window".into());
    }
    let next = page.next;
    let window = Window {
        scope: scope.to_owned(),
        stream: Timeline::STREAM.into(),
        generation: page.generation,
        next,
        head: page.head.array().ok_or("the head of a source window must be 32 bytes")?,
        low: page.low.map(|(place, item)| (place.0, item.0)),
        entries: page.entries.into_iter().map(entry).collect::<Result<_, _>>()?,
        bytes: 0,
        remade: 0,
    };
    let proof = Signature::from_bytes(page.signature.0.try_into().map_err(|_| "invalid window signature length")?);
    peer.verify(Domain::SyncWindow, &window.statement(), &proof)
        .map_err(|_| "the window does not carry the source computer's signature")?;
    if library.orderer(scope, Timeline::STREAM).map_err(|e| e.to_string())?.as_ref() != Some(peer.as_bytes()) {
        return Err("the conversation moved while fetching its latest page".into());
    }
    if matches!(library.install_window(window, holding, false).map_err(|e| e.to_string())?, Installed::Behind) {
        return Ok(None);
    }
    fastctx_platform::readings::counter("sync.timeline_windows").add(1);
    Ok(Some(next))
}

/// Begin again after an interruption between installing a window and
/// starting the backfill. A complete prefix needs no new write.
pub fn start(
    library: &Library,
    scope: &str,
    holding: i64,
) -> fastctx_content::Result<Option<fastctx_content::v2::Backfill>> {
    if let Some(pending) = library.backfill(scope, Timeline::STREAM)? {
        return Ok(Some(pending));
    }
    if library
        .coverage(scope, Timeline::STREAM)?
        .iter()
        .any(|c| c.high.is_none() && (!c.low.0.is_empty() || !c.low.1.is_empty()))
    {
        return library.begin_backfill(scope, Timeline::STREAM, holding);
    }
    Ok(None)
}

/// Read only the contiguous suffix signed by the source. An earlier
/// place outside it must go to the source; the hub has no older page on
/// this protocol. The beginning of the suffix is never presented as
/// the beginning of a conversation.
pub async fn local(
    copy: &crate::timeline_copy::Copy,
    request: &fastctx_types::timeline_pages::TimelineAsk,
) -> Result<Option<fastctx_types::timeline_pages::TimelineTold>, fastctx_types::ipc::Failure> {
    use crate::timeline_copy as timeline;
    use fastctx_types::ipc::Failure;
    use fastctx_types::timeline_pages::{TimelineAsk, TimelineFrom, TimelineTold};
    let TimelineAsk::Page { from, .. } = request else {
        return timeline::answer(copy, request.clone()).await.map(Some);
    };
    let runs = fastctx_platform::roles::in_place("finding the start of a cached page", || {
        copy.library().coverage(copy.scope(), Timeline::STREAM).map_err(|e| Failure::new(e.to_string()))
    })?;
    if runs.is_empty() {
        return timeline::answer(copy, request.clone()).await.map(Some);
    }
    let Some(run) = runs.iter().find(|r| r.high.is_none()) else { return Ok(None) };
    if run.low.0.is_empty() && run.low.1.is_empty() {
        return timeline::answer(copy, request.clone()).await.map(Some);
    }
    let key = |place| timeline::decode_place(place).map(|p| (p.order, p.item));
    match from {
        TimelineFrom::Before { place } if key(place.clone())? <= run.low => return Ok(None),
        TimelineFrom::After { place } if key(place.clone())? < run.low => return Ok(None),
        _ => {}
    }
    let mut told = timeline::answer(copy, request.clone()).await?;
    if let TimelineTold::Page { events, older, .. } = &mut told {
        let mut first = 0;
        for event in events.iter() {
            if key(event.place.clone())? >= run.low {
                break;
            }
            first += 1;
        }
        events.drain(..first);
        if let Some(event) = events.first() {
            if older.is_none() || first != 0 {
                *older = Some(event.place.clone());
            }
        } else if !matches!(from, TimelineFrom::After { .. }) {
            return Ok(None);
        }
    }
    Ok(Some(told))
}
