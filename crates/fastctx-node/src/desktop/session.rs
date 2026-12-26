//! The target node starts an interactive worker only for a real request.
//! Disconnects, a local emergency stop or a closed turn end the channel.
use super::{
    station::{Message, finished},
    watch::Watch,
};
use fastctx_net::link::Status;
use fastctx_platform::{ipc, task};
use fastctx_types::{
    ProcessIdentity,
    desktop::{Answer, Issue, Operation},
};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::sync::{mpsc, oneshot, watch};

pub(super) async fn serve(
    root: PathBuf,
    mut queue: mpsc::Receiver<Message>,
    cancel: oneshot::Receiver<()>,
    mut status: watch::Receiver<Status>,
    origin: &Watch,
) -> bool {
    let Some(first) = queue.recv().await else {
        return false;
    };
    let place = match directory(&root).await {
        Ok(dir) => dir,
        Err(issue) => {
            let _ = first.1.send(issue.answer());
            return false;
        }
    };
    let mut process = None;
    let stopped = tokio::select! {biased;
        _=cancel=>false,
        _=status.changed()=>false,
        stopped=connected(root,place.path(),first,queue,&mut process,origin)=>stopped
    };
    // Channel closure alone cannot prove an in-flight input has stopped.
    // Keep the seat until this particular process has actually exited.
    if let Some(worker) = process {
        while fastctx_platform::host_process::exited(&worker).await.is_err() {
            if fastctx_platform::has_ended(&worker).unwrap_or(false) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    }
    let stopped = stopped || fastctx_platform::disk::is_file(place.path().join("stopped"));
    task::spawn(cleanup(place));
    stopped
}

async fn directory(root: &Path) -> Result<tempfile::TempDir, Issue> {
    let updates = root.join("updates");
    task::blocking(move || {
        if !fastctx_install::interactive::signed_in().map_err(|_| Issue::Locked)? {
            return Err(Issue::Locked);
        }
        fastctx_platform::ensure_private_dir(&updates).map_err(|_| Issue::Unavailable)?;
        tempfile::Builder::new().prefix("desktop-").tempdir_in(updates).map_err(|_| Issue::Unavailable)
    })
    .await
}

/// A service can have a different CODEX_HOME from the desktop. Probe
/// inside the same interactive environment as a real operation.
pub(super) async fn probe(root: PathBuf) -> Result<(), Issue> {
    let place = directory(&root).await?;
    let read = async {
        let (mut conn, _) = connect(root, place.path().to_owned()).await?;
        match exchange(&mut conn, &Operation::Setup).await? {
            Answer::Configured => Ok(()),
            Answer::Unavailable { reason } => Err(reason),
            _ => Err(Issue::Unavailable),
        }
    };
    let result = tokio::time::timeout(Duration::from_secs(9), read).await.unwrap_or(Err(Issue::Unavailable));
    cleanup(place).await;
    result
}

async fn cleanup(place: tempfile::TempDir) {
    // The connection has gone. On Windows a process exiting its working
    // directory can still hold it for a short time after closing the pipe.
    task::blocking(move || {
        for delay in [0, 50, 150, 300, 600, 1200] {
            if delay > 0 {
                std::thread::sleep(Duration::from_millis(delay));
            }
            match fastctx_platform::disk::remove_dir_all(place.path()) {
                Ok(()) => break,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
                Err(_) => {}
            }
        }
        drop(place);
    })
    .await;
}

async fn connect(root: PathBuf, path: PathBuf) -> Result<(ipc::Connection, ProcessIdentity), Issue> {
    let nonce = super::fresh().map_err(|_| Issue::Unavailable)?;
    let value = nonce.clone();
    let mut listener = task::blocking(move || {
        let endpoint = ipc::Endpoint::for_supervisor(&path, std::process::id()).map_err(|_| Issue::Unavailable)?;
        let listener = ipc::Listener::bind(&endpoint).map_err(|_| Issue::Unavailable)?;
        fastctx_install::interactive::computer_use(&root, &path, &value).map_err(|_| Issue::Unavailable)?;
        Ok::<_, Issue>(listener)
    })
    .await?;
    let mut conn = listener.accept().await.map_err(|_| Issue::Unavailable)?;
    let hello = conn.recv().await.map_err(|_| Issue::Unavailable)?.ok_or(Issue::Unavailable)?;
    let (received, process): (String, ProcessIdentity) = serde_json::from_slice(&hello).map_err(|_| Issue::Denied)?;
    if received != nonce {
        return Err(Issue::Denied);
    }
    Ok((conn, process))
}

async fn connected(
    root: PathBuf,
    place: &Path,
    first: Message,
    mut queue: mpsc::Receiver<Message>,
    process: &mut Option<ProcessIdentity>,
    origin: &Watch,
) -> bool {
    let (op, reply, idle) = first;
    let opening = async {
        let (mut conn, worker) = connect(root, place.to_owned()).await?;
        *process = Some(worker);
        let answer = exchange(&mut conn, &op).await?;
        Ok::<_, Issue>((conn, answer))
    };
    let (mut conn, answer) = match tokio::time::timeout(Duration::from_secs(32), opening).await {
        Ok(Ok(pair)) => pair,
        Ok(Err(issue)) => {
            let _ = reply.send(issue.answer());
            return false;
        }
        Err(_) => {
            let _ = reply.send(Issue::Unavailable.answer());
            return false;
        }
    };
    drop(idle);
    let mut result = answer;
    let mut send = reply;
    loop {
        let stop = finished(&result);
        let emergency = matches!(result, Answer::Unavailable { reason: Issue::Disabled });
        if send.send(result).is_err() || stop {
            return emergency;
        }
        let request = tokio::select! {biased;
            notice=conn.recv()=>return notice.ok().flatten()
                .and_then(|b|serde_json::from_slice::<Answer>(&b).ok())==Some(Issue::Disabled.answer()),
            request=queue.recv()=>request,
            _=origin.detached()=>return false,
        };
        let Some((op, respond, idle)) = request else {
            return false;
        };
        if respond.is_closed() {
            return false;
        }
        let Ok(Ok(answer)) = tokio::time::timeout(Duration::from_secs(26), exchange(&mut conn, &op)).await else {
            return false;
        };
        drop(idle);
        send = respond;
        result = answer;
    }
}

async fn exchange(conn: &mut ipc::Connection, op: &Operation) -> Result<Answer, Issue> {
    conn.send(&serde_json::to_vec(op).map_err(|_| Issue::Unavailable)?).await.map_err(|_| Issue::Unavailable)?;
    let msg = conn.recv().await.map_err(|_| Issue::Unavailable)?.ok_or(Issue::Cancelled)?;
    serde_json::from_slice(&msg).map_err(|_| Issue::Unavailable)
}
