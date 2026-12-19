//! Durable outcomes and retry reasons for work that can outlive its sender.
//! Only authoritative absence or an explicit permanent refusal ends a debt;
//! a missing connection or unreadable record never proves either.

use std::io;
use std::path::Path;
use std::time::Duration;

use fastctx_platform::{Permissions, ensure_private_dir, publish};
use fastctx_types::access::{Acting, HubId, Written};
use fastctx_types::ipc::{Failure, FailureCode};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::Node;

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Outcome {
    Delivered,
    Impossible,
    Superseded,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Finished {
    at: Timestamp,
    digest: String,
    outcome: Outcome,
    reason: String,
}

pub(crate) fn finished(path: &Path, bytes: &[u8]) -> io::Result<bool> {
    Ok(fastctx_install::renewal::read_json::<Finished>(&path.with_extension("done"))?
        .is_some_and(|done| done.digest == fastctx_hands::files::content_hash(bytes)))
}

/// The caller serializes changes to this pending record. Changed contents
/// remain pending, even when a previous version just completed remotely.
pub(crate) fn finish(node: &Node, path: &Path, bytes: &[u8], outcome: Outcome, reason: &str) -> io::Result<bool> {
    let done = Finished {
        at: Timestamp::now(),
        digest: fastctx_hands::files::content_hash(bytes),
        outcome,
        reason: reason.into(),
    };
    fastctx_install::renewal::write_json(&path.with_extension("done"), &done)?;
    match fastctx_platform::disk::read(path) {
        Ok(current) if current == bytes => fastctx_platform::disk::remove_file(path)?,
        Ok(_) => return Ok(false),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    if matches!(outcome, Outcome::Impossible) {
        node.log.line(format_args!("delivery ended for {}: {reason}", path.display()));
    }
    match fastctx_platform::disk::remove_file(path.with_extension("retry")) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    Ok(true)
}

/// Job completion metadata has incarnation-scoped identities, separate from
/// queue filenames, and its terminal receipt commits with debt removal.
pub(crate) fn finish_job(node: &Node, path: &Path, bytes: &[u8], outcome: Outcome, reason: &str) -> io::Result<bool> {
    let job = crate::job_metadata::Job::open(&path.with_extension("json"))?;
    let kind = path.extension().and_then(|s| s.to_str()).ok_or_else(|| io::Error::other("job debt kind missing"))?;
    for kind in [kind, "done", "retry"] {
        job.scalar(kind)?;
    }
    let done = Finished {
        at: Timestamp::now(),
        digest: fastctx_hands::files::content_hash(bytes),
        outcome,
        reason: reason.into(),
    };
    let (terminal, retry) = (job.family("done"), job.family("retry"));
    let expected = bytes.to_vec();
    let removed = job.change(kind, expected.len() + fastctx_types::json_size(&done)?, move |rows, family| {
        rows.put(&terminal, "value", &done)?;
        rows.expire(&terminal, "value", done.at + jiff::SignedDuration::from_hours(30 * 24))?;
        if rows.get_raw(family, "value")?.is_some_and(|current| current != expected) {
            return Ok(false);
        }
        rows.delete(family, "value")?;
        rows.delete(&retry, "value")?;
        Ok(true)
    })?;
    if removed && matches!(outcome, Outcome::Impossible) {
        node.log.line(format_args!("delivery ended for {}: {reason}", path.display()));
    }
    Ok(removed)
}
pub(crate) fn retry_job(node: &Node, path: &Path, reason: &str) -> io::Result<()> {
    let job = crate::job_metadata::Job::open(&path.with_extension("json"))?;
    if job.raw("retry")?.as_deref() != Some(reason.as_bytes()) {
        job.put_raw("retry", reason.as_bytes())?;
        node.log.line(format_args!("delivery pending for {}: {reason}", path.display()));
    }
    Ok(())
}

pub(crate) fn finished_record(path: &Path, bytes: &[u8]) -> io::Result<bool> {
    Ok(crate::records::items::get::<Finished>(&path.with_extension("done"))?
        .is_some_and(|done| done.digest == fastctx_hands::files::content_hash(bytes)))
}

/// Terminal disposition and conditional removal of an SQL queue item are atomic.
pub(crate) fn finish_record(
    node: &Node,
    path: &Path,
    bytes: &[u8],
    outcome: Outcome,
    reason: &str,
) -> io::Result<bool> {
    let done = Finished {
        at: Timestamp::now(),
        digest: fastctx_hands::files::content_hash(bytes),
        outcome,
        reason: reason.into(),
    };
    let expires = done.at + jiff::SignedDuration::from_hours(30 * 24);
    let (done, expected) = (serde_json::to_vec(&done)?, bytes.to_vec());
    let removed = crate::records::items::change(path, done.len() + expected.len(), move |rows, family, key| {
        let done_key = Path::new(key).with_extension("done").to_string_lossy().into_owned();
        rows.put_raw(family, &done_key, &done)?;
        rows.expire(family, &done_key, expires)?;
        if rows.get_raw(family, key)?.is_some_and(|current| current != expected) {
            return Ok(false);
        }
        rows.delete(family, key)?;
        let retry = Path::new(key).with_extension("retry").to_string_lossy().into_owned();
        rows.delete(family, &retry)?;
        Ok(true)
    })?;
    if removed && matches!(outcome, Outcome::Impossible) {
        node.log.line(format_args!("delivery ended for {}: {reason}", path.display()));
    }
    Ok(removed)
}
pub(crate) fn retry_record(node: &Node, path: &Path, reason: &str) -> io::Result<()> {
    let marker = path.with_extension("retry");
    let bytes = reason.as_bytes().to_vec();
    let changed = crate::records::items::change(&marker, bytes.len(), move |rows, family, key| {
        if rows.get_raw(family, key)?.as_ref() == Some(&bytes) {
            return Ok(false);
        }
        rows.put_raw(family, key, &bytes)?;
        Ok(true)
    })?;
    if changed {
        node.log.line(format_args!("delivery pending for {}: {reason}", path.display()));
    }
    Ok(())
}

/// Why each obligation whose retry reason could not be kept waits, said once.
static UNWRITABLE: std::sync::LazyLock<
    fastctx_platform::sync::Mutex<std::collections::HashMap<std::path::PathBuf, String>>,
> = std::sync::LazyLock::new(Default::default);

pub(crate) fn retry(node: &Node, path: &Path, reason: &str) -> io::Result<()> {
    let marker = path.with_extension("retry");
    let written = (|| -> io::Result<bool> {
        match fastctx_platform::disk::read_to_string(&marker) {
            Ok(previous) if previous == reason => return Ok(false),
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        ensure_private_dir(marker.parent().expect("retry directory"))?;
        publish(&marker, reason.as_bytes(), Permissions::Private)?;
        Ok(true)
    })();
    match written {
        Ok(false) => {}
        Ok(true) => {
            UNWRITABLE.lock().remove(path);
            node.log.line(format_args!("delivery pending for {}: {reason}", path.display()));
        }
        Err(error) => {
            let message = format!("{reason}; keeping its retry reason failed: {error}");
            let changed = UNWRITABLE.lock().insert(path.to_path_buf(), message.clone()).as_ref() != Some(&message);
            if changed {
                node.log.line(format_args!("delivery pending for {}: {message}", path.display()));
            }
        }
    }
    Ok(())
}

/// The obligation at `path` that waited (`retry`) went: why it waited goes
/// too, so a reason kept from before does not say it waits still.
pub(crate) fn settled(node: &Node, path: &Path) {
    UNWRITABLE.lock().remove(path);
    let marker = path.with_extension("retry");
    match fastctx_platform::disk::remove_file(&marker) {
        Ok(()) => node.log.line(format_args!("delivered what waited for {}", path.display())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => node.log.line(format_args!("removing {}: {error}", marker.display())),
    }
}

/// A local conversation receives the same durable failure fact once, even
/// if settling the failed obligation is retried after a restart.
pub(crate) fn tell_failure(
    node: &std::sync::Arc<Node>,
    owner: &fastctx_types::Address,
    path: &Path,
    job: Option<(&str, &crate::here::Elsewhere)>,
    text: String,
) -> io::Result<()> {
    if node.is_me(&owner.machine) && node.residents.knows(&owner.resident) {
        let id = crate::speech::fixed_id("delivery-failed", &[&path.to_string_lossy()]);
        // The source page may have been read before the normal result
        // arrived. Claim the exact row in the recipient's queue transaction.
        let claim =
            job.map(|(key, kept)| serde_json::to_vec(kept).map(|bytes| (key.to_string(), bytes))).transpose()?;
        let extra = claim.as_ref().map_or(0, |(key, bytes)| key.len() + bytes.len() + 128);
        crate::received::keep_if(
            node,
            &owner.resident,
            fastctx_types::residents::Delivery {
                id: id.clone(),
                at: Timestamp::now(),
                notice: fastctx_types::residents::Notice::World {
                    fact: fastctx_types::residents::WorldFact::DeliveryFailed {
                        id,
                        job: job.map(|(_, kept)| Box::new((kept.machine.name.clone(), kept.job.clone()))),
                    },
                    text,
                },
            },
            crate::speech::Owed::Nobody,
            extra,
            move |rows| match claim {
                Some((key, bytes)) => crate::here::records::retire(rows, &key, &bytes),
                None => Ok(true),
            },
        )?;
    }
    Ok(())
}

pub(crate) fn permanent(failure: &Failure) -> bool {
    use fastctx_types::authorization::DenialReason;
    matches!(failure.code, Some(FailureCode::Deleted | FailureCode::OutputNotRetained | FailureCode::SourceMissing))
        || failure.is_refused()
            && !matches!(failure.denial, Some(DenialReason::ViewUnavailable | DenialReason::Unknown))
}

/// Whether a hub's refusal, known by its words, says this machine can do
/// nothing more of an account's records: there is no account of the name, or
/// this machine may not act for it (`fastctx_net::authorization`).
pub(crate) fn out_of_reach(message: &str) -> bool {
    message.contains("there is no account ") || message.contains(" may not act for the account ")
}

pub(crate) fn hub_left(node: &Node, hub: &HubId) -> io::Result<bool> {
    let net = crate::world::hub_dir(&node.world, hub);
    match fastctx_net::link::state::read::<fastctx_net::link::state::Ended>(&net.join("ended.json")) {
        Ok(_) => return Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    if fastctx_platform::disk::exists(net.join("membership.json"))? {
        return Ok(false);
    }
    let prefix = format!("net-left-{hub}-");
    Ok(crate::retention::entries(node.world.path())?.iter().any(|path| {
        path.file_name().is_some_and(|name| name.to_string_lossy().starts_with(&prefix))
            && fastctx_platform::disk::is_file(path.join("membership.json"))
    }))
}

/// Absence is authoritative only in the current view of every usable route.
/// The reason describes this account's view, not a claim about the computer
/// having ceased to exist in anyone else's network.
pub(crate) fn impossible(node: &Node, acting: &Acting, destination: &Written) -> io::Result<Option<String>> {
    if node.is_here(destination) {
        return Ok(None);
    }
    unavailable(node, acting, destination, |view| view.member(&destination.name).is_some())
}

fn unavailable(
    node: &Node,
    acting: &Acting,
    destination: &Written,
    mut present: impl FnMut(&std::sync::Arc<fastctx_net::directory::View>) -> bool,
) -> io::Result<Option<String>> {
    let links = node.links();
    let mut authoritative = false;
    for link in links {
        if destination.hub.as_ref().is_some_and(|hub| *hub != link.hub_name())
            || matches!(acting,Acting::Accounts{accounts} if !accounts.iter().any(|account| &account.hub==link.hub()))
        {
            continue;
        }
        let view = match crate::authorization::current_view(&link) {
            Ok(view) => view,
            Err(_) => return Ok(None),
        };
        // Local logins come from the current directory. A missing cache at
        // startup cannot rule out this route through another network.
        if matches!(acting, Acting::Here) && view.me().is_none_or(|me| me.logins.is_empty()) {
            continue;
        }
        authoritative = true;
        if present(&view) {
            return Ok(None);
        }
    }
    if authoritative {
        return Ok(Some(format!("{} is no longer in this account's current network view", destination.name)));
    }
    if let Acting::Accounts { accounts } = acting
        && !accounts.is_empty()
        && accounts
            .iter()
            .map(|account| hub_left(node, &account.hub))
            .collect::<io::Result<Vec<_>>>()?
            .iter()
            .all(|left| *left)
    {
        return Ok(Some("every network this work belongs to has been left or removed".into()));
    }
    Ok(None)
}

/// Terminal markers expire independently of pending work and never keep an
/// archived conversation alive. Transport receipt retention is separate.
pub(crate) fn collect(node: &Node) -> io::Result<()> {
    let now = Timestamp::now().as_millisecond();
    loop {
        let count=node.database.write_now_at(fastctx_storage::Priority::Background,4096,move |db|Ok(db.execute("DELETE FROM conversation_records WHERE (conversation,position) IN (SELECT conversation,position FROM conversation_records r WHERE expires<=?1 AND NOT EXISTS(SELECT 1 FROM node_conversation_transfers t WHERE t.name=r.conversation AND t.rejected=0) ORDER BY expires LIMIT 64)",[now])?)).map_err(io::Error::other)?;
        if count == 0 {
            break;
        }
    }
    let age = Duration::from_secs(30 * 24 * 60 * 60);
    for book in
        ["on-stops", "run-stops", "job-deliveries", "received-controls", "received", "on-deliveries", "run-receipts"]
    {
        for directory in node.world.book_directories(book)? {
            for path in crate::retention::entries(&directory)? {
                let terminal =
                    matches!(path.extension().and_then(|ext| ext.to_str()), Some("done" | "taken" | "stopped"))
                        || book == "run-receipts";
                if terminal
                    && fastctx_platform::disk::metadata(&path)?
                        .modified()?
                        .elapsed()
                        .is_ok_and(|elapsed| elapsed >= age)
                {
                    fastctx_platform::disk::remove_file(path)?;
                }
            }
        }
    }
    for path in crate::retention::entries(&node.world.path().join("forget-outcomes"))? {
        if path.extension().is_some_and(|extension| extension == "done")
            && fastctx_platform::disk::metadata(&path)?.modified()?.elapsed().is_ok_and(|elapsed| elapsed >= age)
        {
            fastctx_platform::disk::remove_file(path)?;
        }
    }
    for kept in node.world.kept()? {
        for path in crate::retention::entries(&kept.directory.outbox())? {
            if matches!(path.extension().and_then(|extension| extension.to_str()), Some("done" | "attempt" | "retry"))
                && !fastctx_platform::disk::exists(path.with_extension("json"))?
                && fastctx_platform::disk::metadata(&path)?.modified()?.elapsed().is_ok_and(|elapsed| elapsed >= age)
            {
                fastctx_platform::disk::remove_file(path)?;
            }
        }
    }
    crate::control_posts::collect(node, age)?;
    crate::run_stops::collect(node, age)?;
    Ok(())
}

/// Authoritative removals settle remote-running records without waiting for
/// a result that can no longer arrive through any of their account's hubs.
pub(crate) fn start(node: &std::sync::Arc<Node>) {
    use crate::passes::Left;
    crate::passes::register(node, RETIRING, |node: std::sync::Arc<Node>| async move {
        let working = node.clone();
        let result = fastctx_platform::task::spawn_blocking(move || {
            retire_elsewhere(&working).inspect_err(|error| {
                let _ = retry(&working, &working.world.path().join("remote-obligations"), &error.to_string());
            })
        })
        .await;
        let pending = match result {
            Ok(result) => result.unwrap_or(true),
            Err(error) => {
                node.log.line(format_args!("retiring remote obligations: {error}"));
                true
            }
        };
        if pending { Left::Work } else { Left::Nothing }
    });
    // Ways change in bursts, as lines come and go: each pass reads every
    // conversation here, so it waits for them.
    crate::passes::follow(node, RETIRING.name, node.ways.subscribe(), WAYS_SETTLE);
}

/// Retiring what remote completions can no longer settle is a pass
/// (`crate::passes`) over every conversation here.
const RETIRING: crate::passes::Pass = crate::passes::Pass {
    name: "obligations/retire",
    within: Duration::from_secs(30 * 60),
    rests: None,
    apart: Duration::ZERO,
};

/// How long after the ways changed obligations are looked at again.
const WAYS_SETTLE: Duration = Duration::from_secs(5);

/// An old job belongs to its computer across renames. A different
/// computer registered under the same name cannot produce that result.
/// Reuse the set for this sweep only, and only for the exact current view.
#[derive(Default)]
struct Registrations(
    std::collections::HashMap<
        HubId,
        (std::sync::Arc<fastctx_net::directory::View>, std::collections::HashSet<fastctx_types::NoticeId>),
    >,
);

impl Registrations {
    fn absent(&mut self, node: &Node, acting: &Acting, job: &crate::here::Elsewhere) -> io::Result<Option<String>> {
        let Some(id) = &job.computer else {
            return impossible(node, acting, &job.machine);
        };
        unavailable(node, acting, &job.machine, |view| {
            if let Some((prior, ids)) = self.0.get(&view.hub)
                && std::sync::Arc::ptr_eq(prior, view)
            {
                return ids.contains(id);
            }
            let ids: std::collections::HashSet<_> =
                view.members.iter().map(|member| crate::letters::Identity::computer(&member.key)).collect();
            let found = ids.contains(id);
            self.0.insert(view.hub.clone(), (view.clone(), ids));
            found
        })
    }
}

fn retire_elsewhere(node: &std::sync::Arc<Node>) -> io::Result<bool> {
    let mut pending = false;
    let mut registrations = Registrations::default();
    for kept in node.world.kept()? {
        let fastctx_types::layout::Kind::Home(resident) = kept.kind else { continue };
        let Some((about, _)) = node.residents.about(&resident) else { continue };
        // One conversation that cannot be read now waits for the next sweep
        // without holding back the others.
        if let Err(error) =
            retire_conversation(node, &kept.directory, &resident, &about.acting, &mut registrations, &mut pending)
        {
            pending = true;
            if error.kind() != io::ErrorKind::WouldBlock {
                node.log.line(format_args!("remote completions for {resident} remain pending: {error}"));
            }
        }
    }
    Ok(pending)
}

fn retire_conversation(
    node: &std::sync::Arc<Node>,
    directory: &fastctx_types::layout::ConversationDir,
    resident: &fastctx_types::ResidentId,
    acting: &Acting,
    registrations: &mut Registrations,
    pending: &mut bool,
) -> io::Result<()> {
    let mut after = String::new();
    loop {
        let page = crate::here::remote_page(directory, &after)?;
        let Some(last) = page.last() else { return Ok(()) };
        after = last.0.clone();
        for (key, elsewhere) in page {
            let path = directory.elsewhere().join(&key);
            let result = (|| -> io::Result<bool> {
                let Some(reason) = registrations.absent(node, acting, &elsewhere)? else { return Ok(false) };
                let owner = fastctx_types::Address { machine: node.machine(), resident: resident.clone() };
                tell_failure(
                    node,
                    &owner,
                    &path,
                    Some((&key, &elsewhere)),
                    format!("The end of {} on {} cannot be delivered: {reason}.", elsewhere.job, elsewhere.machine),
                )?;
                Ok(true)
            })();
            match result {
                Ok(done) => *pending |= !done,
                Err(error) => {
                    *pending = true;
                    if crate::here::retry_remote(directory, &key, &error.to_string())? {
                        node.log.line(format_args!("remote completion for {resident} remains pending: {error}"));
                    }
                }
            }
        }
    }
}

pub(crate) fn control_impossible(node: &Node, acting: &Acting, destination: &Written) -> io::Result<Option<String>> {
    if let Some(reason) = impossible(node, acting, destination)? {
        return Ok(Some(reason));
    }
    if node.is_here(destination) {
        return Ok(None);
    }
    let Ok(links) = node.locate(destination) else { return Ok(None) };
    let mut refusals = Vec::new();
    for link in links {
        let view = match crate::authorization::current_view(&link) {
            Ok(view) => view,
            Err(_) => return Ok(None),
        };
        for account in node.accounts_on(&link, acting) {
            match view.authorize(
                &account,
                fastctx_net::authorization::Action::Call {
                    from: &view.me,
                    to: &destination.name,
                    purpose: fastctx_types::access::Purpose::Hands,
                },
            ) {
                Ok(_) => return Ok(None),
                Err(denial) if denial.reason == fastctx_types::authorization::DenialReason::ViewUnavailable => {
                    return Ok(None);
                }
                Err(denial) => refusals.push(denial.message),
            }
        }
    }
    Ok((!refusals.is_empty()).then(|| refusals.join("; ")))
}
