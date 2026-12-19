//! One short-lived, isolated host session per admitted run. Its grant
//! carries no source or user-correspondence authority.

use super::{Control, Grant, Library, Node, here, read, write};
use crate::background::host::Background;
use crate::memories::{
    bridge::Inbox,
    organize::{Archive, Directory},
};
use fastctx_hosts::codex::background::ArchiveTools;
use fastctx_types::memories::dream::{LEASE_SECONDS, RENEW_SECONDS, Run, Schedule, Update};
use jiff::{SignedDuration, Timestamp};
use serde_json::json;
use std::{
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};

#[derive(Default)]
struct Counts {
    revised: AtomicU32,
    removed: AtomicU32,
}

struct Guard<'a>(&'a Control);
impl Drop for Guard<'_> {
    fn drop(&mut self) {
        self.0.grant.lock().take();
    }
}

pub(super) async fn run(node: &Arc<Node>, library: &Arc<Library>, schedule: &Schedule, active: &Run, mut version: u64) {
    let Ok(bytes) = fastctx_net::sign::random::<32>() else { return };
    let key = bytes.iter().map(|v| format!("{v:02x}")).collect::<String>();
    let id = active.id.clone();
    let counts = Counts::default();
    let mut changed = library.dream.changed.subscribe();
    let mut pulse = tokio::time::interval(Duration::from_secs(RENEW_SECONDS));
    pulse.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    pulse.tick().await;
    let mut until = Timestamp::now() + SignedDuration::from_secs(LEASE_SECONDS);
    *library.dream.grant.lock() = Some(Grant { key: key.clone(), run: id.clone(), until });
    let _guard = Guard(&library.dream);
    let task = work(node, library, schedule, active, &key, &counts);
    tokio::pin!(task);
    let result = loop {
        if !library.current(node) || !here(library, schedule) || !library.dream.authorized(&id) {
            return;
        }
        tokio::select! {
            result=&mut task=>break result,
            _=changed.changed()=>{
                let Ok(view)=read(library).await else{return;};
                if view.schedule.as_ref().and_then(|s|s.live(library.revision,Timestamp::now()))
                    .is_none_or(|run|run.id!=id || !run.accepted){return;}
                if let Some(v)=view.version{version=v;}
            }
            _=pulse.tick()=>{
                if !crate::background::available(node,&schedule.runner) {break Err("Dream's workbench login closed".into());}
                let action=Update::Renew{id:id.clone(),revised:counts.revised.load(Ordering::Relaxed),removed:counts.removed.load(Ordering::Relaxed)};
                let Ok(next)=write(library,Some(version),action).await else{return;};
                version=next;
                until=Timestamp::now()+SignedDuration::from_secs(LEASE_SECONDS);
                if let Some(grant)=library.dream.grant.lock().as_mut(){grant.until=until;}
            }
        }
    };
    if result.is_err() {
        node.log.line("Dream could not complete its archive review");
    }
    let outcome = Update::Finish {
        id,
        revised: counts.revised.load(Ordering::Relaxed),
        removed: counts.removed.load(Ordering::Relaxed),
        success: result.is_ok(),
    };
    let _ = write(library, Some(version), outcome).await;
}

async fn work(
    node: &Arc<Node>,
    library: &Arc<Library>,
    schedule: &Schedule,
    run: &Run,
    key: &str,
    counts: &Counts,
) -> Result<(), String> {
    let runner = &schedule.runner;
    if !crate::background::available(node, runner) {
        return Err("Dream's workbench login is not available".into());
    }
    let mut session = Background::open(
        node,
        library.account(),
        runner,
        "dream",
        include_str!("instructions.txt"),
        Some(ArchiveTools { binary: &node.fastctx, root: &node.root, grant: key, dream: true }),
        None,
    )
    .await?;
    let mut tools = Inbox::bind(library, key);
    let mut archive = Archive::load(library, None).await?;
    archive.dream = Some(run.id.clone());
    let mut directory = Directory::new(session.window);
    let mut input = archive.refresh(&mut directory);
    let mut initial: serde_json::Value = serde_json::from_str(&input).map_err(|e| e.to_string())?;
    initial.as_object_mut().expect("archive directory").remove("after_compaction");
    initial["task"] = json!("Review and consolidate all memory archives. Use read({archives:true}) for the projects.");
    initial["event"] = json!("dream");
    input = initial.to_string();
    let mut turn = session.start(&input, None).await?;
    let answer = loop {
        tokio::select! {
            result=turn.finish()=>break result?,
            ()=session.compaction()=>{
                if session.take_compaction() {
                    let _=turn.steer(&archive.refresh(&mut directory)).await;
                }
            }
            received=tools.receive.recv()=>{
                let Some(call)=received else{return Err("Dream's tools closed".into())};
                if !library.current(node) || !library.dream.authorized(&run.id) || !here(library,schedule)
                    || !crate::background::available(node,runner) {
                    return Err("Dream's permission changed".into());
                }
                let answer=if call.name=="select_archive" {
                    archive.select(library,call.input["key"].as_str().unwrap_or(""),&mut directory).await
                } else if !archive.valid(node,library) {
                    let mut renewed=Archive::load(library,archive.project.clone()).await?;
                    renewed.dream=Some(run.id.clone());
                    archive=renewed;
                    Err("the selected archive changed; read the current articles before retrying".into())
                } else {
                    archive.call(node,library,&call.name,call.input).await
                };
                if let Some(activity)=archive.activity.take() {
                    counts.revised.fetch_add(activity.updated,Ordering::Relaxed);
                    counts.removed.fetch_add(activity.removed,Ordering::Relaxed);
                    directory.committed(archive.stamps());
                }
                let _=call.reply.send(answer);
                if archive.publication_error {
                    let mut renewed=Archive::load(library,archive.project.clone()).await?;
                    renewed.dream=Some(run.id.clone());
                    archive=renewed;
                }
            }
        }
    };
    let result = answer.result.clone();
    let (writing, owner, worker) = (node.clone(), library.account().clone(), runner.clone());
    fastctx_platform::task::blocking(move || crate::usage::background(&writing, &owner, &worker, &answer, "dream"))
        .await
        .map_err(|e| e.to_string())?;
    result
}
