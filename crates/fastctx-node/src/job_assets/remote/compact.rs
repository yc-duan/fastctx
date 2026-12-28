//! Reuse a complete archive, or collect a small log on the existing
//! authenticated route. Only a split or oversized capture needs a stream.

use super::{Arc, Header, Link, MachineName, Node, SMALL, Transfer, receive, store::Archive};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use fastctx_net::link::CallFailure;
use fastctx_platform::{readings::counter, task::blocking};
use fastctx_types::{
    access::Purpose,
    ipc::Failure,
    remote::{RemoteCall, RemoteReply, RemoteResult},
    run::OutputStep,
};

type Outcome = Result<RemoteResult, CallFailure>;

fn failed(reason: impl ToString) -> Outcome {
    Ok(Err(Failure::new(reason.to_string())))
}

async fn ask(node: &Node, link: &Link, name: &MachineName, transfer: &Transfer, step: OutputStep) -> Outcome {
    if !transfer.valid(node, link) {
        return failed("output access was withdrawn");
    }
    let call = RemoteCall::CollectOutput { capture: Box::new(transfer.capture.clone()), step: Some(step) };
    link.call(name, &transfer.sender.account.account, Purpose::Hands, call).await
}

pub(super) async fn collect(
    node: &Arc<Node>,
    link: &Arc<Link>,
    name: &MachineName,
    transfer: &Transfer,
    retry: bool,
) -> Option<Outcome> {
    if retry {
        let (reading, transport, request) = (node.clone(), link.clone(), transfer.clone());
        match blocking(move || Archive::complete(&reading, &transport, &request)).await {
            Ok(true) => {
                counter("jobs.output.receipt_only").add(1);
                return Some(ask(node, link, name, transfer, OutputStep::Confirm).await);
            }
            Ok(false) => {}
            Err(reason) => return Some(failed(reason)),
        }
    }
    if transfer.capture.output.size > SMALL {
        return None;
    }
    let (reading, request) = (node.clone(), transfer.clone());
    let retained =
        blocking(move || crate::run_facts::log_copy::retained(&reading, &request.sender.machine, &request.capture))
            .await
            .unwrap_or_default();
    let held = retained.is_some();
    let (job, data) = match ask(node, link, name, transfer, OutputStep::Read { held }).await {
        Ok(Ok(RemoteReply::ShortOutput { job: None, data: None })) => return None,
        Ok(Ok(RemoteReply::ShortOutput { job: Some(job), data })) => (job, data),
        Ok(Ok(_)) => return Some(failed("unexpected compact output header")),
        other => return Some(other),
    };
    let header = Header { job, stderr: None };
    if header.job.on.is_some()
        || header.job.stderr.is_some()
        || header.job.account.is_some()
        || header.job.program.is_some()
        || header.job.stdin.is_some()
    {
        return Some(failed("invalid compact job header"));
    }
    if let Err(reason) = receive::validate(node, link, transfer, &header) {
        return Some(failed(reason));
    }
    let bytes = match (retained, data) {
        (Some(bytes), None) => bytes,
        (None, Some(data)) if data.len() <= (SMALL as usize).div_ceil(3) * 4 => match STANDARD.decode(data) {
            Ok(bytes) => bytes,
            Err(reason) => return Some(failed(reason)),
        },
        _ => return Some(failed("unexpected compact output body")),
    };
    let (owner, route, request) = (node.clone(), link.clone(), transfer.clone());
    let kept = blocking(move || {
        let expected = &request.capture.output;
        if bytes.len() as u64 != expected.size || fastctx_hands::files::content_hash(&bytes) != expected.sha256 {
            return Err("the compact output did not match its fingerprint".to_string());
        }
        let mut store = Archive::open(&owner, &request, &header)?;
        if store.positions.output == 0 && !bytes.is_empty() {
            store.write("output", &bytes)?;
        }
        store.finish(&owner, &route, &request, &header)
    })
    .await;
    if let Err(reason) = kept {
        return Some(failed(reason));
    }
    counter("jobs.output.compact").add(1);
    if held {
        counter("jobs.output.reused_bytes").add(transfer.capture.output.size);
    }
    Some(ask(node, link, name, transfer, OutputStep::Confirm).await)
}
