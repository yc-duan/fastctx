//! Forwarding a completed tool result. For an answer with a known
//! dispatch, the host receipt, the forwarding obligation and consumption
//! of its exact route commit together, never in three independent writes.

use super::{Node, PathBuf, Sending, forward, io, items};
use crate::{here::Route, records, run_receipts};
use fastctx_storage::Priority;

fn path(node: &Node, sending: &Sending) -> io::Result<PathBuf> {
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
    Ok(directory.join(format!("{key}.json")))
}

pub(super) fn enqueue(node: &Node, sending: Sending) -> io::Result<()> {
    let path = path(node, &sending)?;
    let bytes = fastctx_types::json_size(&sending)?;
    fastctx_storage::waited(|| {
        items::change(&path, bytes, move |rows, family, key| queue(rows, family, key, sending))
    })?;
    forward::changed(node);
    Ok(())
}

pub(super) fn confirm(node: &Node, sending: Sending, route: &Route) -> io::Result<bool> {
    let room = run_receipts::prepare(node, &sending.owner.resident)?;
    let (directory, family, key) = items::prepare(&path(node, &sending)?)?;
    if directory.path() != room.path() {
        return Err(io::Error::other("the forwarding queue is outside the owner's conversation"));
    }
    let bytes = fastctx_types::json_size(&sending)? + key.len() + route.key.len() + 1024;
    let route = route.key.clone();
    let durable = fastctx_storage::waited(|| {
        records::write_at(&directory, Priority::Interactive, bytes, move |rows| {
            let delivery = sending.delivery.as_ref().expect("a completion is being forwarded");
            run_receipts::confirm_in(rows, &sending.machine, delivery)?;
            let retired =
                crate::here::records::retire_dispatch(rows, &route, &sending.machine, delivery, &sending.hub)?;
            queue(rows, &family, &key, sending)?;
            Ok(retired)
        })
    })?;
    forward::changed(node);
    Ok(durable)
}

fn queue(rows: &records::Rows<'_>, family: &str, key: &str, sending: Sending) -> fastctx_storage::Result<()> {
    let prior = rows
        .get_raw(family, key)?
        .map(|bytes| {
            serde_json::from_slice::<Sending>(&bytes).map_err(|error| fastctx_storage::Error::new(error.to_string()))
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
}
