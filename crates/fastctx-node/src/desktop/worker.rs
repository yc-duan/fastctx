//! A same-user desktop helper. The worker's main thread stays responsive
//! to a stop, a lock and the owning node's disappearance during every call.

use anyhow::{Context as _, ensure};
use fastctx_hosts::codex::desktop::Desktop;
use fastctx_platform::{desktop, ipc};
use fastctx_types::desktop::{Answer, Issue, Operation};
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::time::Duration;
use tokio::sync::oneshot;

pub fn run_desktop_worker() -> anyhow::Result<()> {
    let mut args = std::env::args_os().skip(2);
    let place = PathBuf::from(args.next().context("missing desktop request")?);
    let parent =
        args.next().and_then(|v| v.to_str().and_then(|v| v.parse::<u32>().ok())).context("missing desktop owner")?;
    let nonce = args.next().and_then(|v| v.into_string().ok()).context("missing request identity")?;
    let root = fastctx_platform::fastctx_root()?;
    ensure!(
        args.next().is_none()
            && nonce.len() == 32
            && place.parent() == Some(root.join("updates").as_path())
            && place.file_name().is_some_and(|s| s.to_string_lossy().starts_with("desktop-")),
        "invalid desktop request"
    );
    let endpoint = ipc::Endpoint::for_supervisor(&place, parent)?;
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    runtime.block_on(async move {
        let mut conn = ipc::connect(&endpoint).await?;
        ensure!(conn.server_process().is_some_and(|p| p.pid == parent), "unknown desktop owner");
        let identity = fastctx_platform::current_identity()?;
        conn.send(&serde_json::to_vec(&(nonce, identity))?).await?;
        if !desktop::unlocked() {
            if conn.recv().await?.is_some() {
                conn.send(&serde_json::to_vec(&Issue::Locked.answer())?).await?;
            }
            return Ok(());
        }
        let Some(first) = conn.recv().await? else { return Ok(()) };
        ensure!(first.len() <= 32 * 1024, "oversized desktop request");
        if serde_json::from_slice::<Operation>(&first)? == Operation::Setup {
            let result = Desktop::setup().map_or_else(Issue::answer, |()| Answer::Configured);
            conn.send(&serde_json::to_vec(&result)?).await?;
            return Ok(());
        }
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let signal = place.join("stopped");
        let thread = std::thread::Builder::new().name("Computer Use".into()).spawn(move || drive(place, rx))?;
        let result = interact(conn, tx, &thread, first, &signal).await;
        // Never block a stop on an unresponsive tool. Closing this process
        // also closes its last handle on the kill-on-close job.
        for _ in 0..12 {
            if thread.is_finished() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
        result
    })
}

type Request = (Operation, oneshot::Sender<Answer>);

fn drive(place: PathBuf, rx: Receiver<Request>) {
    let Ok((Operation::Open { grant: ticket, action }, first)) = rx.recv() else { return };
    if !action.starts_session() {
        let _ = first.send(Issue::InvalidInput.answer());
        return;
    }
    let Ok(work) = tempfile::Builder::new().prefix("session-").tempdir_in(&place) else {
        let _ = first.send(Issue::Unavailable.answer());
        return;
    };
    let mut desktop = match Desktop::open(work.path()) {
        Ok(result) => result,
        Err(issue) => {
            let _ = first.send(issue.answer());
            return;
        }
    };
    let mut next = (action, first);
    loop {
        let (action, reply) = next;
        let result = desktop.act(action).unwrap_or_else(Issue::answer);
        if reply.send(result).is_err() {
            break;
        }
        let Ok((Operation::Use { grant, action }, send)) = rx.recv() else { return };
        if grant != ticket {
            let _ = send.send(Issue::Denied.answer());
            return;
        }
        next = (action, send);
    }
}

async fn stop(conn: &mut ipc::Connection, escape: &desktop::Escape, signal: &std::path::Path) -> anyhow::Result<bool> {
    if escape.pressed() {
        // Preserve the stop even if a concurrent disconnect closes the pipe.
        let _ = fastctx_platform::disk::write(signal, []);
        conn.send(&serde_json::to_vec(&Issue::Disabled.answer())?).await?;
        return Ok(true);
    }
    Ok(!desktop::unlocked())
}

async fn interact(
    mut conn: ipc::Connection,
    tx: std::sync::mpsc::SyncSender<Request>,
    thread: &std::thread::JoinHandle<()>,
    first: Vec<u8>,
    signal: &std::path::Path,
) -> anyhow::Result<()> {
    let Some(escape) = desktop::Escape::register() else {
        conn.send(&serde_json::to_vec(&Issue::Busy.answer())?).await?;
        return Ok(());
    };
    let mut opening = Some(first);
    let mut pulse = tokio::time::interval(Duration::from_millis(200));
    pulse.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        let received = if opening.is_some() {
            opening.take()
        } else {
            tokio::select! {biased;
                _=pulse.tick()=>{
                    if stop(&mut conn,&escape,signal).await? || thread.is_finished(){return Ok(());}
                    continue;
                }
                input=conn.recv()=>input?,
            }
        };
        let Some(raw) = received else { return Ok(()) };
        ensure!(raw.len() <= 32 * 1024, "oversized desktop request");
        let op: Operation = serde_json::from_slice(&raw)?;
        if stop(&mut conn, &escape, signal).await? {
            return Ok(());
        }
        let (send, mut reply) = oneshot::channel();
        if tx.try_send((op, send)).is_err() {
            return Ok(());
        }
        let limit = tokio::time::sleep(Duration::from_secs(26));
        tokio::pin!(limit);
        let answer = loop {
            tokio::select! {biased;
                _=conn.recv()=>return Ok(()),
                _=&mut limit=>return Ok(()),
                _=pulse.tick()=>if stop(&mut conn,&escape,signal).await?{return Ok(())},
                result=&mut reply=>break result?,
            }
        };
        conn.send(&serde_json::to_vec(&answer)?).await?;
    }
}
