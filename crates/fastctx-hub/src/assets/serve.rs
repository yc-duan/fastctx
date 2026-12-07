//! What the hub answers a device's asset requests (design §6.4–§6.6, §7,
//! §8, §17). Every answer goes through the read gate first: the scope is
//! described, and one of the accounts behind the request reads it in the
//! directory as it stands; a stream is given only to a device its class
//! lets hold it. A hub that found it was put back answers nothing of
//! assets but why.

use super::scopes::{self, Scope};
use super::{Assets, chain};
use fastctx_content::ObjectRef;
use fastctx_content::v2::{
    Cutoff, EpochKind, FrameKey, Head, Header, RawFrame, Received, Standing, Successor, Taking, Verifier,
    applied_statement, parked_statement,
};
use fastctx_net::authorization::Lookup as _;
use fastctx_net::directory_index::Indexed;
use fastctx_net::sign::{Domain, PublicKey, Signature};
use fastctx_platform::readings::counter_of;
use fastctx_storage::rusqlite::{OptionalExtension, params};
use fastctx_types::MachineName;
use fastctx_types::assets::{self as wire, Bytes, Reply, Request};
use std::sync::Arc;

/// Frames given in one answer at most.
const FRAMES_AT_ONCE: u32 = 64;
/// Streams one page of what changed in an owner library looks at.
const CHANGES_AT_ONCE: usize = 512;
/// Bytes of frames given in one answer at most.
const FRAME_BYTES_AT_ONCE: usize = 4 << 20;
/// How long the hub's word that a device holds a scope stands
/// (`Request::Permits`): what a right taken back still opens elsewhere.
const PERMIT_FOR: std::time::Duration = std::time::Duration::from_secs(120);

/// Checks a frame's signature against its ordering device's key, under the
/// domain the device signs frames in.
struct DeviceKeys;

impl Verifier for DeviceKeys {
    fn verify(&self, header: &Header, header_bytes: &[u8], signature: &[u8]) -> bool {
        let Ok(signature) = <[u8; 64]>::try_from(signature) else { return false };
        PublicKey::from_bytes(header.key)
            .verify(Domain::SyncSourceBatch, header_bytes, &Signature::from_bytes(signature))
            .is_ok()
    }
}

/// Who may open the first epoch of `stream` of a conversation's scope, the
/// hub having none of it yet (AQ07): the device that orders the
/// conversation's timeline — where it lives now — or, before anything of it
/// is ordered, the machine it was born on. Another reader of the scope
/// cannot take a new stream first. Other scopes are not gated here.
fn first_epoch_gate(
    assets: &Assets,
    directory: &Indexed<'_>,
    kept: &Scope,
    scope: &str,
    stream: &str,
    device: &[u8; 32],
) -> Result<(), String> {
    // A sentinel's wakes, begun by the machine its stream names — which the
    // kind's own rule holds every frame to — where one of the conversation's
    // sentinels lives on it as the hub keeps them (§29, 2.7).
    if stream.starts_with("sentinel-runs/") {
        return sentinel_runs_gate(assets, directory, kept, scope, stream, device);
    }
    // A conversation's scope, or a body's — a conversation opened on a
    // machine shared whole, or that machine's log — begun on its machine;
    // what an account does on a machine, on that machine; what a machine
    // did and spent for an account, by the machine its stream names (AS14).
    // A body's machine is the member whose body it is now: its key, its
    // owner and when that owner was opened make the body's name, so neither
    // one gone from the network nor another that took its name begins a
    // body's stream (AT06).
    let mut of_body = None;
    let born_on = match &kept.descriptor.readers {
        wire::Readers::Conversation { born_on, .. } => born_on.clone(),
        wire::Readers::Body { body, .. } => {
            of_body = Some(body.clone());
            match &kept.bodies {
                Some(bodies) => bodies.machine(body).map_err(|error| error.to_string())?,
                None => None,
            }
        }
        wire::Readers::Working { machine, .. } => Some(machine.clone()),
        wire::Readers::Account { .. } => {
            let Some((_, named)) = stream.split_once('/') else { return Ok(()) };
            let library = scopes::library(assets, kept)?;
            if library.last_epoch(scope, stream).map_err(|error| error.to_string())?.is_some() {
                return Ok(());
            }
            let hex: String = device[..8].iter().map(|byte| format!("{byte:02x}")).collect();
            return if named == hex {
                Ok(())
            } else {
                Err(format!("{stream} of {scope} is begun by the machine it names"))
            };
        }
        _ => return Ok(()),
    };
    let library = scopes::library(assets, kept)?;
    if library.last_epoch(scope, stream).map_err(|error| error.to_string())?.is_some() {
        return Ok(());
    }
    // A body's machine is the one it was kept as, though its owner changed
    // since (§29, 2.1).
    let of_its_body = |member: &fastctx_net::directory::Member| match (&of_body, &kept.bodies) {
        (None, _) => true,
        (Some(body), Some(bodies)) => bodies.is_of(directory.all, body, &member.name).unwrap_or(false),
        (Some(body), None) => directory.all.body_of(&member.name).as_ref() == Some(body),
    };
    // The machine it was born on by any name it had; one gone from the
    // network begins nothing, and another reader does not begin it in its
    // stead: the account that opened it adopts it (§29, 2.3; codex-5c30d5e9
    // B07). A conversation born assisting an account names no machine, and
    // whichever of its readers orders it first begins it.
    let source = match library
        .last_epoch(scope, <fastctx_content::v2::Timeline as fastctx_content::v2::Kind>::STREAM)
        .map_err(|error| error.to_string())?
    {
        Some((_, orderer)) => orderer,
        None => match born_on.as_ref().map(|machine| directory.all.find_member(machine)) {
            Some(Some(member)) if of_its_body(member) => *member.key.as_bytes(),
            _ if of_body.is_some() => {
                return Err(format!("{stream} of {scope} is begun by its body's machine, which is not here"));
            }
            Some(_) => {
                return Err(format!(
                    "{stream} of {scope} is begun by the machine it was born on, which is not here: the account that opened it adopts it"
                ));
            }
            None => return Ok(()),
        },
    };
    // The device the frame says made it, whose signature `take` checks:
    // one handing on its predecessor's first frame hands on the
    // predecessor's (AR06).
    if source != *device {
        return Err(format!("{stream} of {scope} is begun by the machine the conversation lives on"));
    }
    Ok(())
}

/// Whether `device` may begin `stream`, a sentinel's wakes, of the
/// conversation's scope `scope`: one of the conversation's sentinels as the
/// hub keeps them (the `sentinels` stream it orders into the scope) lives
/// on it, or lived on it before it moved on (`sentinel_homes`).
fn sentinel_runs_gate(
    assets: &Assets,
    directory: &Indexed<'_>,
    kept: &Scope,
    scope: &str,
    stream: &str,
    device: &[u8; 32],
) -> Result<(), String> {
    let hex: String = device[..8].iter().map(|byte| format!("{byte:02x}")).collect();
    if stream.strip_prefix("sentinel-runs/") != Some(hex.as_str()) {
        return Err(format!("{stream} of {scope} is written by the machine it names"));
    }
    let library = scopes::library(assets, kept)?;
    if library.last_epoch(scope, stream).map_err(|error| error.to_string())?.is_some() {
        return Ok(());
    }
    let sentinels = <fastctx_content::v2::ConversationSentinel as fastctx_content::v2::Kind>::STREAM;
    let mut after = None;
    loop {
        let page = library.page(scope, sentinels, after.take(), 256).map_err(|error| error.to_string())?;
        let full = page.len() == 256;
        for entry in &page {
            let home = sentinel_record(&library, entry)
                .and_then(|record| record["body"]["definition"]["home"].as_str().map(str::to_string))
                .and_then(|home| fastctx_types::MachineName::try_from(home).ok());
            if home
                .and_then(|home| directory.all.find_member(&home))
                .is_some_and(|member| member.key.as_bytes() == device)
            {
                return Ok(());
            }
        }
        match page.last() {
            Some(last) if full => after = Some((last.order.clone(), last.item.clone())),
            _ => break,
        }
    }
    // Or lived on: its home before it moved on (freeze spec §六, now or ever).
    for home in super::sentinel_homes::ever(assets, scope)? {
        let found = fastctx_types::MachineName::try_from(home)
            .ok()
            .and_then(|home| directory.all.find_member(&home).map(|member| *member.key.as_bytes()));
        if found.is_some_and(|key| key == *device) {
            return Ok(());
        }
    }
    Err(format!("{stream} of {scope} is begun by a machine one of the conversation's sentinels lives or lived on"))
}

/// A sentinel's account record as the scope holds it: its body, or the one
/// object it is in (`mirror::fitted`).
fn sentinel_record(
    library: &fastctx_content::v2::Library,
    entry: &fastctx_content::v2::Entry,
) -> Option<serde_json::Value> {
    let value: serde_json::Value = serde_json::from_slice(&entry.body).ok()?;
    if value.get("in_object").and_then(serde_json::Value::as_bool) != Some(true) {
        return Some(value);
    }
    let [object] = entry.objects.as_slice() else { return None };
    let (mut bytes, mut at) = (Vec::new(), 0u64);
    while at < object.size {
        let piece = library.read(&object.hash, at, 1 << 20).ok()?;
        if piece.is_empty() {
            return None;
        }
        at += piece.len() as u64;
        bytes.extend_from_slice(&piece);
    }
    serde_json::from_slice(&bytes).ok()
}

/// The kinds the hub takes records of, each judged by its own rule (design
/// §11); a record of a kind not registered is refused.
pub(crate) fn kinds() -> Arc<fastctx_content::v2::Kinds> {
    let kinds = fastctx_content::v2::Kinds::new()
        .register::<fastctx_content::v2::Timeline>()
        .register::<fastctx_content::v2::ConversationMeta>()
        .register::<fastctx_content::v2::ConversationWords>()
        .register::<fastctx_content::v2::ConversationAttachment>()
        .register::<fastctx_content::v2::JobFacts>()
        .register::<fastctx_content::v2::JobOutput>()
        .register::<fastctx_content::v2::ConversationPlan>()
        .register::<fastctx_content::v2::ConversationHistory>()
        .register::<fastctx_content::v2::ConversationGoal>()
        .register::<fastctx_content::v2::ConversationSentinel>()
        .register::<fastctx_content::v2::AccountSettings>()
        .register::<fastctx_content::v2::AccountSkill>()
        .register::<fastctx_content::v2::AccountSkillHead>()
        .register::<fastctx_content::v2::AccountSkillFile>()
        .register::<fastctx_content::v2::ProjectLedger>()
        .register::<fastctx_content::v2::MachineAudit>()
        .register::<fastctx_content::v2::AccountNotice>()
        .register::<fastctx_content::v2::MachineLog>()
        .register::<fastctx_content::v2::McpLog>()
        .register::<fastctx_content::v2::HubLog>()
        .register::<fastctx_content::v2::ConversationTimer>()
        .register::<fastctx_content::v2::ConversationSentinelRun>()
        .register::<fastctx_content::v2::ConversationArtifact>()
        .register::<fastctx_content::v2::AccountProfile>()
        .register::<fastctx_content::v2::AccountCollaboration>()
        .register::<fastctx_content::v2::AccountActivity>()
        .register::<fastctx_content::v2::AccountUsage>()
        .register::<fastctx_content::v2::ConversationDraft>()
        .register::<fastctx_content::v2::ConversationFileChange>();
    #[cfg(test)]
    let kinds = kinds.register::<super::drill_kinds::Plain>();
    Arc::new(kinds)
}

fn array(bytes: &Bytes, what: &str) -> Result<[u8; 32], String> {
    bytes.array().ok_or_else(|| format!("{what} is 32 bytes"))
}

fn object(object: &ObjectRef) -> wire::ObjectRef {
    wire::ObjectRef { hash: object.hash.into(), size: object.size }
}

fn received(received: Received) -> wire::Received {
    match received {
        Received::Applied { change, prefix, signature, drained } => wire::Received::Applied {
            change,
            prefix: prefix.into(),
            word: signature.into(),
            applied: drained.applied,
            through: drained.through,
            refused: drained.refused.map(|refused| wire::Refused {
                header: refused.header.into(),
                why: refused.why,
                word: refused.signature.into(),
            }),
        },
        Received::Parked { sequence, accumulated, signature } => {
            wire::Received::Parked { sequence, accumulated: accumulated.into(), word: signature.into() }
        }
        Received::Rejected { why, from, signature } => wire::Received::Rejected { why, from, word: signature.into() },
        Received::Gap { from, to } => wire::Received::Gap { from, to },
        Received::Missing(objects) => wire::Received::Missing { objects: objects.iter().map(object).collect() },
        Received::Prove(objects) => wire::Received::Prove { objects: objects.iter().map(object).collect() },
    }
}

/// The scope `key`, through the read gate; the machine is told from now
/// on when a stream of it moves.
pub(super) fn gated(
    assets: &Assets,
    directory: &Indexed<'_>,
    machine: &MachineName,
    key: &str,
) -> Result<Scope, String> {
    let scope = scopes::scope(assets, key)?.ok_or_else(|| format!("there is no scope {key}"))?;
    if !scopes::readable(directory, machine, &scope) {
        assets.gone(key, machine);
        return Err(format!("none of this machine's accounts reads the scope {key}"));
    }
    assets.holds(key, machine);
    Ok(scope)
}

/// Whether an account that opened `scope` is logged in on `machine`: such
/// an account may give what it opened to a machine of its own, the device it
/// lived on lost (design §28.10). The account as it was opened, the
/// descriptor's `born` says: one made again under its name since, though a
/// member of the body now, did not open it.
fn opened_here(directory: &Indexed<'_>, machine: &MachineName, scope: &Scope) -> bool {
    use fastctx_types::assets::Readers;
    let openers: Vec<&fastctx_types::AccountName> = match &scope.descriptor.readers {
        Readers::Conversation { openers, .. } => openers.iter().collect(),
        Readers::Account { account } => vec![account],
        Readers::Body { opener, .. } => vec![opener],
        Readers::Working { account, .. } => vec![account],
        Readers::Project { .. } | Readers::Hub => Vec::new(),
    };
    let as_born = |account: &fastctx_types::AccountName| {
        let opened = directory.account(account).map(|found| found.opened.as_millisecond().to_string());
        opened.is_some_and(|opened| scope.descriptor.born.get(&format!("account:{account}")) == Some(&opened))
    };
    openers.into_iter().any(|account| directory.logged_in(machine, account) && as_born(account))
}

/// The scope `key` and `stream` of it, through the read gate and the
/// stream's class.
fn held(
    assets: &Assets,
    directory: &Indexed<'_>,
    machine: &MachineName,
    key: &str,
    stream: &str,
) -> Result<Scope, String> {
    let scope = gated(assets, directory, machine, key)?;
    if !scopes::holds(directory, machine, &scope, stream) {
        return Err(format!("this machine does not hold {stream} of the scope {key}"));
    }
    Ok(scope)
}

/// An answer of what `machine` may hold, judged again by the directory as
/// it stands now (`holdings::recheck`).
pub(crate) fn recheck_holdings(
    assets: &Assets,
    directory: &Indexed<'_>,
    now: &str,
    machine: &MachineName,
    reply: Reply,
) -> Result<Reply, String> {
    super::holdings::recheck(assets, directory, now, machine, reply)
}

/// An answer about the scope `key` made by the directory as it stood when
/// the request began, judged again by the directory as it stands now: one
/// the machine may no longer have is answered `Revoked` (design §6.3).
pub(crate) fn recheck(
    assets: &Assets,
    directory: &Indexed<'_>,
    machine: &MachineName,
    key: &str,
    stream: Option<&str>,
    reply: Reply,
) -> Result<Reply, String> {
    if matches!(reply, Reply::Revoked { .. } | Reply::Sealed { .. }) {
        return Ok(reply);
    }
    // Sealed for a recovery, what helps it recover is still answered: where
    // the hub stands and what it made of a frame handed back (§28.38).
    if let Some(why) = assets.sealed()
        && (Assets::is_start_seal(&why) || !matches!(reply, Reply::Standing { .. } | Reply::HandedBack { .. }))
    {
        return Ok(assets.sealed_reply(why));
    }
    let Some(scope) = scopes::scope(assets, key)? else { return Ok(reply) };
    if !scopes::readable(directory, machine, &scope)
        || super::retired::whole(&scope)
        || stream.is_some_and(|stream| !scopes::holds(directory, machine, &scope, stream))
    {
        assets.gone(key, machine);
        return Ok(Reply::Revoked { scope: key.to_string() });
    }
    // An answer about several streams, each judged again.
    Ok(match reply {
        Reply::Streams { streams, mut withheld } => {
            let (held, gone): (Vec<_>, Vec<_>) =
                streams.into_iter().partition(|at| scopes::holds(directory, machine, &scope, &at.stream));
            withheld.extend(gone.into_iter().map(|at| at.stream));
            Reply::Streams { streams: held, withheld }
        }
        Reply::Standing { streams } => {
            if let Some(gone) =
                streams.iter().find(|standing| !scopes::holds(directory, machine, &scope, &standing.stream))
            {
                return Err(format!("this machine does not hold {} of the scope {key}", gone.stream));
            }
            Reply::Standing { streams }
        }
        reply => reply,
    })
}

/// The stream a request is of, if it is of one.
pub(crate) fn stream_of(request: &Request) -> Option<&str> {
    // Every request named: one added later is judged here before it is
    // answered, not passed by (AL03).
    match request {
        Request::Frames { stream, .. }
        | Request::HandBack { stream, .. }
        | Request::Succession { stream, .. }
        | Request::Epoch { stream, .. }
        | Request::Takeover { stream, .. }
        | Request::Window { stream, .. }
        | Request::Older { stream, .. }
        | Request::Begin { stream, .. }
        | Request::Stirred { stream, .. }
        | Request::Vouch { stream, .. } => Some(stream),
        // Each scope asked after is judged by itself as it is answered.
        Request::Permits { .. }
        | Request::Open { .. }
        | Request::Describe { .. }
        | Request::Cleared { .. }
        | Request::Holdings { .. }
        | Request::Changes { .. }
        | Request::Tops { .. }
        | Request::Answer { .. }
        | Request::Take { .. }
        | Request::TakeMany { .. }
        | Request::Stage { .. }
        | Request::Cursors { .. }
        | Request::Streams { .. }
        | Request::Put { .. }
        | Request::Get { .. }
        | Request::Report { .. }
        | Request::SyncStatus { .. }
        | Request::Challenge { .. }
        | Request::Proof { .. } => None,
    }
}

/// The chain head `seen` carries, if the hub's word under its keyring
/// stands behind it.
fn heard_seen(assets: &Assets, seen: &wire::Seen) -> Option<(u64, [u8; 32])> {
    let head = seen.head.array()?;
    (assets.keys().heard(&seen.statement.0, &seen.word.0) == Some((seen.seq, head))).then_some((seen.seq, head))
}

/// What a reported receipt says the hub signed, the head it names, and the
/// hub's word on it.
fn receipt_head(receipt: &wire::Reported) -> Result<(Vec<u8>, Head, Vec<u8>), String> {
    let digest = array(&receipt.digest, "a receipt's digest")?;
    let frame = FrameKey {
        scope: &receipt.scope,
        stream: &receipt.stream,
        epoch: receipt.epoch,
        first: receipt.first,
        digest: &digest,
    };
    Ok(match &receipt.said {
        wire::Said::Applied { change, prefix } => {
            let prefix = array(prefix, "a receipt's prefix")?;
            let head = Head { scope: receipt.scope.clone(), change: *change, prefix, parked: 0, accumulated: [0; 32] };
            (applied_statement(&frame, *change, &prefix), head, receipt.word.0.clone())
        }
        wire::Said::Parked { sequence, accumulated } => {
            let accumulated = array(accumulated, "a receipt's accumulator")?;
            let head =
                Head { scope: receipt.scope.clone(), change: 0, prefix: [0; 32], parked: *sequence, accumulated };
            (parked_statement(&frame, *sequence, &accumulated), head, receipt.word.0.clone())
        }
    })
}

/// What `machine` brings that shows the hub was put back, as an ordinary
/// `open` would find it: a chain head the hub's word carried that its chain
/// does not hold, or the hub's receipt of what its libraries no longer
/// hold, neither of a history the hub set aside as it recovered. Why, if so.
fn put_back(
    assets: &Assets,
    directory: &Indexed<'_>,
    machine: &MachineName,
    seen: Option<&wire::Seen>,
    reported: &[wire::Reported],
    pinned: Option<&Bytes>,
    lineage: &[wire::Rotation],
) -> Result<Option<String>, String> {
    // A pinned key that shows the keyring was put back counts as an
    // ordinary open finds it (AJ02); one nothing of the keyring leads to
    // shows nothing here.
    if let Ok(Some(why)) = keyring_behind(assets, machine, seen, pinned, lineage) {
        return Ok(Some(why));
    }
    if let Some((seq, head)) = seen.and_then(|seen| heard_seen(assets, seen)) {
        let kept = assets.control.read_now(move |c| chain::head_at(c, seq)).map_err(|error| error.to_string())?;
        if kept != Some(head) && !assets.closed_head(seq, &head).map_err(|error| error.to_string())? {
            return Ok(Some(format!("{machine} saw the hub's history at {seq} that the hub does not hold")));
        }
    }
    for receipt in reported {
        let Some(scope) = scopes::scope(assets, &receipt.scope)? else { continue };
        if !scopes::readable(directory, machine, &scope) {
            continue;
        }
        let Ok((statement, wanted, word)) = receipt_head(receipt) else { continue };
        if assets.keys().heard(&statement, &word).is_none() {
            continue;
        }
        let library = scopes::library(assets, &scope)?;
        if !library.holds(&wanted).map_err(|error| error.to_string())?
            && !assets.closed_receipt(&wanted).map_err(|error| error.to_string())?
        {
            return Ok(Some(format!(
                "{machine} holds the hub's receipt of {} that the hub's history no longer holds",
                receipt.scope
            )));
        }
    }
    Ok(None)
}

/// What the key `machine` pinned for the hub shows of the hub's keyring
/// (design §17): a key the keyring's own signed rotations lead to that it
/// lacks, or its next key the hub was heard speaking under, means the
/// keyring was put back to before a rotation. Why, if so. A pinned key no
/// rotation of the keyring leads to is refused.
fn keyring_behind(
    assets: &Assets,
    machine: &MachineName,
    seen: Option<&wire::Seen>,
    pinned: Option<&Bytes>,
    lineage: &[wire::Rotation],
) -> Result<Option<String>, String> {
    let Some(pinned) = pinned else { return Ok(None) };
    let pinned = array(pinned, "a pinned key")?;
    let keys = assets.keys();
    if !keys.holds(&pinned) {
        // Only a key the keyring's own signed rotations lead to counts: a
        // key a machine made, signing for itself, shows nothing.
        let lineage: Vec<_> = lineage
            .iter()
            .map(|rotation| (rotation.old.0.clone(), rotation.new.0.clone(), rotation.word.0.clone()))
            .collect();
        if !keys.descends(&pinned, &lineage) {
            return Err("this machine pinned a service key no rotation of this hub's keyring leads to".into());
        }
        return Ok(Some(format!(
            "{machine} pinned a service key of the hub's ({}) its keyring lacks: the keyring was put back to before a rotation; \
             bring back a keyring export that holds it",
            super::witness::hex(&pinned[..8])
        )));
    }
    if keys.is_next(&pinned) {
        // Only a machine that heard the hub speak under it shows it was put
        // in use: the next key's public half was given out with its
        // rotation before.
        let spoken = seen.is_some_and(|seen| {
            fastctx_net::sign::heard_word(&PublicKey::from_bytes(pinned), &seen.statement.0, &seen.word.0).is_some()
        });
        if !spoken {
            return Err("this machine pinned the keyring's next service key, which the hub never spoke under".into());
        }
        return Ok(Some(format!(
            "{machine} pinned the keyring's next service key ({}): the rotation was put in use after this keyring was exported; \
             put it in use with `fastctx hub rotate-key`, then reopen",
            super::witness::hex(&pinned[..8])
        )));
    }
    Ok(None)
}

/// The scope a request is of, if it is of one already described.
pub(crate) fn scope_of(request: &Request) -> Option<&str> {
    match request {
        Request::Open { .. }
        | Request::Describe { .. }
        | Request::Cleared { .. }
        | Request::Holdings { .. }
        | Request::Changes { .. }
        | Request::Tops { .. }
        | Request::Report { .. }
        | Request::SyncStatus { .. }
        // Of the scope the hub asked the object proved for, judged there.
        | Request::Challenge { .. }
        | Request::Proof { .. }
        // Of several scopes, each judged as it is answered.
        | Request::Permits { .. } => None,
        Request::Begin { scope, .. }
        | Request::Stirred { scope, .. }
        | Request::Vouch { scope, .. }
        | Request::Answer { scope, .. }
        | Request::Take { scope, .. }
        | Request::TakeMany { scope, .. }
        | Request::Stage { scope, .. }
        | Request::Cursors { scope, .. }
        | Request::HandBack { scope, .. }
        | Request::Frames { scope, .. }
        | Request::Streams { scope }
        | Request::Epoch { scope, .. }
        | Request::Takeover { scope, .. }
        | Request::Succession { scope, .. }
        | Request::Window { scope, .. }
        | Request::Older { scope, .. }
        | Request::Put { scope, .. }
        | Request::Get { scope, .. } => Some(scope),
    }
}

/// What a request came on: how much its answer, and what it brings, may
/// carry.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Room {
    /// The control connection: a frame body over `INLINE_FRAME_BYTES` goes
    /// apart, under a ticket.
    Control,
    /// An asset line (`fastctx_types::asset_lines`): frames come and go
    /// whole, as many as a line's exchange carries.
    Line,
}

/// Whether a stream's succession may be given whole as a request is
/// answered: only once its device's turn came (`pace`). Every other request
/// is answered alike either way.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Whole {
    /// Not yet: what would be given whole is answered `pace::WHOLE`.
    Waits,
    /// The device's turn came.
    Turned,
}

/// Answers `request` from `machine`, whose key is `key`, against the
/// directory `directory`, as the control connection brings it. Call on a
/// thread that may block.
#[cfg(all(test, feature = "content-drill"))]
pub(crate) fn ask(
    assets: &Assets,
    directory: &Indexed<'_>,
    basis: &dyn Fn() -> String,
    machine: &MachineName,
    key: &PublicKey,
    request: Request,
) -> Result<Reply, String> {
    ask_in(assets, directory, basis, machine, key, request, Room::Control, Whole::Turned, None)
}

/// A succession whose answer given whole comes to `bytes`, refused as the
/// control connection refuses it once made when that is more than `most`
/// (`outq::answers::frames`).
fn too_long(bytes: u64, most: usize) -> Result<(), String> {
    if bytes <= most as u64 {
        return Ok(());
    }
    counter_of("hub.succession", "too_large").add(1);
    Err(crate::outq::too_large_in_parts(bytes as usize))
}

/// `ask`, of a request that came with `room`, a succession given whole only
/// as `whole` lets it and only if its JSON comes to no more than `most`
/// bytes, where the answer goes so.
#[allow(clippy::too_many_arguments)]
pub(crate) fn ask_in(
    assets: &Assets,
    directory: &Indexed<'_>,
    basis: &dyn Fn() -> String,
    machine: &MachineName,
    key: &PublicKey,
    request: Request,
    room: Room,
    whole: Whole,
    most: Option<usize>,
) -> Result<Reply, String> {
    if let Some(why) = assets.sealed() {
        // Sealed for a recovery, a device asks where the hub stands and hands
        // back what the hub signed past it (§28.38); nothing else is served.
        if !Assets::is_start_seal(&why) {
            let recovery = assets.restores() + 1;
            match request {
                Request::Cursors { scope, holding, streams } => {
                    return super::handback::cursors(assets, directory, machine, key, &scope, holding, streams);
                }
                Request::HandBack { scope, stream, frame, objects } => {
                    return super::handback::hand_back(
                        assets, directory, machine, recovery, scope, stream, frame, objects,
                    );
                }
                _ => {}
            }
        }
        // What a machine brings while sealed, as far as the hub's word stands
        // behind it, is kept for the recovery.
        if let Request::Open { seen, reported, pinned, lineage, .. } = &request {
            let heard = seen.as_ref().and_then(|seen| heard_seen(assets, seen));
            let receipts: Vec<_> = reported
                .iter()
                .filter_map(|receipt| receipt_head(receipt).ok())
                .filter(|(statement, _, word)| assets.keys().heard(statement, word).is_some())
                .map(|(_, head, _)| head)
                .collect();
            let _kept_at = assets.brought(machine, heard, receipts.clone());
            // Sealed only as it started when the machine came, the hub that
            // is shown it was put back seals for its recovery instead: the
            // super administrator can no longer open it as an ordinary
            // start. Opened meanwhile, it is sealed all the same: what the
            // machine brought stands either way (AJ01).
            if Assets::is_start_seal(&why) {
                match put_back(assets, directory, machine, seen.as_ref(), reported, pinned.as_ref(), lineage)? {
                    Some(found) => {
                        assets.seal(&found);
                        return Ok(assets.sealed_reply(found));
                    }
                    // Judged to show nothing: only what is judged so goes
                    // as the seal is opened (AO01).
                    None => super::brought::judged(assets, machine, heard, &receipts),
                }
            }
        }
        return Ok(assets.sealed_reply(why));
    }
    // A scope deleted with its conversation is read by none: whatever is
    // asked of it, its device lets go of what it holds (`deleted`).
    if let Some(key) = scope_of(&request)
        && assets.was_deleted(key)
    {
        assets.gone(key, machine);
        return Ok(Reply::Revoked { scope: key.to_string() });
    }
    if let Request::Describe { scope, .. } = &request
        && assets.was_deleted(scope)
    {
        return Ok(Reply::Revoked { scope: scope.clone() });
    }
    // A scope this machine reads no more is answered so, whatever was asked
    // of it: its device stops using what it holds (§4.5, §6.3). So is one the
    // hub gives no device any more (`retired`).
    if let Some(key) = scope_of(&request)
        && let Some(scope) = scopes::scope(assets, key)?
        && (!scopes::readable(directory, machine, &scope) || super::retired::whole(&scope))
    {
        assets.gone(key, machine);
        return Ok(Reply::Revoked { scope: key.to_string() });
    }
    match request {
        Request::Open { version, seen, reported, pinned, lineage } => {
            open(assets, directory, machine, key, version, seen, reported, pinned, lineage)
        }
        Request::Describe { scope, readers, classes, born, begun } => Ok(Reply::Described {
            descriptor: scopes::describe(assets, directory, machine, &scope, readers, classes, (&born, begun))?,
        }),
        Request::Answer { scope, header, signature } => {
            let kept = gated(assets, directory, machine, &scope)?;
            let library = scopes::library(assets, &kept)?;
            let word = library
                .answer(&scope, &header.0, &signature.0, &DeviceKeys, assets.signer().as_ref())
                .map_err(|error| error.to_string())?;
            Ok(Reply::Word { received: word.map(received) })
        }
        Request::Holdings { after } => super::holdings::list(assets, directory, machine, after, basis()),
        Request::Stage { scope, size } => {
            let kept = gated(assets, directory, machine, &scope)?;
            super::objects::stage(assets, machine, key, kept, size)
        }
        Request::Take { scope, frame, proven: _, staged } => {
            let kept = gated(assets, directory, machine, &scope)?;
            // The streams the hub orders itself take no frame a device
            // brings, its own given back among them: after a recovery the hub
            // writes them again from its records, and a replica follows it
            // (design §28.17; AS02, AS07).
            if Header::decode(&frame.header.0).is_ok_and(|header| fastctx_content::v2::hub_orders(&header.stream)) {
                return Err("the hub orders that stream itself".into());
            }
            // A stream's first epoch is opened by its source alone (AQ07),
            // signed by the very device it names (AS01).
            if let Ok(header) = Header::decode(&frame.header.0) {
                if header.key != header.device {
                    return Err("a frame is signed by the device it names".into());
                }
                first_epoch_gate(assets, directory, &kept, &scope, &header.stream, &header.device)?;
            }
            // A body too large for the control connection was staged apart
            // under its ticket (§7.1), and stays there while the frame
            // waits for objects.
            let body = if staged != 0 {
                if !frame.body.0.is_empty() {
                    return Err("a frame staged apart comes without its body".into());
                }
                let body = match assets.objects.apart.body(staged, key.as_bytes()) {
                    Ok(taken) => taken,
                    // Settled already, its body let go: the same frame asked
                    // again hears what the hub said of it.
                    Err(why) => {
                        let library = scopes::library(assets, &kept)?;
                        let word = library
                            .answer(&scope, &frame.header.0, &frame.signature.0, &DeviceKeys, assets.signer().as_ref())
                            .map_err(|error| error.to_string())?;
                        return match word {
                            Some(word) => Ok(Reply::Received { received: received(word) }),
                            None => Err(why),
                        };
                    }
                };
                if body.0.len() as u64 != frame.apart {
                    assets.objects.apart.untake(staged, key.as_bytes(), body.1);
                    return Err("the body staged under that ticket is not the frame's".into());
                }
                ((*body.0).clone(), body.1)
            } else if frame.too_large() || frame.apart != 0 {
                return Err(format!("a frame body over {} bytes travels apart", wire::INLINE_FRAME_BYTES));
            } else {
                (frame.body.0, 0)
            };
            let (body, take) = body;
            // However this take ends without a word on the frame, its staged
            // body waits for the frame asked again (`touch` and `release`
            // settle it otherwise first).
            struct Untake<'a>(&'a super::apart::Apart, u64, [u8; 32], u64);
            impl Drop for Untake<'_> {
                fn drop(&mut self) {
                    if self.1 != 0 {
                        self.0.untake(self.1, &self.2, self.3);
                    }
                }
            }
            let _untake = Untake(&assets.objects.apart, staged, *key.as_bytes(), take);
            let library = scopes::library(assets, &kept)?;
            let period =
                library.holding(&scope).map_err(|error| error.to_string())?.ok_or("the scope is not held here")?;
            // Only what this device sent every byte of lately, under its key
            // (§6.5), whether the request names it again or not: looked up
            // for each object the frame refers to (AC06).
            let device_key = *key.as_bytes();
            let proven = |hash: &[u8; 32]| assets.objects.proven(&device_key, hash);
            // An object the device reaches through a stream of the scope it
            // holds needs no proof; through the scope alone it does.
            let readable = |object: &ObjectRef| {
                library
                    .streams_reading(&scope, &object.hash)
                    .is_ok_and(|streams| streams.iter().any(|stream| scopes::holds(directory, machine, &kept, stream)))
            };
            let taking = Taking { period, readable: &readable, proven: &proven };
            let frame_header = frame.header.0.clone();
            // What it refers to: once applied, read through it, no longer
            // proved (AF04).
            let referred: Vec<[u8; 32]> = Header::decode(&frame_header)
                .ok()
                .and_then(|header| fastctx_content::v2::open(&header, &body).ok())
                .map(|records| {
                    records
                        .iter()
                        .flat_map(|record| match &record.record.state {
                            fastctx_content::State::Is { objects, .. } => {
                                objects.iter().map(|object| object.hash).collect()
                            }
                            fastctx_content::State::Gone => Vec::new(),
                        })
                        .collect()
                })
                .unwrap_or_default();
            let raw = RawFrame { header: frame.header.0, signature: frame.signature.0, body, objects: Vec::new() };
            let word = library
                .take(&scope, raw, &DeviceKeys, &taking, kinds(), assets.signer())
                .map_err(|error| error.to_string())?;
            fastctx_platform::lab::die_at("take", &scope);
            // Asked to prove what it refers to, the device may answer a
            // challenge for each instead of sending it again (§28.45).
            if let Received::Prove(objects) = &word {
                let asked: Vec<([u8; 32], u64)> = objects.iter().map(|object| (object.hash, object.size)).collect();
                assets.objects.proving.asked(&device_key, &scope, &asked);
            }
            if staged != 0 {
                if matches!(word, Received::Missing(_) | Received::Prove(_)) {
                    assets.objects.apart.touch(staged, key.as_bytes());
                } else {
                    assets.objects.apart.release(staged, key.as_bytes());
                }
            }
            if matches!(word, Received::Applied { .. } | Received::Parked { .. } | Received::Rejected { .. }) {
                assets.changed(kept.owner.clone(), &scope);
                assets.receipted(&scope, machine);
            }
            // Kept by the hub, applied or parked, a frame needs its proofs no
            // more: asked again, it is answered as it was (AF04, AG02).
            if matches!(word, Received::Applied { .. } | Received::Parked { .. }) {
                assets.objects.forget_proofs(&device_key, &referred);
            }
            if matches!(word, Received::Applied { .. }) {
                let stream = Header::decode(&frame_header).map_err(|error| error.to_string())?.stream;
                let next = library
                    .streams(&scope)
                    .map_err(|error| error.to_string())?
                    .into_iter()
                    .find(|(name, _)| name == &stream)
                    .map_or(0, |(_, next)| next);
                assets.moved(&kept.owner, &scope, &stream, next, machine);
            }
            Ok(Reply::Received { received: received(word) })
        }
        Request::TakeMany { scope, frames } => take_many(assets, directory, machine, key, scope, frames, room),
        Request::Cleared { .. } => Err("a machine's word that it cleared is taken with the directory".into()),
        Request::HandBack { .. } => {
            Ok(Reply::HandedBack { kept: false, why: Some("the hub is not sealed for a recovery".into()) })
        }
        Request::Put { scope, object, prove, .. } => {
            let kept = gated(assets, directory, machine, &scope)?;
            super::objects::put(assets, machine, key, kept, &object, prove)
        }
        Request::Get { scope, object, from } => {
            let kept = gated(assets, directory, machine, &scope)?;
            super::objects::get(assets, directory, machine, key, kept, &object, from)
        }
        Request::Cursors { scope, holding, streams } => {
            let kept = gated(assets, directory, machine, &scope)?;
            let library = scopes::library(assets, &kept)?;
            let mut standing = Vec::with_capacity(streams.len());
            for cursor in streams {
                if !scopes::holds(directory, machine, &kept, &cursor.stream) {
                    return Err(format!("this machine does not hold {} of the scope {scope}", cursor.stream));
                }
                let head = array(&cursor.head, "a cursor's chain value")?;
                let said = library
                    .check_cursor(key.as_bytes(), &scope, &cursor.stream, (holding, cursor.sequence, head))
                    .map_err(|error| error.to_string())?;
                standing.push(match said {
                    Standing::Agrees => wire::Standing { stream: cursor.stream, agrees: true, ends: Vec::new() },
                    Standing::Differs(ends) => wire::Standing {
                        stream: cursor.stream,
                        agrees: false,
                        ends: ends.into_iter().map(|(end, head)| (end, head.into())).collect(),
                    },
                });
            }
            Ok(Reply::Standing { streams: standing })
        }
        Request::Frames { scope, stream, from, limit } => {
            let kept = held(assets, directory, machine, &scope, &stream)?;
            if super::retired::stream(&kept, &stream) {
                return Err(format!("the hub gives no device {stream} of the scope {scope} any more"));
            }
            let library = scopes::library(assets, &kept)?;
            let (most, most_bytes) = match room {
                Room::Control => (FRAMES_AT_ONCE as usize, FRAME_BYTES_AT_ONCE),
                Room::Line => (fastctx_types::asset_lines::FRAMES, fastctx_types::asset_lines::FRAME_BYTES),
            };
            // No more frames are read than the answer carries.
            let exported = library
                .export_within(&scope, &stream, from, (limit as usize).min(most), most_bytes)
                .map_err(|error| error.to_string())?;
            let (mut frames, mut bytes, mut apart) = (Vec::new(), 0usize, Vec::new());
            for frame in exported {
                bytes += frame.header.len() + frame.signature.len() + frame.body.len();
                if !frames.is_empty() && bytes > most_bytes {
                    break;
                }
                let mut sent = wire::Frame::whole(frame.header, frame.signature, frame.body);
                // A body too large for the control connection follows on a
                // data connection (§7.1); a line carries every body.
                if room == Room::Control && sent.too_large() {
                    sent.apart = sent.body.0.len() as u64;
                    apart.push(std::mem::take(&mut sent.body.0));
                }
                frames.push(sent);
            }
            let ticket = if apart.is_empty() {
                0
            } else {
                match super::objects::send_apart(assets, machine, key, kept, &stream, apart) {
                    Ok(ticket) => ticket,
                    Err(why) => {
                        // No room for the bodies now: the frames before the
                        // first of them go alone.
                        let first = frames.iter().position(|frame| frame.apart > 0).unwrap_or(0);
                        if first == 0 {
                            return Err(why);
                        }
                        frames.truncate(first);
                        0
                    }
                }
            };
            Ok(Reply::Frames { frames, ticket })
        }
        Request::Changes { owner, after, before, class, limit } => {
            // Only a library that is there is opened: asking never makes one.
            let Some(owned) = super::owners::Owner::from_key(&owner) else {
                return Err(format!("{owner} is not an owner's library"));
            };
            if !assets.has_library(&owned) {
                return Ok(Reply::Changes {
                    generation: String::new(),
                    streams: Vec::new(),
                    top: 0,
                    top_at: 0,
                    through: after,
                    more: false,
                });
            }
            // A library shut since it stood no further than where the device
            // asks from holds nothing after it: the page an opening would read
            // is answered without one, as the devices that follow every
            // library ask each of them every pass (`Owners::latest`).
            if let Some(latest) =
                assets.shut_at(&owned).map_err(|error| error.to_string())?.filter(|latest| after >= latest.change)
            {
                assets.follows(&owned, machine);
                return Ok(Reply::Changes {
                    generation: latest.generation,
                    streams: Vec::new(),
                    top: latest.change,
                    top_at: latest.at,
                    through: after,
                    more: false,
                });
            }
            let library = assets.library(&owned).map_err(|error| error.to_string())?;
            let page = library
                .changes(class, after, before, (limit as usize).clamp(1, CHANGES_AT_ONCE))
                .map_err(|error| error.to_string())?;
            assets.follows(&owned, machine);
            // Each row through the read gate: one this machine may not hold
            // is stepped past, the page's place going on all the same.
            let mut streams = Vec::new();
            for row in page.rows {
                let Some(scope) = scopes::scope(assets, &row.scope)? else { continue };
                if !scopes::readable(directory, machine, &scope)
                    || !scopes::serves(directory, machine, &scope, &row.stream)
                {
                    continue;
                }
                streams.push(wire::ChangedStream {
                    scope: row.scope,
                    stream: row.stream,
                    next: row.next,
                    head: row.head.into(),
                    bytes: row.bytes,
                    remade: row.remade,
                    at: row.at,
                    epoch: row.epoch,
                });
            }
            Ok(Reply::Changes {
                generation: page.generation,
                streams,
                top: page.top,
                top_at: page.top_at,
                through: page.through,
                more: page.more,
            })
        }
        Request::Tops { owners } => {
            if owners.len() > wire::TOPS_A_TIME {
                return Err(format!("at most {} owner libraries are asked after at once", wire::TOPS_A_TIME));
            }
            // Where each stands, as the first page of its changes says it; a
            // library shut is answered without opening it, and asking never
            // makes one (`Request::Changes`). One that cannot be read is left
            // out, for the device to ask a page of its changes as before and
            // be told why there.
            let top = |owner: String| -> std::io::Result<Option<wire::Top>> {
                let Some(owned) = super::owners::Owner::from_key(&owner) else { return Ok(None) };
                let top = if !assets.has_library(&owned) {
                    wire::Top { owner, generation: String::new(), top: 0, top_at: 0 }
                } else if let Some(latest) = assets.shut_at(&owned)? {
                    wire::Top { owner, generation: latest.generation, top: latest.change, top_at: latest.at }
                } else {
                    let page = assets.library(&owned)?.changes(None, 0, None, 1).map_err(std::io::Error::other)?;
                    wire::Top { owner, generation: page.generation, top: page.top, top_at: page.top_at }
                };
                assets.follows(&owned, machine);
                Ok(Some(top))
            };
            Ok(Reply::Tops { tops: owners.into_iter().filter_map(|owner| top(owner).ok().flatten()).collect() })
        }
        Request::Report { report } => super::standing::keep(assets, directory, machine, key.as_bytes(), report),
        // Answered beside the hub's sessions, where who is online is known.
        Request::SyncStatus { .. } => Err("a sync status is asked of the hub itself".into()),
        Request::Challenge { object } => challenge(assets, directory, machine, key, &object),
        Request::Proof { nonce, answer } => proof(assets, key, &nonce, &answer),
        Request::Streams { scope } => {
            let kept = gated(assets, directory, machine, &scope)?;
            let library = scopes::library(assets, &kept)?;
            let (held, withheld): (Vec<_>, Vec<_>) = library
                .streams(&scope)
                .map_err(|error| error.to_string())?
                .into_iter()
                .partition(|(stream, _)| scopes::serves(directory, machine, &kept, stream));
            let mut streams = Vec::with_capacity(held.len());
            let remade = library.remade_of(&scope).map_err(|error| error.to_string())?;
            for (stream, next) in held {
                let epoch = library
                    .last_epoch(&scope, &stream)
                    .map_err(|error| error.to_string())?
                    .map_or(0, |(epoch, _)| epoch);
                let remade = remade.get(&stream).copied().unwrap_or(0);
                streams.push(wire::StreamAt { stream, next, epoch, remade });
            }
            let withheld = withheld.into_iter().map(|(stream, _)| stream).collect();
            Ok(Reply::Streams { streams, withheld })
        }
        Request::Epoch { scope, stream, next, head } => {
            let kept = held(assets, directory, machine, &scope, &stream)?;
            let library = scopes::library(assets, &kept)?;
            // Only the device that orders the stream now opens its next epoch
            // itself; another takes it over by a handover the hub decides.
            let last = library.last_epoch(&scope, &stream).map_err(|error| error.to_string())?;
            if last.is_none_or(|(_, device)| &device != key.as_bytes()) {
                return Err("only the device that orders the stream opens its next epoch".into());
            }
            // An epoch only to send again, as they were, records refused there
            // twice is opened once in a while, not each time it is asked
            // for: every epoch lengthens the stream's succession for good.
            let repeats = if assets.renewals.every() {
                None
            } else {
                library.refused_again(&scope, &stream, next, key.as_bytes()).map_err(|error| error.to_string())?
            };
            if let Some(why) = &repeats
                && !assets.renewals.may(&scope, &stream)
            {
                counter_of("hub.succession", "renewals_refused").add(1);
                return Err(format!(
                    "{stream} of {scope}: the records the hub refused at {next} ({why}) came again as they were and \
                     were refused again; no new epoch opens there for now"
                ));
            }
            let successor = Successor { device: *key.as_bytes(), key: *key.as_bytes(), kind: EpochKind::Source };
            let cutoff = Cutoff { next, head: array(&head, "a chain value")? };
            // From the epoch it was judged the orderer of, none later (AG05).
            let seen = last.map(|(epoch, _)| epoch);
            let (signed, _) = library
                .handover_from(&scope, &stream, successor, cutoff, seen, kinds(), assets.signer())
                .map_err(|error| error.to_string())?;
            // Counted once opened: an asking that opened none takes no turn.
            if repeats.is_some() {
                assets.renewals.gave(&scope, &stream);
            }
            assets.changed(kept.owner.clone(), &scope);
            // In the hub's chain and outside its directory before the device
            // hears of it (design §6.1, §17).
            let epoch = fastctx_content::v2::EpochFact::decode(&signed.fact)?.epoch;
            assets
                .opened_epoch(&kept.owner, &scope, &stream, epoch, &signed.fact)
                .map_err(|error| error.to_string())?;
            // The word given is bound to the head the epoch went into.
            let word = assets.signer().sign(&signed.fact);
            Ok(Reply::Epoch { descriptor: wire::Fact { fact: signed.fact.into(), word: word.into() } })
        }
        Request::Takeover { scope, stream, release, adopt } => {
            // A stream the hub orders is handed to no device (AR05, L17).
            if fastctx_content::v2::hub_orders(&stream) {
                return Err("the hub orders that stream itself".into());
            }
            let kept = held(assets, directory, machine, &scope, &stream)?;
            let library = scopes::library(assets, &kept)?;
            let device = *key.as_bytes();
            let signer = assets.signer();
            let word_of = |signed: &fastctx_content::v2::Signed| wire::Fact {
                fact: signed.fact.clone().into(),
                word: signer.sign(&signed.fact).into(),
            };
            // Ordering it already: the epoch it orders in is the answer.
            let last = library.last_epoch(&scope, &stream).map_err(|error| error.to_string())?;
            if last.is_some_and(|(_, orderer)| orderer == device) {
                let (epochs, _) = library.succession(&scope, &stream).map_err(|error| error.to_string())?;
                let current = epochs.into_iter().last().ok_or("the stream's epochs are not here")?;
                assets
                    .witness_facts(&kept.owner, &scope, &stream, std::slice::from_ref(&current), &[])
                    .map_err(|error| error.to_string())?;
                return Ok(Reply::Epoch { descriptor: word_of(&current) });
            }
            // Only the device that orders it lets it go, to the machine its
            // release names; or the account that opened the scope gives it
            // to a machine of its own, logged in here (design §28.10).
            // Holding the stream is not enough.
            let me = directory.canonical(machine).to_string();
            let released = match (release, adopt) {
                (Some(given), _) => Some((
                    fastctx_content::v2::Release {
                        hub: assets.id.clone(),
                        scope: scope.clone(),
                        stream: stream.clone(),
                        epoch: given.epoch,
                        to: given.to.clone(),
                        to_key: array(&given.to_key, "a device key")?,
                        next: given.next,
                        head: array(&given.head, "a chain value")?,
                    },
                    given.signature.0,
                )),
                (None, true) => {
                    if !opened_here(directory, machine, &kept) {
                        return Err(format!(
                            "{scope} was opened by no account logged in on {me}: it is not this machine's to adopt"
                        ));
                    }
                    // What a machine orders of a conversation stays on that
                    // machine (`Request::Begin`): the hub holds too little
                    // of it to say where another would go on from, and one
                    // handed it where the hub's part ends would order on
                    // from a place the copies are past.
                    if last.is_some() && assets.sync_version() >= wire::DIRECT && wire::of_conversation(&scope) {
                        return Err(format!(
                            "{stream} of {scope} is kept by the machine that orders it: the hub does not hold where another would go on from"
                        ));
                    }
                    // Nothing of it ordered anywhere yet: the account that
                    // opened it begins it on its own machine (§29, 2.3, NN14).
                    if last.is_none() {
                        let successor = Successor { device, key: device, kind: EpochKind::Source };
                        let signed = library
                            .open_epoch(&scope, &stream, successor, assets.signer())
                            .map_err(|error| error.to_string())?;
                        assets.changed(kept.owner.clone(), &scope);
                        let epoch = fastctx_content::v2::EpochFact::decode(&signed.fact)?.epoch;
                        assets
                            .opened_epoch(&kept.owner, &scope, &stream, epoch, &signed.fact)
                            .map_err(|error| error.to_string())?;
                        return Ok(Reply::Epoch { descriptor: word_of(&signed) });
                    }
                    None
                }
                (None, false) => {
                    return Err(format!(
                        "{stream} of {scope} is ordered by another device: taking it over needs that device's release, or the account that opened it adopting it here"
                    ));
                }
            };
            let verify = |key: &[u8; 32], statement: &[u8], signature: &[u8]| {
                let Ok(signature) = <[u8; 64]>::try_from(signature) else { return false };
                fastctx_net::sign::PublicKey::from_bytes(*key)
                    .verify(
                        fastctx_net::sign::Domain::AssetRelease,
                        statement,
                        &fastctx_net::sign::Signature::from_bytes(signature),
                    )
                    .is_ok()
            };
            let authority = match &released {
                Some((release, signature)) => {
                    fastctx_content::v2::Authority::Release { release, signature, verify: &verify }
                }
                None => fastctx_content::v2::Authority::Adopt { from: last.map_or(0, |(epoch, _)| epoch) },
            };
            let successor = Successor { device, key: device, kind: EpochKind::Source };
            match library
                .move_stream(&scope, &stream, &me, successor, authority, kinds(), assets.signer())
                .map_err(|error| error.to_string())?
            {
                fastctx_content::v2::Moved::Handed { descriptor, .. } => {
                    assets.changed(kept.owner.clone(), &scope);
                    let epoch = fastctx_content::v2::EpochFact::decode(&descriptor.fact)?.epoch;
                    assets
                        .opened_epoch(&kept.owner, &scope, &stream, epoch, &descriptor.fact)
                        .map_err(|error| error.to_string())?;
                    Ok(Reply::Epoch { descriptor: word_of(&descriptor) })
                }
                fastctx_content::v2::Moved::Superseded { epochs } => {
                    // Outside the hub's directory before the device hears of
                    // them, as every other answer's (AP05).
                    assets
                        .witness_facts(&kept.owner, &scope, &stream, &epochs, &[])
                        .map_err(|error| error.to_string())?;
                    Ok(Reply::HandedOn { epochs: epochs.iter().map(word_of).collect() })
                }
            }
        }
        Request::Window { scope, stream } => {
            let kept = held(assets, directory, machine, &scope, &stream)?;
            let library = scopes::library(assets, &kept)?;
            let window = library
                .window(&scope, &stream, fastctx_content::v2::WINDOW_ITEMS, fastctx_content::v2::WINDOW_BYTES)
                .map_err(|error| error.to_string())?
                .ok_or_else(|| format!("{stream} of {scope} is not on the hub"))?;
            // In the hub's history outside its directory before it is given:
            // a library put back to before it is found out (II08).
            assets.checkpoint_now(&kept.owner, &scope).map_err(|error| error.to_string())?;
            // The hub's word on the whole of it, as of its head.
            let word = assets.signer().sign(&window.statement());
            Ok(Reply::Window {
                generation: window.generation,
                next: window.next,
                head: window.head.to_vec().into(),
                bytes: window.bytes,
                remade: window.remade,
                low: window.low.map(|(place, item)| (place.into(), item.into())),
                entries: window.entries.into_iter().map(wire_entry).collect(),
                word: word.into(),
            })
        }
        Request::Older { scope, stream, before, limit } => {
            let kept = held(assets, directory, machine, &scope, &stream)?;
            let library = scopes::library(assets, &kept)?;
            let before = before.map(|(place, item)| (place.0, item.0));
            let older = library
                .older(&scope, &stream, before, limit as usize)
                .map_err(|error| error.to_string())?
                .ok_or_else(|| format!("{stream} of {scope} is not on the hub"))?;
            Ok(Reply::Older {
                through: older.through,
                entries: older.entries.into_iter().map(wire_entry).collect(),
                more: older.more,
                remade: older.remade,
            })
        }
        Request::Succession { scope, stream, same, marks } => {
            let kept = held(assets, directory, machine, &scope, &stream)?;
            // Only one that asks for marks is told in a word that its facts
            // stand, and only of a mark it gives.
            let marks = marks == Some(true);
            let same = same.filter(|_| marks);
            let library = scopes::library(assets, &kept)?;
            // Given whole where an answer longer than `most` cannot go, it is
            // refused as it would be once made, before any fact is read,
            // witnessed or signed: one that gives no mark is given it whole.
            if same.is_none()
                && let Some(most) = most
            {
                let extent = library.succession_extent(&scope, &stream).map_err(|error| error.to_string())?;
                too_long(super::whole_bytes::whole_bytes(&extent), most)?;
            }
            // Given whole, it waits its device's turn first: one that gives
            // no mark, before anything is read (`pace`).
            if same.is_none() && whole == Whole::Waits {
                return Err(super::pace::WHOLE.into());
            }
            let signer = assets.signer();
            let fact = |signed: fastctx_content::v2::Signed| {
                let word = signer.sign(&signed.fact);
                wire::Fact { fact: signed.fact.into(), word: word.into() }
            };
            // Each fact is in the hub's chain and outside its directory
            // before it is handed out, and given with a word bound to that
            // head. One that asks for no marks is answered as ever.
            if !marks {
                let (epochs, gaps) = library.succession(&scope, &stream).map_err(|error| error.to_string())?;
                assets
                    .witness_facts(&kept.owner, &scope, &stream, &epochs, &gaps)
                    .map_err(|error| error.to_string())?;
                return Ok(Reply::Succession {
                    epochs: epochs.into_iter().map(fact).collect(),
                    gaps: gaps.into_iter().map(fact).collect(),
                    mark: None,
                    unchanged: None,
                });
            }
            // The facts and their mark come of one reading: the mark given
            // is of exactly what is given.
            let fastctx_content::v2::MarkedSuccession { epochs, gaps, mark } = library
                .succession_marked(kept.owner.key().as_bytes(), &scope, &stream)
                .map_err(|error| error.to_string())?;
            let unchanged = same.is_some_and(|same| same.0 == mark);
            // Given whole instead, longer than `most`: refused before its
            // facts are witnessed or signed.
            if !unchanged && let Some(most) = most {
                too_long(super::whole_bytes::whole_bytes(&super::whole_bytes::extent_of(&epochs, &gaps)), most)?;
            }
            assets.witness_facts(&kept.owner, &scope, &stream, &epochs, &gaps).map_err(|error| error.to_string())?;
            // The asker took these very facts whole before: it is told so,
            // in a word bound to the head as every fact's is, and takes
            // again what it kept of them.
            if unchanged {
                let statement = fastctx_content::v2::same_statement(&mark);
                let word = signer.sign(&statement);
                return Ok(Reply::Succession {
                    epochs: Vec::new(),
                    gaps: Vec::new(),
                    mark: None,
                    unchanged: Some(wire::Fact { fact: statement.into(), word: word.into() }),
                });
            }
            if whole == Whole::Waits {
                return Err(super::pace::WHOLE.into());
            }
            Ok(Reply::Succession {
                epochs: epochs.into_iter().map(fact).collect(),
                gaps: gaps.into_iter().map(fact).collect(),
                mark: Some(mark.to_vec().into()),
                unchanged: None,
            })
        }
        Request::Begin { scope, stream } => {
            if fastctx_content::v2::hub_orders(&stream) {
                return Err("the hub orders that stream itself".into());
            }
            if !wire::of_conversation(&scope) {
                return Err(format!("{scope} is no conversation's: what is ordered in it comes to the hub"));
            }
            let kept = held(assets, directory, machine, &scope, &stream)?;
            let library = scopes::library(assets, &kept)?;
            let device = *key.as_bytes();
            let signer = assets.signer();
            let word_of = |signed: &fastctx_content::v2::Signed| wire::Fact {
                fact: signed.fact.clone().into(),
                word: signer.sign(&signed.fact).into(),
            };
            match library.last_epoch(&scope, &stream).map_err(|error| error.to_string())? {
                // Begun already by this device: the epoch it orders in is the
                // answer, however often it asks.
                Some((_, orderer)) if orderer == device => {
                    let (epochs, _) = library.succession(&scope, &stream).map_err(|error| error.to_string())?;
                    let current = epochs.into_iter().last().ok_or("the stream's epochs are not here")?;
                    assets
                        .witness_facts(&kept.owner, &scope, &stream, std::slice::from_ref(&current), &[])
                        .map_err(|error| error.to_string())?;
                    Ok(Reply::Epoch { descriptor: word_of(&current) })
                }
                Some(_) => Err(format!("{stream} of {scope} is ordered by another device")),
                // The device a first frame of it would be taken from, and no
                // other, begins it without one (AQ07).
                None => {
                    first_epoch_gate(assets, directory, &kept, &scope, &stream, &device)?;
                    let successor = Successor { device, key: device, kind: EpochKind::Source };
                    let signed = library
                        .open_epoch(&scope, &stream, successor, assets.signer())
                        .map_err(|error| error.to_string())?;
                    assets.changed(kept.owner.clone(), &scope);
                    let epoch = fastctx_content::v2::EpochFact::decode(&signed.fact)?.epoch;
                    assets
                        .opened_epoch(&kept.owner, &scope, &stream, epoch, &signed.fact)
                        .map_err(|error| error.to_string())?;
                    Ok(Reply::Epoch { descriptor: word_of(&signed) })
                }
            }
        }
        Request::Stirred { scope, stream, next, epoch } => {
            let kept = held(assets, directory, machine, &scope, &stream)?;
            let library = scopes::library(assets, &kept)?;
            // Only the device that orders the stream says where it stands, in
            // the very epoch signed here last where it says which: written in
            // there under another, it is begun again.
            let last = library.last_epoch_bounds(&scope, &stream).map_err(|error| error.to_string())?;
            let Some(last) = last.filter(|last| &last.key == key.as_bytes()) else {
                return Err("only the device that orders the stream says it moved".into());
            };
            if let Some(said) = epoch
                && (said.epoch != last.epoch || said.start != last.start || said.follows.0 != last.follows)
            {
                return Err(format!(
                    "the stream is written in epoch {} from {} there, by another chain or epoch than the hub's last, epoch {} from {}",
                    said.epoch, said.start, last.epoch, last.start
                ));
            }
            // A machine says again where all it keeps stands as it starts:
            // those that hold the scope are told only of what moved on.
            if assets.stirred(&scope, &stream, next) {
                assets.moved(&kept.owner, &scope, &stream, next, machine);
            }
            Ok(Reply::Noted)
        }
        Request::Vouch { scope, stream, epoch, hashes, read_ago, anew } => {
            // Through the hub, a conversation's streams are the hub's to keep.
            if assets.sync_version() < wire::VOUCH {
                return Err("conversations come through this hub: nothing is vouched for".into());
            }
            if !wire::of_conversation(&scope) || fastctx_content::v2::hub_orders(&stream) {
                return Err("only a conversation's stream a machine orders is vouched for".into());
            }
            if hashes.len() > wire::VOUCHED_A_TIME {
                return Err(format!("at most {} objects are vouched for at a time", wire::VOUCHED_A_TIME));
            }
            let hashes: Vec<[u8; 32]> = hashes
                .iter()
                .map(|hash| {
                    <[u8; 32]>::try_from(hash.0.as_slice()).map_err(|_| "an object's hash is 32 bytes".to_string())
                })
                .collect::<Result<_, _>>()?;
            let kept = held(assets, directory, machine, &scope, &stream)?;
            let library = scopes::library(assets, &kept)?;
            // Only the device ordering the stream, in its epoch now, vouches
            // for what its frames refer to: judged as it is kept.
            let kept = library
                .vouch(&scope, &stream, epoch, key.as_bytes(), &hashes, read_ago, anew)
                .map_err(|error| error.to_string())?;
            let Some(kept) = kept else {
                return Err("only the device ordering the stream, in its epoch now, vouches for its objects".into());
            };
            Ok(Reply::Vouched { kept: kept as u32 })
        }
        Request::Permits { scopes } => {
            if scopes.len() > fastctx_types::asset_peers::SCOPES {
                return Err(format!(
                    "the hub's word is asked for {} scopes at a time at most",
                    fastctx_types::asset_peers::SCOPES
                ));
            }
            // Held as a frame of its timeline is given: every stream a machine
            // orders of a conversation is of that stream's class.
            let timeline = <fastctx_content::v2::Timeline as fastctx_content::v2::Kind>::STREAM;
            let granted: Vec<String> = scopes
                .into_iter()
                .filter(|scope| {
                    wire::of_conversation(scope)
                        && !assets.was_deleted(scope)
                        && held(assets, directory, machine, scope, timeline).is_ok()
                })
                .collect();
            let until = jiff::Timestamp::now()
                .as_millisecond()
                .saturating_add(i64::try_from(PERMIT_FOR.as_millis()).unwrap_or(i64::MAX));
            let word = assets.signer().sign(&wire::permit_statement(key.as_bytes(), until, &granted));
            Ok(Reply::Permits { until, granted, word: word.into() })
        }
    }
}

/// An item of a hub's index as it goes on the wire.
fn wire_entry(entry: fastctx_content::v2::Entry) -> wire::Entry {
    wire::Entry {
        item: entry.item.into(),
        order: entry.order.into(),
        revision: entry.revision,
        kind: entry.kind,
        schema: entry.schema,
        body: entry.body.into(),
        objects: entry.objects.into_iter().map(|object| (object.hash.to_vec().into(), object.size)).collect(),
    }
}

/// Opens a session (design §7.1, §17 item 4): the chain head the device
/// last saw, and every receipt it reports, checked against the hub's own
/// history. One the hub's word stands behind that the hub's history no
/// longer holds means the hub was put back: every asset is sealed from
/// then on. Receipts a checkpoint covers are answered with its word.
#[allow(clippy::too_many_arguments)]
fn open(
    assets: &Assets,
    directory: &Indexed<'_>,
    machine: &MachineName,
    key: &PublicKey,
    version: u32,
    seen: Option<wire::Seen>,
    reported: Vec<wire::Reported>,
    pinned: Option<Bytes>,
    lineage: Vec<wire::Rotation>,
) -> Result<Reply, String> {
    if !(wire::OLDEST..=wire::VERSION).contains(&version) {
        return Err(format!("asset sync {version} is not one this hub speaks ({} to {})", wire::OLDEST, wire::VERSION));
    }
    assets.speaks(key).map_err(|error| error.to_string())?;
    // What it may ask in this session goes by the version it opened it in:
    // a challenge from the second on (§28.45).
    assets.objects.proving.opened(key.as_bytes(), version);
    if let Some(why) = keyring_behind(assets, machine, seen.as_ref(), pinned.as_ref(), &lineage)? {
        assets.seal(&why);
        return Ok(assets.sealed_reply(why));
    }
    let public = assets.public();
    let (seq, head) = assets.witness.current();
    // What is of a history put aside when the hub recovered is handled:
    // the machine is told so, not taken for a new rollback.
    let mut closed = false;
    if let Some(seen) = seen {
        let seen_head = array(&seen.head, "a chain head")?;
        // Only a head the hub's own word carried counts, under any key of
        // its keyring.
        if assets.keys().heard(&seen.statement.0, &seen.word.0) == Some((seen.seq, seen_head)) {
            let kept =
                assets.control.read_now(move |c| chain::head_at(c, seen.seq)).map_err(|error| error.to_string())?;
            if kept != Some(seen_head) {
                if assets.closed_head(seen.seq, &seen_head).map_err(|error| error.to_string())? {
                    closed = true;
                } else {
                    let why = format!("{machine} saw the hub's history at {} that the hub does not hold", seen.seq);
                    assets.seal(&why);
                    return Ok(assets.sealed_reply(why));
                }
            }
        }
    }
    let mut checkpointed = Vec::new();
    for receipt in reported {
        let Some(scope) = scopes::scope(assets, &receipt.scope)? else { continue };
        if !scopes::readable(directory, machine, &scope) {
            continue;
        }
        let (statement, wanted, word) = receipt_head(&receipt)?;
        if assets.keys().heard(&statement, &word).is_none() {
            continue;
        }
        // A receipt of a library still coming from where the hub was is
        // looked at when the machine opens again after it came: it does not
        // keep the machine's other scopes waiting.
        if assets.owners.is_coming(&scope.owner) {
            continue;
        }
        let library = scopes::library(assets, &scope)?;
        if !library.holds(&wanted).map_err(|error| error.to_string())? {
            if assets.closed_receipt(&wanted).map_err(|error| error.to_string())? {
                closed = true;
                continue;
            }
            let why = format!(
                "{machine} holds the hub's receipt of {} that the hub's history no longer holds",
                receipt.scope
            );
            assets.seal(&why);
            return Ok(assets.sealed_reply(why));
        }
        if let Some(checkpoint) = covering(assets, &scope, &wanted)? {
            checkpointed.push(checkpoint);
        }
    }
    let rotations = assets
        .keys()
        .rotations()
        .iter()
        .map(|rotation| wire::Rotation {
            old: rotation.old.into(),
            new: rotation.new.into(),
            word: rotation.signature.clone().into(),
        })
        .collect();
    Ok(Reply::Ready {
        key: public.as_bytes().to_vec().into(),
        clock: jiff::Timestamp::now().as_millisecond(),
        seq,
        head: head.into(),
        checkpointed,
        rotations,
        closed,
    })
}

/// The hub's word that a checkpoint covers `head` of `scope`, if one does:
/// only one the witness outside its directory holds already (design §17).
fn covering(assets: &Assets, scope: &Scope, head: &Head) -> Result<Option<wire::Checkpoint>, String> {
    let (owner, key, change, parked) = (scope.owner.key(), head.scope.clone(), head.change as i64, head.parked as i64);
    let witnessed = assets.witness.current().0 as i64;
    let found: Option<(i64, i64, i64)> = assets
        .control
        .read_now(move |c| {
            Ok(c.prepare_cached(
                "SELECT seq, change, parked FROM hub_checkpoints WHERE owner = ?1 AND scope = ?2 AND change >= ?3 AND parked >= ?4
                 AND seq <= ?5",
            )?
            .query_row(params![owner, key, change, parked, witnessed], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .optional()?)
        })
        .map_err(|error| error.to_string())?;
    let Some((seq, change, parked)) = found else { return Ok(None) };
    let at = seq as u64;
    let Some(chain_head) =
        assets.control.read_now(move |c| chain::head_at(c, at)).map_err(|error| error.to_string())?
    else {
        return Ok(None);
    };
    let statement = wire::checkpoint_statement(&head.scope, change as u64, parked as u64, at, &chain_head);
    Ok(Some(wire::Checkpoint {
        scope: head.scope.clone(),
        change: change as u64,
        parked: parked as u64,
        seq: at,
        head: chain_head.into(),
        word: assets.signer().sign(&statement).into(),
    }))
}

/// Frames of one stream of `scope`, taken in their order with one disk
/// synchronization (`Request::TakeMany`, §18 E2): each gated as `Take` gates
/// one, none staged apart and none naming objects proved. The answers stop
/// at the first frame not applied or parked; one that wants objects or
/// proof is answered as `Take` answers it, and the device sends it alone.
fn take_many(
    assets: &Assets,
    directory: &Indexed<'_>,
    machine: &MachineName,
    key: &PublicKey,
    scope: String,
    frames: Vec<wire::Frame>,
    room: Room,
) -> Result<Reply, String> {
    let device_key = *key.as_bytes();
    if assets.objects.proving.version(&device_key).is_none_or(|version| version < wire::MANY) {
        return Err(format!("frames come several at a time with asset sync {}: send them one at a time", wire::MANY));
    }
    // A line carries each frame whole, however long its body may be.
    let (most, most_bytes, longest) = match room {
        Room::Control => (wire::FRAMES_A_TAKE, wire::MANY_BYTES, wire::INLINE_FRAME_BYTES),
        Room::Line => (
            fastctx_types::asset_lines::FRAMES,
            fastctx_types::asset_lines::FRAME_BYTES,
            wire::APART_FRAME_BYTES as usize,
        ),
    };
    if frames.is_empty() || frames.len() > most {
        return Err(format!("a take of several frames carries 1 to {most} of them"));
    }
    if frames.iter().map(|frame| frame.body.0.len()).sum::<usize>() > most_bytes {
        return Err(format!("a take of several frames carries at most {most_bytes} bytes of bodies"));
    }
    let kept = gated(assets, directory, machine, &scope)?;
    let mut stream: Option<String> = None;
    let mut referred: Vec<Vec<[u8; 32]>> = Vec::with_capacity(frames.len());
    let mut raws = Vec::with_capacity(frames.len());
    for frame in frames {
        // As `Take` gates each (AS02, AS07, AQ07, AS01). One that does not
        // pass ends the take before it: those before it are taken, and the
        // device, sending it alone, hears why.
        let gate = || -> Result<Header, String> {
            if frame.body.0.len() > longest || frame.apart != 0 {
                return Err(format!("a frame body over {longest} bytes does not come here"));
            }
            let header = Header::decode(&frame.header.0).map_err(|error| format!("a frame's header: {error}"))?;
            if fastctx_content::v2::hub_orders(&header.stream) {
                return Err("the hub orders that stream itself".into());
            }
            if header.key != header.device {
                return Err("a frame is signed by the device it names".into());
            }
            if stream.as_ref().is_some_and(|stream| *stream != header.stream) {
                return Err("the frames of one take are of one stream".into());
            }
            first_epoch_gate(assets, directory, &kept, &scope, &header.stream, &header.device)?;
            Ok(header)
        };
        let header = match gate() {
            Ok(header) => header,
            Err(why) if raws.is_empty() => return Err(why),
            Err(_) => break,
        };
        referred.push(
            fastctx_content::v2::open(&header, &frame.body.0)
                .map(|records| {
                    records
                        .iter()
                        .flat_map(|record| match &record.record.state {
                            fastctx_content::State::Is { objects, .. } => {
                                objects.iter().map(|object| object.hash).collect()
                            }
                            fastctx_content::State::Gone => Vec::new(),
                        })
                        .collect()
                })
                .unwrap_or_default(),
        );
        stream = Some(header.stream);
        raws.push(RawFrame {
            header: frame.header.0,
            signature: frame.signature.0,
            body: frame.body.0,
            objects: Vec::new(),
        });
    }
    let stream = stream.expect("a frame or more");
    let library = scopes::library(assets, &kept)?;
    let period = library.holding(&scope).map_err(|error| error.to_string())?.ok_or("the scope is not held here")?;
    let proven = |hash: &[u8; 32]| assets.objects.proven(&device_key, hash);
    let readable = |object: &ObjectRef| {
        library
            .streams_reading(&scope, &object.hash)
            .is_ok_and(|streams| streams.iter().any(|stream| scopes::holds(directory, machine, &kept, stream)))
    };
    let taking = Taking { period, readable: &readable, proven: &proven };
    let words = library
        .take_many(&scope, raws, &DeviceKeys, &taking, kinds(), assets.signer())
        .map_err(|error| error.to_string())?;
    fastctx_platform::lab::die_at("take", &scope);
    for (word, referred) in words.iter().zip(&referred) {
        match word {
            // Asked to prove what it refers to, the device may answer a
            // challenge for each instead of sending it again (§28.45).
            Received::Prove(objects) => {
                let asked: Vec<([u8; 32], u64)> = objects.iter().map(|object| (object.hash, object.size)).collect();
                assets.objects.proving.asked(&device_key, &scope, &asked);
            }
            // Kept by the hub, a frame needs its proofs no more (AF04, AG02).
            Received::Applied { .. } | Received::Parked { .. } => assets.objects.forget_proofs(&device_key, referred),
            _ => {}
        }
    }
    if words
        .iter()
        .any(|word| matches!(word, Received::Applied { .. } | Received::Parked { .. } | Received::Rejected { .. }))
    {
        assets.changed(kept.owner.clone(), &scope);
        assets.receipted(&scope, machine);
    }
    if words.iter().any(|word| matches!(word, Received::Applied { .. })) {
        let next = library
            .streams(&scope)
            .map_err(|error| error.to_string())?
            .into_iter()
            .find(|(name, _)| *name == stream)
            .map_or(0, |(_, next)| next);
        assets.moved(&kept.owner, &scope, &stream, next, machine);
    }
    Ok(Reply::ReceivedMany { received: words.into_iter().map(received).collect() })
}

/// A challenge for `machine` to prove it holds `object`, which the hub asked
/// it lately to prove for a frame it sent, of a scope it still reads and the
/// hub still holds the object of (design §28.45). Asking keeps what it
/// proved lately and the bodies it staged, as sending an object does.
fn challenge(
    assets: &Assets,
    directory: &Indexed<'_>,
    machine: &MachineName,
    key: &PublicKey,
    object: &wire::ObjectRef,
) -> Result<Reply, String> {
    let device = *key.as_bytes();
    assets.objects.keep_alive(&device);
    let hash = object.hash.array().ok_or("an object's hash is 32 bytes")?;
    let scope = assets.objects.proving.asked_scope(&device, &hash, object.size)?;
    let kept = scopes::scope(assets, &scope)?.ok_or("the scope is gone")?;
    if !scopes::readable(directory, machine, &kept) {
        return Err(format!("none of this machine's accounts reads the scope {scope}"));
    }
    let library = scopes::library(assets, &kept)?;
    if library.size(&hash).map_err(|error| error.to_string())? != Some(object.size) {
        return Err("the hub does not hold that object now: send the frame again".into());
    }
    let (nonce, until) = assets.objects.proving.issue(&device, &hash, object.size, &scope)?;
    let left = until.saturating_duration_since(std::time::Instant::now());
    let until =
        jiff::Timestamp::now().as_millisecond().saturating_add(i64::try_from(left.as_millis()).unwrap_or(i64::MAX));
    Ok(Reply::Challenge { nonce: Bytes(nonce.to_vec()), until })
}

/// `machine`'s answer to a challenge, or its asking again how it stands; the
/// first time it is told proved, the proof is kept as a whole sending keeps
/// one (design §28.45).
fn proof(assets: &Assets, key: &PublicKey, nonce: &Bytes, answer: &Bytes) -> Result<Reply, String> {
    let device = *key.as_bytes();
    assets.objects.keep_alive(&device);
    let nonce = nonce.array().ok_or("a challenge's nonce is 32 bytes")?;
    // Asked with no answer while the device still reads its bytes: what it
    // proved and staged is kept, and how the challenge stands is told.
    if answer.0.is_empty() {
        return Ok(Reply::Proof { proof: assets.objects.proving.standing(&device, &nonce)? });
    }
    let answer = answer.array().ok_or("an answer to a challenge is 32 bytes")?;
    let library = |scope: &str| -> Result<fastctx_content::v2::Library, String> {
        let kept = scopes::scope(assets, scope)?.ok_or("the scope is gone")?;
        scopes::library(assets, &kept)
    };
    let (proof, proved) = assets.objects.proving.answer(&device, &nonce, &answer, library)?;
    if let Some((hash, size)) = proved {
        assets.objects.proved(&device, &ObjectRef { hash, size });
    }
    Ok(Reply::Proof { proof })
}

#[cfg(test)]
mod tests {
    use fastctx_content::v2::{
        ConversationAttachment, ConversationHistory, ConversationMeta, ConversationPlan, ConversationWords, JobFacts,
        JobOutput, Kind, Timeline,
    };

    /// A kind's number is its place in the registry, which only grows.
    #[test]
    fn kinds_are_numbered_as_registered() {
        let place = |id: &str| fastctx_sync::registry::REGISTRY.entries().iter().position(|kind| kind.id == id);
        assert_eq!(place("conversation.timeline"), Some(usize::from(Timeline::KIND)));
        assert_eq!(place("conversation.metadata"), Some(usize::from(ConversationMeta::KIND)));
        assert_eq!(place("conversation.words"), Some(usize::from(ConversationWords::KIND)));
        assert_eq!(place("conversation.attachment"), Some(usize::from(ConversationAttachment::KIND)));
        assert_eq!(place("job.facts"), Some(usize::from(JobFacts::KIND)));
        assert_eq!(place("job.output"), Some(usize::from(JobOutput::KIND)));
        assert_eq!(place("conversation.plan"), Some(usize::from(ConversationPlan::KIND)));
        assert_eq!(place("conversation.history"), Some(usize::from(ConversationHistory::KIND)));
        assert_eq!(place("conversation.files"), Some(usize::from(fastctx_content::v2::ConversationFileChange::KIND)));
        assert_eq!(place("account.skill-head"), Some(usize::from(fastctx_content::v2::AccountSkillHead::KIND)));
        assert_eq!(place("account.skill-file"), Some(usize::from(fastctx_content::v2::AccountSkillFile::KIND)));
    }
}
