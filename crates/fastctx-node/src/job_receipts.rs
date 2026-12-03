//! One completion handover has two facts: the CLI consumed its end, and the
//! owning session received the enclosing answer. Only the second starts age.

use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};

use fastctx_hands::run::record;
use fastctx_types::access::{Acting, HubAccount, Written};
use fastctx_types::on::OnOrigin;

use fastctx_types::residents::{Delivery, Notice};
use fastctx_types::run::{CompletedJob, JobDelivery};
use fastctx_types::{Address, HubName, JobId, MachineName, NoticeId};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::Node;
mod forward;
pub(crate) use forward::changed;
mod graph;
pub(crate) mod storage;
use crate::records::items;
pub(crate) use forward::start;

#[derive(Serialize, Deserialize)]
struct Sending {
    owner: Address,
    machine: MachineName,
    acting: Acting,
    delivery: Option<JobDelivery>,
    #[serde(default)]
    consumption: Option<Delivery>,
    #[serde(default)]
    origin: Option<OnOrigin>,
    #[serde(default)]
    hub: Option<HubName>,
    #[serde(default)]
    through_exit: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    town: Option<fastctx_types::TownName>,
}

pub(crate) fn validate_legacy_sending(bytes: &[u8]) -> io::Result<()> {
    let sending: Sending = serde_json::from_slice(bytes)?;
    if sending.delivery.is_some() == sending.consumption.is_some() {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "job delivery must have exactly one phase"));
    }
    Ok(())
}

#[derive(Clone, Serialize, Deserialize)]
struct Child {
    completed: CompletedJob,
    destination: Written,
    acting: Acting,
    origin: Option<OnOrigin>,
    copied: bool,
    #[serde(default)]
    through_exit: bool,
}

pub(crate) struct OnCompletion<'a> {
    pub(crate) job: &'a JobId,
    pub(crate) consumed: &'a [NoticeId],
    pub(crate) through_exit: bool,
}

#[derive(Serialize, Deserialize)]
struct ExitReceipt {
    children: Vec<Child>,
    consumed: Vec<NoticeId>,
}

/// Durable before an inbox entry or the parent job can disappear. A remote
/// node receives the original host time, even after an offline interval.
pub(crate) fn confirmed(
    node: &Node,
    owner: Address,
    machine: MachineName,
    delivery: JobDelivery,
    acting: Option<&Acting>,
) -> io::Result<()> {
    let acting = match acting {
        Some(acting) => acting.clone(),
        None => crate::authorization::resident(node, &owner.resident).map_err(io::Error::other)?,
    };
    crate::run_receipts::confirmed(node, &owner, &machine, &delivery)?;
    let dispatched = crate::here::get_dispatched(node, &owner, &machine, &delivery.job, &delivery.output)?;
    let destination =
        dispatched.as_ref().map(|route| route.destination.clone()).unwrap_or_else(|| machine.clone().into());
    let route_owner = owner.clone();
    let route_town = dispatched.as_ref().and_then(|route| route.town.clone());
    if node.is_here(&destination) {
        received_here(node, &owner, &delivery, None, false, None, &mut HashSet::new())?;
    } else {
        let hub = destination.hub;
        enqueue(
            node,
            Sending {
                town: route_town,
                owner,
                machine,
                acting,
                delivery: Some(delivery),
                consumption: None,
                origin: None,
                hub,
                through_exit: false,
            },
        )?;
    }
    if let Some(route) = dispatched {
        crate::here::delete_dispatched(node, &route_owner, &route.key)?;
    }
    node.job_files.changed.notify_one();
    Ok(())
}

fn enqueue(node: &Node, sending: Sending) -> io::Result<()> {
    let request = sending.origin.as_ref().and_then(|origin| origin.request.as_ref()).map_or("", |id| id.as_str());
    let (job, output, phase) = match (&sending.delivery, &sending.consumption) {
        (Some(delivery), None) => (delivery.job.as_str(), delivery.output.as_str(), "delivered"),
        (None, Some(delivery)) => (delivery.id.as_str(), "", "consumed"),
        _ => return Err(io::Error::other("invalid completion receipt phase")),
    };
    let key = crate::speech::fixed_id(
        "job-delivery",
        &[
            sending.owner.machine.key(),
            sending.owner.resident.as_str(),
            sending.machine.key(),
            job,
            output,
            request,
            phase,
            if sending.through_exit { "exit" } else { "end" },
        ],
    );
    let directory = node.world.owner(&node.names(), &sending.owner).book("job-deliveries");
    // What goes to another machine waits for the disk before it goes, as
    // part of a confirmation that does not (`crate::server`'s `taken`).
    fastctx_storage::waited(|| queue(&directory.join(format!("{key}.json")), sending))?;
    forward::changed(node);
    Ok(())
}

fn queue(path: &Path, sending: Sending) -> io::Result<()> {
    let bytes = serde_json::to_vec(&sending)?.len();
    items::change(path, bytes, move |rows, family, key| {
        let prior = rows
            .get_raw(family, key)?
            .map(|bytes| {
                serde_json::from_slice::<Sending>(&bytes)
                    .map_err(|error| fastctx_storage::Error::new(error.to_string()))
            })
            .transpose()?;
        let next = if let Some(mut prior) = prior {
            if prior.owner != sending.owner
                || prior.machine != sending.machine
                || prior.origin != sending.origin
                || prior.through_exit != sending.through_exit
                || (prior.hub.is_some() && sending.hub.is_some() && prior.hub != sending.hub)
            {
                return Err(fastctx_storage::Error::new("job delivery queue identity changed"));
            }
            if prior.hub.is_none() {
                prior.hub.clone_from(&sending.hub);
            }
            match (&mut prior.delivery, &sending.delivery, &prior.consumption, &sending.consumption) {
                (Some(prior), Some(next), None, None) if prior.job == next.job && prior.output == next.output => {
                    prior.shown_whole |= next.shown_whole
                }
                (None, None, Some(prior), Some(next)) if prior.id == next.id && prior.notice == next.notice => {}
                _ => return Err(fastctx_storage::Error::new("job delivery queue identity changed")),
            }
            prior
        } else {
            sending
        };
        rows.put_raw(family, key, &crate::records::encode(&next)?)
    })
}

pub(crate) fn received(node: &Node, owner: &Address, delivery: &JobDelivery) -> io::Result<()> {
    received_from(node, owner, delivery, None, false, None)
}

pub(crate) fn received_from(
    node: &Node,
    owner: &Address,
    delivery: &JobDelivery,
    origin: Option<&OnOrigin>,
    through_exit: bool,
    account: Option<&HubAccount>,
) -> io::Result<()> {
    received_here(node, owner, delivery, origin, through_exit, account, &mut HashSet::new())
}

fn received_here(
    node: &Node,
    owner: &Address,
    delivery: &JobDelivery,
    origin: Option<&OnOrigin>,
    through_exit: bool,
    account: Option<&HubAccount>,
    seen: &mut HashSet<(PathBuf, bool)>,
) -> io::Result<()> {
    for path in graph::candidates(node, &delivery.job, origin, &owner.clone().into())? {
        let Some(_files) = node.job_files.hold(&path) else { continue };
        let job = match record::read(&path) {
            Ok(job) => job,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        if !matches_delivery(&job, owner, delivery, origin, account)? {
            continue;
        }
        let read = if through_exit { graph::Read::ConfirmExit } else { graph::Read::Confirm };
        let found = graph::with(node, &path, read, |graph| {
            received_in(node, graph, owner, delivery, origin, through_exit, account, seen)
        })?;
        if found {
            break;
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn received_in(
    node: &Node,
    graph: &graph::Graph,
    owner: &Address,
    delivery: &JobDelivery,
    origin: Option<&OnOrigin>,
    through_exit: bool,
    account: Option<&HubAccount>,
    seen: &mut HashSet<(PathBuf, bool)>,
) -> io::Result<bool> {
    for path in graph.paths(&delivery.job) {
        if let Some(origin) = origin
            && *path != node.world.job_record(&node.names(), origin.town.as_ref(), &owner.clone().into(), &delivery.job)
        {
            continue;
        }
        let job = match record::read(path) {
            Ok(job) => job,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        if !matches_delivery(&job, owner, delivery, origin, account)? {
            continue;
        }
        if !seen.insert((path.clone(), through_exit)) {
            return Ok(true);
        }
        if !through_exit && job.end.is_none() {
            return Err(io::Error::other("a running job cannot have a delivered end"));
        }
        if through_exit
            && (origin.is_none()
                || job.exit.is_none()
                || (job.output_drained.is_none() && job.output_ended_at.is_none()))
        {
            return Err(io::Error::other("the on shell has not delivered its complete output"));
        }
        let marker = path.with_extension("delivered");
        let first = if through_exit { None } else { crate::job_metadata::get::<JobDelivery>(&marker)? };
        let mut confirmed = first.clone().unwrap_or_else(|| delivery.clone());
        confirmed.output.clone_from(&job.output);
        confirmed.shown_whole |= delivery.shown_whole;
        let children = if job.output_lost.is_some() || job.stderr_lost.is_some() {
            node.log.line(format_args!("{} lost output; its answer cannot confirm its children's ends", job.id));
            None
        } else if through_exit {
            Some(
                storage::frozen(path)?
                    .ok_or_else(|| io::Error::other("the partial on end has no frozen child receipts"))?
                    .children,
            )
        } else {
            Some(storage::children(path)?)
        };
        if let Some(children) = children {
            for child in children {
                let receipt = JobDelivery {
                    job: child.completed.job,
                    output: child.completed.output,
                    at: confirmed.at,
                    shown_whole: child.copied,
                };
                if node.is_here(&child.destination) {
                    received_in(
                        node,
                        graph,
                        owner,
                        &receipt,
                        child.origin.as_ref(),
                        child.through_exit,
                        account,
                        seen,
                    )?;
                } else {
                    enqueue(
                        node,
                        Sending {
                            town: None,
                            owner: owner.clone(),
                            machine: child.destination.name,
                            acting: child.acting,
                            delivery: Some(receipt),
                            consumption: None,
                            origin: child.origin,
                            hub: child.destination.hub,
                            through_exit: child.through_exit,
                        },
                    )?;
                }
            }
        }
        if through_exit {
            return Ok(true);
        }
        if first.as_ref().is_some_and(|prior| prior.shown_whole != confirmed.shown_whole) {
            crate::job_metadata::put(&marker, &confirmed)?;
        } else {
            create(&marker, &confirmed)?;
        }
        crate::completion_debt::paid(path)?;
        // The files that tell of the delivery come after the records of it
        // are on the disk, however they were committed (`unwaited`).
        crate::job_metadata::settle(path)?;
        crate::jobs::retain_scratch(path, confirmed.at)?;
        if confirmed.shown_whole {
            node.job_files.due.lock().insert(path.clone());
        }
        let directory = path.parent().and_then(Path::parent).expect("job owner directory");
        keep_artifact_time(node, directory, confirmed.at)?;
        node.job_files.changed.notify_one();
        return Ok(true);
    }
    Ok(false)
}

fn bind(path: &Path, child: Child) -> io::Result<()> {
    storage::bind(path, child)
}
fn inherit_consumed(path: &Path, consumed: &[NoticeId]) -> io::Result<()> {
    storage::inherit(path, consumed)
}

/// The held records are the ends actually written before TAKEN. Another
/// resident's wait neither consumes the owner's notice nor starts its clock.
pub(crate) fn wait_taken(
    node: &Node,
    caller: Option<&Address>,
    parent: Option<&JobId>,
    jobs: &[CompletedJob],
) -> io::Result<()> {
    let Some(caller) = caller else { return Ok(()) };
    let parent = parent
        .map(|parent| {
            let path = crate::stop::find(&node.world, parent)?
                .ok_or_else(|| io::Error::other("the enclosing wait job disappeared"))?;
            let files = node.job_files.hold(&path).ok_or_else(crate::job_reader::gone)?;
            let record = record::read(&path)?;
            if record.owner != *caller {
                return Err(io::Error::other("wait does not belong to the enclosing job"));
            }
            let gate = node.job_files.gate(&path);
            Ok::<_, io::Error>((path, files, gate))
        })
        .transpose()?;
    let _parent = parent.as_ref().map(|(_, _, gate)| gate.lock());
    for completed in jobs {
        let path = crate::stop::find(&node.world, &completed.job)?
            .ok_or_else(|| io::Error::other("waited job disappeared"))?;
        let _files = node.job_files.hold(&path).ok_or_else(crate::job_reader::gone)?;
        let record = record::read(&path)?;
        if record.machine != completed.machine || record.output != completed.output || record.end.is_none() {
            return Err(io::Error::other("wait receipt does not match the ended job"));
        }
        if record.owner != *caller {
            continue;
        }
        if let Some((parent, _, _)) = &parent {
            bind(
                parent,
                Child {
                    completed: completed.clone(),
                    destination: (&completed.machine).into(),
                    acting: Acting::default(),
                    origin: None,
                    copied: false,
                    through_exit: false,
                },
            )?;
            let id = crate::inbox::job_notice_id(&record);
            let identity = crate::letters::Identity::local(node, id.as_str())?;
            let consumed: Vec<_> = std::iter::once(id).chain(identity.ids().cloned()).collect();
            inherit_consumed(parent, &consumed)?;
        } else {
            received_here(
                node,
                caller,
                &JobDelivery {
                    job: completed.job.clone(),
                    output: completed.output.clone(),
                    at: Timestamp::now(),
                    shown_whole: false,
                },
                None,
                false,
                None,
                &mut HashSet::new(),
            )?;
        }
    }
    Ok(())
}

/// Called only after the on CLI acknowledged a complete end. Its parent
/// will deliver this proof transitively when the final host receives it.
pub(crate) fn on_taken(
    node: &Node,
    parent: Option<&Path>,
    origin: &OnOrigin,
    destination: &Written,
    acting: &Acting,
    completion: OnCompletion<'_>,
) -> io::Result<()> {
    let child = Child {
        completed: CompletedJob {
            machine: destination.name.clone(),
            job: completion.job.clone(),
            output: String::new(),
        },
        destination: destination.clone(),
        acting: acting.clone(),
        origin: Some(origin.clone()),
        copied: !completion.through_exit,
        through_exit: completion.through_exit,
    };
    if let Some(parent) = parent {
        let _files = node.job_files.hold(parent).ok_or_else(crate::job_reader::gone)?;
        let gate = node.job_files.gate(parent);
        let _parent = gate.lock();
        if record::read(parent)?.owner != origin.resident {
            return Err(io::Error::other("the on belongs to another enclosing job"));
        }
        bind(parent, child)?;
        let mut consumed = completion.consumed.to_vec();
        if !completion.through_exit {
            let id = crate::inbox::end_id(&origin.resident, &destination.name, completion.job, origin.request.as_ref());
            let identity = crate::letters::Identity::at(node, destination, id.as_str())?;
            consumed.extend(identity.ids().cloned());
            consumed.push(id);
        }
        inherit_consumed(parent, &consumed)?;
    } else {
        let receipt = JobDelivery {
            job: completion.job.clone(),
            output: String::new(),
            at: Timestamp::now(),
            shown_whole: !completion.through_exit,
        };
        if node.is_here(destination) {
            received_here(
                node,
                &origin.resident,
                &receipt,
                Some(origin),
                completion.through_exit,
                None,
                &mut HashSet::new(),
            )?;
        } else {
            enqueue(
                node,
                Sending {
                    town: None,
                    owner: origin.resident.clone(),
                    machine: destination.name.clone(),
                    acting: acting.clone(),
                    delivery: Some(receipt),
                    consumption: None,
                    origin: Some(origin.clone()),
                    hub: destination.hub.clone(),
                    through_exit: completion.through_exit,
                },
            )?;
        }
        node.job_files.changed.notify_one();
    }
    Ok(())
}

pub(crate) fn apply_consumed(
    directory: &fastctx_types::layout::ConversationDir,
    consumed: &[NoticeId],
) -> io::Result<()> {
    for id in consumed {
        crate::inbox::consume(directory, id)?;
    }
    Ok(())
}

/// Only this enclosing job's causal children enter its response. Historical
/// wait receipts are not an ever-growing payload of every later run.
pub(crate) fn snapshot(node: &Node, path: &Path) -> io::Result<Vec<NoticeId>> {
    snapshot_through(node, path, false)
}

pub(crate) fn snapshot_through(node: &Node, path: &Path, through_exit: bool) -> io::Result<Vec<NoticeId>> {
    let Some(_files) = node.job_files.hold(path) else { return Ok(Vec::new()) };
    if through_exit {
        let gate = node.job_files.gate(path);
        let _job = gate.lock();
        if let Some(receipt) = storage::frozen(path)? {
            return Ok(receipt.consumed);
        }
    }
    graph::with(node, path, graph::Read::Snapshot, |graph| snapshot_locked(node, graph, path, through_exit))
}

fn snapshot_locked(node: &Node, graph: &graph::Graph, path: &Path, through_exit: bool) -> io::Result<Vec<NoticeId>> {
    if !graph.contains(path) {
        return Ok(Vec::new());
    }
    if through_exit && let Some(receipt) = storage::frozen(path)? {
        return Ok(receipt.consumed);
    }
    let mut receipts = Vec::new();
    snapshot_here(node, graph, path, &mut HashSet::new(), &mut receipts)?;
    if through_exit {
        let children = storage::children(path)?;
        storage::freeze(path, ExitReceipt { children, consumed: receipts.clone() })?;
    }
    Ok(receipts)
}

fn snapshot_here(
    node: &Node,
    graph: &graph::Graph,
    path: &Path,
    seen: &mut HashSet<PathBuf>,
    receipts: &mut Vec<NoticeId>,
) -> io::Result<()> {
    if !seen.insert(path.to_path_buf()) || !graph.contains(path) {
        return Ok(());
    }
    let record = match record::read(path) {
        Ok(record) => record,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    if let Some(consumed) = Some(storage::consumed(path)?) {
        for receipt in consumed {
            if !receipts.contains(&receipt) {
                receipts.push(receipt);
            }
        }
    }
    if let Some(children) = Some(storage::children(path)?) {
        for child in children {
            if !node.is_here(&child.destination) {
                continue;
            }
            for path in graph.paths(&child.completed.job) {
                let target = match record::read(path) {
                    Ok(record) => record,
                    Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                    Err(error) => return Err(error),
                };
                if target.owner != record.owner
                    || (!child.completed.output.is_empty() && target.output != child.completed.output)
                    || child.origin.as_ref().is_some_and(|origin| {
                        target.on.as_ref().and_then(|on| on.request.as_ref()) != origin.request.as_ref()
                    })
                {
                    continue;
                }
                if child.through_exit {
                    let receipt = storage::frozen(path)?
                        .ok_or_else(|| io::Error::other("the partial on end has no frozen consumption receipts"))?;
                    for id in receipt.consumed {
                        if !receipts.contains(&id) {
                            receipts.push(id);
                        }
                    }
                    continue;
                }
                let marker = path.with_extension("wait-taken");
                match crate::job_metadata::text(&marker) {
                    Ok(id) => {
                        let id = if id.is_empty() {
                            crate::inbox::job_notice_id(&target)
                        } else {
                            id.parse().map_err(io::Error::other)?
                        };
                        let identity = crate::letters::Identity::local(node, id.as_str())?;
                        for receipt in std::iter::once(id).chain(identity.ids().cloned()) {
                            if !receipts.contains(&receipt) {
                                receipts.push(receipt);
                            }
                        }
                    }
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                    Err(error) => return Err(error),
                }
                snapshot_here(node, graph, path, seen, receipts)?;
            }
        }
    }
    Ok(())
}

/// A consumed end is durable even while its owner is offline. This phase
/// suppresses notification; it contains no retention timestamp.
pub(crate) fn consumed(node: &Node, owner: &Address, acting: &Acting, id: NoticeId, notice: Notice) -> io::Result<()> {
    enqueue(
        node,
        Sending {
            town: None,
            owner: owner.clone(),
            machine: owner.machine.clone(),
            acting: acting.clone(),
            delivery: None,
            consumption: Some(Delivery { id, at: Timestamp::now(), notice }),
            origin: None,
            hub: None,
            through_exit: false,
        },
    )?;
    node.job_files.changed.notify_one();
    Ok(())
}

fn create(path: &Path, value: &impl Serialize) -> io::Result<()> {
    match crate::job_metadata::create(path, &serde_json::to_vec(value).map_err(io::Error::other)?) {
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        result => result,
    }
}

/// Preserves the maximum host receipt time shared by one directory's jobs.
pub(crate) fn keep_artifact_time(node: &Node, directory: &Path, at: Timestamp) -> io::Result<()> {
    let path = directory.join("artifacts-delivered.json");
    let gate = node.artifact_clocks.get_or_insert_with(&path, || {
        fastctx_platform::doing::SyncMutex::new(
            fastctx_platform::doing::Rank::JOB_ARTIFACTS,
            "job artifact time",
            path.to_string_lossy().into_owned(),
            (),
        )
    });
    let _clock = gate.lock();
    if fastctx_install::renewal::read_json::<Timestamp>(&path)?.is_none_or(|prior| prior < at) {
        fastctx_install::renewal::write_json(&path, &at)?;
    }
    Ok(())
}

fn matches_delivery(
    job: &fastctx_types::run::JobRecord,
    owner: &Address,
    delivery: &JobDelivery,
    origin: Option<&OnOrigin>,
    account: Option<&HubAccount>,
) -> io::Result<bool> {
    if job.owner != *owner
        || job.id != delivery.job
        || (!delivery.output.is_empty() && job.output != delivery.output)
        || (delivery.output.is_empty() && origin.is_none())
        || origin.is_some_and(|origin| job.on.as_ref().and_then(|on| on.request.as_ref()) != origin.request.as_ref())
    {
        return Ok(false);
    }
    if let (Some(expected), Some(account)) = (&job.account, account)
        && expected != account
    {
        return Err(io::Error::other("the end receipt is for another account"));
    }
    if let Some(origin) = origin
        && job.on.as_ref().and_then(|on| on.account.as_ref()) != origin.account.as_ref()
    {
        return Err(io::Error::other("the end receipt is for another account"));
    }
    Ok(true)
}
