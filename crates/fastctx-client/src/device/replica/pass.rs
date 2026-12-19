//! One pass of a device's download with a hub (design §29 3.2): the
//! download half of a node's driver (`fastctx-node` `assets/session.rs`),
//! with none of what a producer does. What a read-only copy needs all the
//! same stays: the session opens with what the device saw of the hub (its
//! pinned service key, the rotations that lead to it, the latest head its
//! word carried), the hub's epochs and gaps go in before frames under them,
//! what the hub lists the device may hold is installed under the hub's word
//! and nothing else, and a scope it may hold no more is let go.

use super::sources::{self, Source};
use super::tiers::{self, Hold, RECENT_BEHIND, RECENT_BYTES, Tier};
use super::{REVOKED, Replica, SEALED, blocking};
use fastctx_content::v2::{
    Backfilled, Header, Holder, Imported, Installed, Network, RawFrame, Signed, Verifier, Window, hub_orders,
};
use fastctx_net::ids::HubId;
use fastctx_net::link::Link;
use fastctx_net::sign::PublicKey;
use fastctx_types::assets::{self as wire, Bytes, Reply, Request};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// Frames asked for at once, and records taken of one stream in a turn
/// before the others have theirs.
const FRAMES_AT_ONCE: u32 = 16;
const RECORDS_A_TURN: u64 = 2048;

/// Asks the hub `request`; where it says the device reads the scope no
/// more, its holding here ends (design §4.5, §6.3).
pub(super) async fn ask(replica: &Replica, link: &Arc<Link>, request: Request) -> Result<Reply, String> {
    match link.assets(request).await? {
        Reply::Revoked { scope } => {
            blocking(&replica.library, replica.close(scope.clone())).await?;
            Err(format!("{REVOKED}{scope}"))
        }
        // Sealed, the hub gives nothing until it is opened: said as such,
        // not as an answer of the wrong kind.
        Reply::Sealed { why, .. } => Err(format!("{SEALED}{why}")),
        reply => Ok(reply),
    }
}

/// Opens a session: what the device saw of the hub's history goes first.
/// A device writes nothing, so it reports no receipts.
pub(super) async fn open(replica: &Replica, hub: &HubId, link: &Arc<Link>) -> Result<PublicKey, String> {
    let request = Request::Open {
        version: link.asset_version(),
        seen: replica.pins.seen(hub),
        reported: Vec::new(),
        pinned: replica.pins.pinned(hub),
        lineage: replica.pins.lineage(hub),
    };
    let (offered, rotations, closed) = match link.assets(request).await? {
        Reply::Ready { key, rotations, closed, .. } => (key, rotations, closed),
        Reply::Sealed { why, .. } => return Err(format!("{SEALED}{why}")),
        _ => return Err("the hub did not open the session".into()),
    };
    let key = replica.pins.pin_following(hub, &offered, &rotations)?;
    if closed {
        // The hub set the history the device saw aside as it recovered:
        // the next pass looks at every scope whole, where each stream is
        // checked against the hub's (codex-058517ed #8).
        replica.pins.forget_seen(hub).map_err(|error| error.to_string())?;
        replica.called.lock().entry(hub.clone()).or_default().whole = true;
    }
    Ok(key)
}

/// Installs each scope the hub says the device may hold that it does not
/// hold, or holds under another descriptor, the descriptor the hub's word;
/// all it listed, when one listing under one basis gave them all.
pub(super) async fn discover(
    replica: &Replica,
    hub: &HubId,
    link: &Arc<Link>,
    key: &PublicKey,
    network: &Network,
) -> Result<Option<BTreeSet<String>>, String> {
    let library = &replica.library;
    let (revoked, device) = (replica.revoked.clone(), replica.device());
    let before = blocking(library, move |lib| revoked.before_listing(lib, &device)).await?;
    let mut listed = BTreeSet::new();
    let (mut after, mut basis, mut unsettled) = (None, None::<String>, false);
    loop {
        let Reply::Holdings { scopes, next, through, basis: said, .. } =
            ask(replica, link, Request::Holdings { after: after.clone() }).await?
        else {
            return Err("the hub did not list what this device may hold".into());
        };
        unsettled |= said.is_empty() || basis.as_ref().is_some_and(|basis| *basis != said);
        basis.get_or_insert(said);
        for held in scopes {
            if !replica.pins.heard(hub, key, &held.descriptor.fact.0, &held.descriptor.word.0) {
                return Err(format!("the descriptor of {} is not the hub's", held.scope));
            }
            let read: wire::Descriptor =
                serde_json::from_slice(&held.descriptor.fact.0).map_err(|error| error.to_string())?;
            if read.scope != held.scope || read.hub != hub.as_str() {
                return Err(format!("the hub listed another scope than {}", held.scope));
            }
            let (scope, fact, network) = (held.scope.clone(), held.descriptor.fact.0, network.clone());
            let holds = held.holds.join("\n");
            let readers = serde_json::json!({ "of": held.readers,"frozen":held.frozen }).to_string();
            let revoked = replica.revoked.clone();
            let installed = blocking(library, move |lib| {
                let current = lib.held_listing(&scope)?;
                let install = current.as_ref().map(|v| v.description.as_slice()) != Some(fact.as_slice());
                let allow = install
                    || current
                        .as_ref()
                        .is_none_or(|v| v.allowed.as_deref() != Some(&holds) || v.readers.as_deref() != Some(&readers));
                if !allow && !revoked.contains(&scope) {
                    return Ok(true);
                }
                revoked.install(&scope, before, || {
                    if install {
                        lib.install_on(&network, &scope, fact, read.seq as i64)?;
                    }
                    if allow {
                        lib.allow(&scope, &holds, &readers)?;
                    }
                    Ok(())
                })
            })
            .await?;
            if installed {
                listed.insert(held.scope);
            } else {
                replica.call_whole(hub);
                unsettled = true;
            }
        }
        // A device keeps no listing between passes: where one goes on from
        // (`through`) is a node's concern alone.
        let _ = through;
        match next {
            Some(next) => after = Some(next),
            None => break,
        }
    }
    Ok((!unsettled).then_some(listed))
}

/// Takes the hub's signed epochs and gap facts of `stream` of `scope`,
/// each checked under the pinned key.
pub(super) async fn succession(
    replica: &Replica,
    hub: &HubId,
    link: &Arc<Link>,
    key: &PublicKey,
    scope: &str,
    stream: &str,
) -> Result<(), String> {
    let library = &replica.library;
    let request = Request::Succession { scope: scope.to_string(), stream: stream.to_string(), same: None, marks: None };
    let Reply::Succession { epochs, gaps, .. } = ask(replica, link, request).await? else {
        return Err("the hub did not give the stream's succession".into());
    };
    for (fact, is_epoch) in
        epochs.into_iter().map(|fact| (fact, true)).chain(gaps.into_iter().map(|fact| (fact, false)))
    {
        if !replica.pins.heard(hub, key, &fact.fact.0, &fact.word.0) {
            return Err("a fact of the stream's succession is not the hub's".into());
        }
        let signed = Signed { fact: fact.fact.0, signature: fact.word.0 };
        let scope_text = scope.to_string();
        if is_epoch {
            blocking(library, move |library| library.accept_epoch(&scope_text, signed, &Trusted)).await?;
        } else {
            blocking(library, move |library| library.accept_gap(&scope_text, signed, &Trusted)).await?;
        }
    }
    Ok(())
}

/// Goes through `scope`, held in `holding`: what the hub withholds goes,
/// what it orders and lags on after a recovery is set aside, and each
/// stream is held as the device's tier holds its kind. Whether a stream
/// has more to take than one turn gave.
pub(super) async fn pull(
    replica: &Replica,
    hub: &HubId,
    link: &Arc<Link>,
    key: &PublicKey,
    scope: &str,
    holding: i64,
) -> Result<bool, String> {
    let library = &replica.library;
    if replica.revoked(scope) {
        return Err(format!("{REVOKED}{scope}"));
    }
    let Reply::Streams { streams, withheld } =
        ask(replica, link, Request::Streams { scope: scope.to_string() }).await?
    else {
        return Err("the hub did not list the scope's streams".into());
    };
    let scope_text = scope.to_string();
    let mut local: BTreeMap<String, u64> =
        blocking(library, move |library| library.streams(&scope_text)).await?.into_iter().collect();
    let scope_text = scope.to_string();
    let already = blocking(library, move |library| library.withheld_streams(&scope_text)).await?;
    for stream in
        withheld.into_iter().filter(|stream| local.get(stream).is_some_and(|at| *at > 0) || !already.contains(stream))
    {
        let (scope_text, device) = (scope.to_string(), replica.device());
        blocking(library, move |library| library.withhold(&scope_text, &stream, &device)).await?;
    }
    let theirs: BTreeMap<String, u64> = streams.iter().map(|at| (at.stream.clone(), at.next)).collect();
    for (stream, at) in local.clone() {
        let hub_at = theirs.get(&stream).copied().unwrap_or(0);
        // A stream the hub orders, longer here than the hub has it after it
        // was put back: kept aside, and followed from where the hub is
        // (AS02, AT02). A device gives nothing back of another's.
        if at > hub_at && hub_orders(&stream) {
            let (scope_text, stream_text) = (scope.to_string(), stream.clone());
            let next = blocking(library, move |library| {
                library.set_aside(
                    &scope_text,
                    &stream_text,
                    hub_at,
                    "the hub, put back, holds the stream only before this",
                )
            })
            .await?;
            local.insert(stream, next);
        }
    }
    // Where each stream stands, checked with the hub: one that differs —
    // the hub put back and written on another way, as long as here or
    // longer — is cut back to the last place both hold, or let go of whole
    // where none is, a window from before the hub's history included, and
    // taken again (design §7.5; codex-058517ed #8, #9).
    let (scope_text, device) = (scope.to_string(), replica.device());
    let standing = blocking(library, move |library| library.replica_standing(&scope_text, &device)).await?;
    if !standing.is_empty() {
        let cursors = standing
            .into_iter()
            .map(|(stream, sequence, head)| wire::Cursor { stream, sequence, head: head.into() })
            .collect();
        let Reply::Standing { streams: checked } =
            ask(replica, link, Request::Cursors { scope: scope.to_string(), holding, streams: cursors }).await?
        else {
            return Err("the hub did not check the cursors".into());
        };
        for standing in checked.into_iter().filter(|standing| !standing.agrees) {
            let ends: Vec<(u64, [u8; 32])> =
                standing.ends.iter().filter_map(|(end, head)| head.array().map(|head| (*end, head))).collect();
            // The hub holds nothing of it: the hub lags, nothing here is cut.
            if ends.is_empty() {
                continue;
            }
            let (scope_text, stream_text) = (scope.to_string(), standing.stream.clone());
            let shared = blocking(library, move |library| library.shared_end(&scope_text, &stream_text, &ends)).await?;
            // What differs is kept aside, whole, before the stream is cut
            // back: it may be the last copy of what the hub signed before it
            // was put back (codex-795fd27c #1); a window's rows go with the cut.
            let (scope_text, stream_text) = (scope.to_string(), standing.stream.clone());
            let from = shared.map_or(0, |through| through + 1);
            blocking(library, move |library| {
                if library.set_aside(
                    &scope_text,
                    &stream_text,
                    from,
                    "differs from the hub's history past where both agree",
                )? > from
                {
                    library.truncate(&scope_text, &stream_text, shared)?;
                }
                Ok(())
            })
            .await?;
            local.insert(standing.stream, from);
        }
    }
    for at in &streams {
        let (scope_text, stream_text) = (scope.to_string(), at.stream.clone());
        let known = blocking(library, move |library| library.known_last_epoch(&scope_text, &stream_text)).await?;
        // None known here yet, the first epoch's descriptor included: its
        // frames are not taken without it.
        if known.is_none_or(|known| known < at.epoch) {
            succession(replica, hub, link, key, scope, &at.stream).await?;
        }
    }
    let mut anew = BTreeSet::new();
    for at in &streams {
        if read_anew(replica, scope, &at.stream, at.remade, at.next).await? {
            anew.insert(at.stream.clone());
        }
    }
    let mut more = false;
    let mut failed = None;
    for at in &streams {
        let here = local.get(&at.stream).copied().unwrap_or(0);
        match hold(replica, hub, link, key, scope, &at.stream, holding, here, at.next, anew.contains(&at.stream)).await
        {
            Ok(went_on) => more |= went_on,
            Err(why) if why.starts_with(REVOKED) => return Err(why),
            Err(why) => {
                failed.get_or_insert(format!("{}: {why}", at.stream));
            }
        }
    }
    let scope_text = scope.to_string();
    let now: BTreeMap<String, u64> =
        blocking(library, move |library| library.streams(&scope_text)).await?.into_iter().collect();
    let caught_up: Vec<String> = theirs
        .iter()
        .filter(|(stream, next)| now.get(*stream).copied().unwrap_or(0) >= **next)
        .map(|(stream, _)| stream.clone())
        .collect();
    let scope_text = scope.to_string();
    blocking(library, move |library| library.hold_again(&scope_text, holding, caught_up)).await?;
    match failed {
        Some(why) => Err(why),
        None => Ok(more),
    }
}

/// What this device holds of `stream` of `scope` as it was read, of an
/// earlier making of the hub's stream (`remade`) or pages of one that moved
/// on since (`next`): pages let go of, to be read anew; whether a window is
/// to be taken again (codex-058517ed #10, #11).
pub(super) async fn read_anew(
    replica: &Replica,
    scope: &str,
    stream: &str,
    remade: u64,
    next: u64,
) -> Result<bool, String> {
    let library = &replica.library;
    let (scope_text, stream_text) = (scope.to_string(), stream.to_string());
    let covered = blocking(library, move |library| library.coverage(&scope_text, &stream_text)).await?;
    if covered.is_empty() {
        return Ok(false);
    }
    let earlier = covered.iter().any(|run| run.remade < remade);
    match tiers::hold(replica.tier(), stream) {
        Hold::Metadata if earlier || covered.iter().any(|run| run.through < next) => {
            let (scope_text, stream_text, device) = (scope.to_string(), stream.to_string(), replica.device());
            blocking(library, move |library| library.drop_cached(&scope_text, &stream_text, &device)).await?;
            Ok(false)
        }
        Hold::Recent => Ok(earlier),
        _ => Ok(false),
    }
}

/// Holds `stream` of `scope` as the device's tier holds its kind: from
/// `here`, where it stands, towards `next`, where the hub said it stands.
/// Whether it has more to take than this turn gave.
#[allow(clippy::too_many_arguments)]
pub(super) async fn hold(
    replica: &Replica,
    hub: &HubId,
    link: &Arc<Link>,
    key: &PublicKey,
    scope: &str,
    stream: &str,
    holding: i64,
    mut here: u64,
    next: u64,
    remade: bool,
) -> Result<bool, String> {
    if replica.skips(hub, scope, stream) || matches!(stream, "output" | "artifacts") {
        return Ok(false);
    }
    let managed = link.view().storage;
    if managed && sources::direct(link, scope, stream) {
        // Older sources remain readable through the normal page API. A hub
        // that no longer stores the stream cannot supply a newer window.
        let Some(source) = Source::find(replica, link, scope, stream).await? else { return Ok(false) };
        let Some(head) = source.head(replica, link, stream).await? else { return Ok(false) };
        if stream == "timeline" && here == 0 && head.window && head.next > RECENT_BEHIND {
            here = source.window(replica, link, holding).await?;
        }
        let more = frames(replica, link, scope, stream, holding, here, head.next, u64::MAX, Some(&source))
            .await?
            .unwrap_or(true);
        return if !more && stream == "timeline" {
            backfill(replica, link, scope, stream, holding, Some(&source)).await
        } else {
            Ok(more)
        };
    }
    let complete = managed && fastctx_types::assets::of_conversation(scope);
    let tier = if complete { Tier::Whole } else { replica.tier() };
    match tiers::hold(tier, stream) {
        // Described only: asked for as it is read.
        Hold::Metadata => return Ok(false),
        // Far behind, or its window of an earlier making: the window, anew.
        Hold::Recent if remade || next.saturating_sub(here) > RECENT_BEHIND => {
            if let Some(head) = window(replica, hub, link, key, scope, stream, holding, remade).await? {
                here = here.max(head);
            }
        }
        _ => {}
    }
    // A recent stream close behind by count, catching up by its frames as
    // far as its bytes allow: past them, its window, then on from there.
    let most = if tiers::hold(tier, stream) == Hold::Recent { RECENT_BYTES } else { u64::MAX };
    let more = match frames(replica, link, scope, stream, holding, here, next, most, None).await? {
        Some(more) => more,
        None => {
            let at = window(replica, hub, link, key, scope, stream, holding, false).await?;
            let (scope_text, stream_text) = (scope.to_string(), stream.to_string());
            let here = match at {
                Some(head) => head,
                None => blocking(&replica.library, move |library| library.stream_next(&scope_text, &stream_text))
                    .await?.unwrap_or(here),
            };
            frames(replica, link, scope, stream, holding, here, next, u64::MAX, None).await?.unwrap_or(true)
        }
    };
    // Holding whole, what is below a window taken before comes too (PH03).
    if tier == Tier::Whole && !more {
        return backfill(replica, link, scope, stream, holding, None).await;
    }
    Ok(more)
}

/// Installs the hub's window of `stream`, its word checked under the pinned
/// key — `again` over one at its very head, of an earlier making: where its
/// frames go on from, when it was installed.
#[allow(clippy::too_many_arguments)]
async fn window(
    replica: &Replica,
    hub: &HubId,
    link: &Arc<Link>,
    key: &PublicKey,
    scope: &str,
    stream: &str,
    holding: i64,
    again: bool,
) -> Result<Option<u64>, String> {
    let Reply::Window { generation, next, head, bytes, remade, low, entries, word } =
        ask(replica, link, Request::Window { scope: scope.to_string(), stream: stream.to_string() }).await?
    else {
        return Err("the hub did not give the stream's window".into());
    };
    let window = Window {
        scope: scope.to_string(),
        stream: stream.to_string(),
        generation,
        next,
        head: head.array().ok_or("a window's head is 32 bytes")?,
        bytes,
        remade,
        low: low.map(|(place, item)| (place.0, item.0)),
        entries: entries.into_iter().map(entry).collect::<Result<_, _>>()?,
    };
    if !replica.pins.heard(hub, key, &window.statement(), &word.0) {
        return Err("the window is not the hub's".into());
    }
    let library = &replica.library;
    match blocking(library, move |library| library.install_window(window, holding, again)).await? {
        Installed::Installed => Ok(Some(next)),
        Installed::Behind => Ok(None),
    }
}

/// An item of a hub's answer as the library takes it.
pub(super) use crate::history_window::entry;

async fn batch(
    replica: &Replica,
    link: &Arc<Link>,
    scope: &str,
    stream: &str,
    at: u64,
    source: Option<&Source>,
) -> Result<Vec<wire::Frame>, String> {
    if let Some(source) = source {
        let frames = source.frames(replica, link, stream, at).await?;
        if frames.is_empty() {
            return Err(format!("the source has no frame of {stream} from {at}"));
        }
        return Ok(frames);
    }
    let request =
        Request::Frames { scope: scope.to_owned(), stream: stream.to_owned(), from: at, limit: FRAMES_AT_ONCE };
    let Reply::Frames { mut frames, ticket } = ask(replica, link, request).await? else {
        return Err("the hub did not give frames".into());
    };
    bring(link, ticket, &mut frames).await?;
    Ok(frames)
}

/// Takes the frames of `stream` of `scope` from `at` towards `next`, at most
/// a turn's records; whether more are left, or none when `most` bytes of
/// frames were taken before it got there.
#[allow(clippy::too_many_arguments)]
async fn frames(
    replica: &Replica,
    link: &Arc<Link>,
    scope: &str,
    stream: &str,
    holding: i64,
    mut at: u64,
    next: u64,
    most: u64,
    source: Option<&Source>,
) -> Result<Option<bool>, String> {
    let library = &replica.library;
    let from = at;
    let mut spent = 0u64;
    while at < next {
        let frames = batch(replica, link, scope, stream, at, source).await?;
        if frames.is_empty() {
            break;
        }
        let began = at;
        let mut went = false;
        for frame in frames {
            spent += (frame.header.0.len() + frame.signature.0.len() + frame.body.0.len()) as u64;
            let raw = RawFrame {
                header: frame.header.0,
                signature: frame.signature.0,
                body: frame.body.0,
                objects: Vec::new(),
            };
            let scope_text = scope.to_string();
            match blocking(library, move |library| {
                library.import(&scope_text, raw, &DeviceKeys, Holder::Replica, holding)
            })
            .await?
            {
                Imported::Applied { next: reached, .. } => {
                    at = reached;
                    went = true;
                }
                Imported::Already => {}
                Imported::Gap { from, .. } => {
                    went |= from != began;
                    at = from;
                }
                Imported::Conflict => {
                    return Err(format!("{stream} of {scope} holds other records at a place the hub gave"));
                }
                Imported::Epoch(epoch) => {
                    return Err(format!(
                        "{stream} of {scope} has a frame of epoch {epoch} the hub gave no descriptor of"
                    ));
                }
            }
        }
        if !went {
            return Err(format!("{stream} of {scope}: the hub's frames from {began} take it no further"));
        }
        if at < next && spent > most {
            return Ok(None);
        }
        if at < next && at.saturating_sub(from) >= RECORDS_A_TURN {
            return Ok(Some(true));
        }
    }
    Ok(Some(false))
}

/// Takes what is below a window of `stream` held before, a turn at a time,
/// chained to the window's head (PH03); whether more are left.
async fn backfill(
    replica: &Replica,
    link: &Arc<Link>,
    scope: &str,
    stream: &str,
    holding: i64,
    source: Option<&Source>,
) -> Result<bool, String> {
    let library = &replica.library;
    let (scope_text, stream_text) = (scope.to_string(), stream.to_string());
    let from_source = source.is_some();
    let Some(begun) = blocking(library, move |library| {
        if from_source {
            crate::history_window::start(library, &scope_text, holding)
        } else {
            library.begin_backfill(&scope_text, &stream_text, holding)
        }
    })
    .await?
    else {
        return Ok(false);
    };
    let mut at = begun.at;
    while at < begun.through {
        let frames = batch(replica, link, scope, stream, at, source).await?;
        if frames.is_empty() {
            return Err(format!("{stream} of {scope}: the hub gave no frames below its window from {at}"));
        }
        for frame in frames {
            let raw = RawFrame {
                header: frame.header.0,
                signature: frame.signature.0,
                body: frame.body.0,
                objects: Vec::new(),
            };
            let scope_text = scope.to_string();
            match blocking(library, move |library| library.import_backfill(&scope_text, raw, &DeviceKeys, holding))
                .await?
            {
                Backfilled::Applied { at: reached } => at = reached,
                Backfilled::Whole => return Ok(false),
                Backfilled::Already => {}
                Backfilled::Gap { from } => at = from,
                Backfilled::Restarted => {
                    return Err(format!(
                        "{stream} of {scope}: the frames below its window do not chain to its head; taken again"
                    ));
                }
            }
        }
        if at.saturating_sub(begun.at) >= RECORDS_A_TURN {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Brings the bodies of `frames` that travel apart, in order, under
/// `ticket`.
async fn bring(link: &Arc<Link>, ticket: u64, frames: &mut [wire::Frame]) -> Result<(), String> {
    if frames.iter().all(|frame| frame.apart == 0) {
        return Ok(());
    }
    if ticket == 0 {
        return Err("the hub sent frame bodies apart under no ticket".into());
    }
    let mut incoming = link.get_object(ticket).await?;
    let mut expected = 0u64;
    for frame in frames.iter_mut().filter(|frame| frame.apart > 0) {
        if frame.apart > wire::APART_FRAME_BYTES || !frame.body.0.is_empty() {
            return Err("a frame body apart is at most 2 MiB and comes alone".into());
        }
        let mut body = Vec::with_capacity(frame.apart as usize);
        while (body.len() as u64) < frame.apart {
            let (index, bytes) = incoming.chunk().await?;
            if index != expected {
                return Err("frame bodies come in order".into());
            }
            expected += 1;
            body.extend_from_slice(&bytes);
        }
        if body.len() as u64 != frame.apart {
            return Err("a frame body came longer than the hub said".into());
        }
        frame.body = Bytes::from(body);
        frame.apart = 0;
    }
    incoming.done().await
}

/// Takes in a page of `stream` of `scope` below `before`, as it is read
/// (§29 3.4); whether it was taken.
pub(super) async fn older(
    replica: &Replica,
    link: &Arc<Link>,
    scope: &str,
    stream: &str,
    before: Option<(Vec<u8>, Vec<u8>)>,
    limit: u32,
) -> Result<fastctx_content::v2::OlderTaken, String> {
    let library = &replica.library;
    let key = scope.to_string();
    let holding = blocking(library, move |library| library.holding(&key)).await?.ok_or("the scope is not held here")?;
    let asked = blocking(library, |library| library.page_token()).await?;
    let request = Request::Older {
        scope: scope.to_string(),
        stream: stream.to_string(),
        before: before.clone().map(|(place, item)| (Bytes::from(place), Bytes::from(item))),
        limit,
    };
    let Reply::Older { through, entries, more, remade } = ask(replica, link, request).await? else {
        return Err("the hub did not give the page".into());
    };
    let older = fastctx_content::v2::Older {
        scope: scope.to_string(),
        stream: stream.to_string(),
        through,
        before,
        entries: entries.into_iter().map(entry).collect::<Result<_, _>>()?,
        more,
        remade,
    };
    blocking(library, move |library| library.install_older(older, holding, asked)).await
}

/// Facts already checked under the pinned key on the way in.
struct Trusted;

impl fastctx_content::v2::HubVerifier for Trusted {
    fn verify(&self, _: &[u8], _: &[u8]) -> bool {
        true
    }
}

/// Checks a frame's signature against its ordering device's key.
struct DeviceKeys;

impl Verifier for DeviceKeys {
    fn verify(&self, header: &Header, header_bytes: &[u8], signature: &[u8]) -> bool {
        let Ok(signature) = <[u8; 64]>::try_from(signature) else { return false };
        PublicKey::from_bytes(header.key)
            .verify(
                fastctx_net::sign::Domain::SyncSourceBatch,
                header_bytes,
                &fastctx_net::sign::Signature::from_bytes(signature),
            )
            .is_ok()
    }
}
