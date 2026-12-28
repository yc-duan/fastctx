//! Serve only a closed capture for the account and owner that ran it.
//! The sender accepts no paths. The reader lease pins the files during I/O.
use super::{Arc, Caller, Capture, Header, HubAccount, Node, PIECE, Positions, Receipt, Stream, WAIT};
use crate::admission::Asker;
use fastctx_platform::task::blocking;
use fastctx_types::{
    Address,
    ipc::Failure,
    run::{JobOwner, JobRecord},
    session::Fingerprint,
};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

mod compact;
pub(crate) use compact::serve_compact;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

struct Local {
    path: PathBuf,
    job: JobRecord,
    stderr: Option<Fingerprint>,
    _held: crate::job_reader::Lease,
}

fn failure(error: impl std::fmt::Display) -> Failure {
    Failure::new(error.to_string())
}

fn open(node: &Node, who: &Asker, caller: &Caller, request: &Capture, streamed: bool) -> Result<Local, Failure> {
    let account = HubAccount { hub: who.hub.clone(), account: who.account.clone() };
    let owner = Address { machine: who.machine.clone(), resident: request.resident.clone() };
    let path = node.world.job_record(&node.names(), None, &JobOwner::Resident(owner), &request.job);
    let held = crate::job_reader::hold(node, &path).ok_or_else(|| failure("the job is being retired"))?;
    let mut job = fastctx_hands::run::record::read(&path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            Failure::output_not_retained("the job is no longer retained")
        } else {
            failure(e)
        }
    })?;
    let reader = job.on.as_ref().and_then(|on| on.account.as_ref()).or(job.account.as_ref());
    let same_owner = job.owner.resident().is_some_and(|address| {
        address.resident == request.resident
            && (address.machine == caller.machine || caller.names.contains(&address.machine))
    });
    if !same_owner
        || reader != Some(&account)
        || job.id != request.job
        || job.started_at != request.started
        || job.call_id.as_deref() != Some(&request.call)
        || job.end.as_ref().map(|e| e.at) != Some(request.finished)
        || job.output_ended_at.is_none()
    {
        return Err(Failure::refused("the completed job does not match this output request"));
    }
    let output = crate::run_facts::output::fingerprint(&path, &job)
        .map_err(failure)?
        .ok_or_else(|| failure("the final output has not been measured"))?;
    if output != request.output {
        return Err(Failure::refused("the job has a different output fingerprint"));
    }
    let stderr = job
        .stderr
        .as_deref()
        .filter(|_| streamed)
        .map(|s| fastctx_hands::files::content_fingerprint(Path::new(s)))
        .transpose()
        .map_err(failure)?;
    // Shell state contains process-local variables. Only the public job
    // description and the closed logs belong to the conversation.
    if let Some(on) = job.on.as_mut() {
        on.state.clear();
        on.account = None;
    }
    job.account = None;
    job.stdin = None;
    job.program = None;
    job.supervisor = None;
    job.pid = None;
    Ok(Local { job, path, stderr, _held: held })
}

fn authorized(node: &Node, who: &Asker, caller: &Caller) -> bool {
    node.link_of(&who.hub).is_some_and(|link| {
        let view = link.view();
        link.view_current()
            && view.member(&caller.machine).is_some_and(|m| m.key == caller.key)
            && view.admits(&caller.machine, &caller.account, &view.me, fastctx_types::access::Purpose::Hands).is_ok()
    })
}

async fn send_bytes(
    stream: &mut Stream,
    path: &str,
    from: u64,
    expected: &Fingerprint,
    may_continue: impl Fn() -> bool,
) -> Result<(), Failure> {
    if from > expected.size {
        return Err(failure("output resume offset is past the end"));
    }
    let path = PathBuf::from(path);
    let opened = blocking(move || fastctx_platform::disk::open(&path)).await.map_err(failure)?;
    let mut file = tokio::fs::File::from_std(opened);
    if file.metadata().await.map_err(failure)?.len() != expected.size {
        return Err(failure("the job output changed after capture"));
    }
    file.seek(std::io::SeekFrom::Start(from)).await.map_err(failure)?;
    let mut left = expected.size - from;
    let mut buffer = vec![0; left.min(PIECE) as usize];
    while left > 0 {
        if !may_continue() {
            return Err(Failure::refused("job output access ended"));
        }
        let n = left.min(PIECE) as usize;
        file.read_exact(&mut buffer[..n]).await.map_err(failure)?;
        // A receiver can safely make this piece immutable before the final digest arrives.
        let digest = Sha256::digest(&buffer[..n]);
        stream.send(&digest).await.map_err(failure)?;
        tokio::time::timeout(WAIT, stream.send(&buffer[..n])).await.map_err(failure)?.map_err(failure)?;
        left -= n as u64;
    }
    Ok(())
}

pub(crate) async fn serve(
    node: &Arc<Node>,
    who: &Asker,
    caller: &Caller,
    capture: Capture,
    mut stream: Stream,
) -> Result<(), Failure> {
    let (opening, asker, reader, request) = (node.clone(), who.clone(), caller.clone(), capture.clone());
    let local = blocking(move || open(&opening, &asker, &reader, &request, true)).await?;
    let may = || authorized(node, who, caller);
    if !may() {
        return Err(Failure::refused("job output access ended"));
    }
    let header = Header { job: Box::new(local.job), stderr: local.stderr };
    let bytes = serde_json::to_vec(&header).map_err(failure)?;
    if bytes.len() as u64 > super::HEADER_LIMIT {
        return Err(failure("the job header is too large"));
    }
    stream.say(&(bytes.len() as u64)).await.map_err(failure)?;
    stream.send(&bytes).await.map_err(failure)?;
    let from: Positions = tokio::time::timeout(WAIT, stream.hear()).await.map_err(failure)?.map_err(failure)?;
    send_bytes(&mut stream, &header.job.output, from.output, &capture.output, may).await?;
    if let (Some(name), Some(fingerprint)) = (header.job.stderr.as_deref(), &header.stderr) {
        send_bytes(&mut stream, name, from.stderr, fingerprint, may).await?;
    }
    let received: Receipt = tokio::time::timeout(WAIT, stream.hear()).await.map_err(failure)?.map_err(failure)?;
    if received != Receipt::new(&capture, header.stderr) || !may() {
        return Err(Failure::refused("invalid or unauthorized job output receipt"));
    }
    blocking(move || record(&local.path, local._held, &received)).await
}

fn record(path: &Path, _held: crate::job_reader::Lease, received: &Receipt) -> Result<(), Failure> {
    let job = fastctx_hands::run::record::read(path).map_err(failure)?;
    if job.started_at != received.started || job.id != received.job {
        return Err(failure("the job changed while collecting its output"));
    }
    let metadata = crate::job_metadata::Job::of(path, &job).map_err(failure)?;
    if metadata.get::<Receipt>("collected").map_err(failure)?.as_ref() == Some(received) {
        return Ok(());
    }
    fastctx_storage::waited(|| metadata.put("collected", received)).map_err(failure)
}
