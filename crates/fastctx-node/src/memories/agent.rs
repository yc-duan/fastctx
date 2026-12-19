//! Each project gets its own Codex context. Idle threads are disposable;
//! the durable archive, never a host's compacted synopsis, is authoritative.

use super::{
    Library, Node,
    bridge::Inbox,
    feed::Feed,
    organize::{self, Archive, Directory},
    progress::Tracker,
    report::Report,
    work::{self, Wake},
    worker::enabled,
};
use fastctx_hosts::codex::background::{self, Assignment};
use fastctx_types::memories::Project;
use std::{
    collections::BTreeMap,
    sync::Arc,
    time::{Duration, Instant},
};

const IDLE: Duration = Duration::from_secs(75 * 60);
const THREADS: usize = 4;
const MAX_JOINED: usize = 12;
const TURN_LIMIT: Duration = Duration::from_secs(8 * 60);

struct Thread {
    host: background::Background,
    grant: String,
    directory: Directory,
    accessed: Instant,
    removed: u64,
    project: Option<Project>,
}

impl Thread {
    async fn open(node: &Arc<Node>, library: &Library, project: Option<Project>) -> Result<Self, String> {
        let grant = fastctx_net::sign::random::<32>().map_err(|_| "could not open an archive grant")?;
        let grant = grant.iter().map(|byte| format!("{byte:02x}")).collect::<String>();
        let runner = &library.settings.runner;
        let (checking, dir) = (node.clone(), runner.dir.clone());
        fastctx_platform::task::blocking(move || crate::logins::listed(&checking, "codex", Some(&dir)))
            .await
            .map_err(|_| "the selected Codex login is not installed")?;
        let codex = node.codex.home(Some(&runner.dir)).map_err(|_| "the Codex login is not available")?;
        let host = codex
            .open_background(Assignment {
                selected: runner.model.as_deref(),
                effort: runner.effort.as_deref(),
                instructions: &organize::instructions(project.is_some(), library.settings.import.is_some()),
                usage: crate::usage::live_usage(node, library.account(), &runner.dir, "organize_memories"),
                tools: Some(background::ArchiveTools { binary: &node.fastctx, root: &node.root, grant: &grant }),
            })
            .await
            .map_err(|error| {
                if error.contains("GPT model") {
                    "the requested model or effort is unavailable"
                } else {
                    "could not start the Codex archive thread"
                }
            })?;
        Ok(Self {
            directory: Directory::new(host.window),
            host,
            grant,
            accessed: Instant::now(),
            project,
            removed: library.removed.load(std::sync::atomic::Ordering::Acquire),
        })
    }
}

#[derive(Default)]
pub(super) struct Pool(BTreeMap<String, Thread>);
impl Pool {
    pub fn expire(&mut self, library: &Library) {
        let removed = library.removed.load(std::sync::atomic::Ordering::Acquire);
        self.0.retain(|_, t| {
            t.accessed.elapsed() < IDLE
                && t.host.loaded()
                && t.removed == removed
                && library.scope(t.project.as_ref().map(|p| &p.name)) == Some(t.project.clone())
        });
    }
    pub fn timeout(&self) -> Option<Duration> {
        self.0.values().map(|t| IDLE.saturating_sub(t.accessed.elapsed())).min()
    }

    pub async fn process(&mut self, worker: &mut Runner<'_>, first: Wake) -> Result<Option<Archive>, String> {
        let library = worker.library;
        let node = worker.node;
        let key = first.key().to_string();
        self.expire(library);
        let mut archive = Archive::load(library, first.project.clone()).await?;
        if let Some(source) = &first.source {
            worker.feed.done(source, false);
        }
        let mut thread = match self.0.remove(&key).filter(|t| !archive.needs_new_thread(&t.directory)) {
            Some(thread) => thread,
            None => {
                if self.0.len() >= THREADS
                    && let Some(old) = self.0.iter().min_by_key(|(_, t)| t.accessed).map(|(k, _)| k.clone())
                {
                    self.0.remove(&old);
                }
                Thread::open(node, library, first.project.clone()).await?
            }
        };
        if !enabled(node, library) || !first.valid(node, library) {
            return Ok(None);
        }
        if thread.host.take_compaction() {
            thread.directory.compacted();
        }
        worker.report.status.active = Some(first.activity());
        let input = archive.accept(first, &mut thread.directory);
        let mut tools = Inbox::bind(library, &thread.grant);
        worker.report.reserve(library).await?;
        if !enabled(node, library) || !archive.valid(node, library) {
            return Ok(None);
        }
        let mut turn = thread.host.start(&input, None).await.map_err(|_| "Codex could not start the memory turn")?;
        let deadline = tokio::time::sleep(TURN_LIMIT);
        tokio::pin!(deadline);
        let mut check = tokio::time::interval(Duration::from_secs(1));
        check.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut reusable = true;
        let mut recovered = false;
        let answer = loop {
            let result = loop {
                tokio::select! {
                    biased;
                    answer=turn.finish()=>break answer,
                    ()=&mut deadline=>break turn.stop().await,
                    _=check.tick()=>{
                        if !enabled(node,library) || !archive.valid(node,library) || archive.exhausted(){
                            break turn.stop().await;
                        }
                    }
                    ()=thread.host.compaction()=>{
                        // A compacted host may finish without making another
                        // tool call. Offer the index as soon as it signals.
                        if !thread.host.take_compaction(){ continue; }
                        if archive.complete(){
                            thread.directory.compacted();
                            continue;
                        }
                        if !enabled(node,library) || !archive.valid(node,library) {break turn.stop().await;}
                        let input=archive.refresh(&mut thread.directory);
                        if turn.steer(&input).await.is_err(){
                            break turn.stop().await;
                        }
                    }
                    call=tools.receive.recv()=>{
                        let Some(call)=call else{break turn.stop().await};
                        if thread.host.take_compaction() {
                            if !enabled(node, library) || !archive.valid(node, library) {
                                break turn.stop().await;
                            }
                            let input = archive.refresh(&mut thread.directory);
                            if turn.steer(&input).await.is_err() {
                                break turn.stop().await;
                            }
                            if call.name != "read" {
                                let _ = call.reply.send(Err("Nothing changed. Review the refreshed directory and pending wakes after compaction before retrying.".into()));
                                continue;
                            }
                        }
                        let result=if enabled(node,library){archive.call(node,library,&call.name,call.input).await}
                            else{Err("the assignment is no longer active".into())};
                        let _=call.reply.send(result);
                    }
                    signal=worker.feed.signal()=>{
                        let Ok(signal)=signal else{break turn.stop().await};
                        worker.feed.update(node,library,signal).await;
                        if library.settings.import.is_some() || archive.complete() || archive.received.len()>=MAX_JOINED || !enabled(node,library){continue}
                        if let Some(wake)=worker.join(&key,&archive).await {
                            if !wake.valid(node,library)||!archive.valid(node,library){break turn.stop().await}
                            let input = if thread.host.take_compaction() {
                                let refresh = archive.refresh(&mut thread.directory);
                                let wake = archive.accept(wake,&mut thread.directory);
                                format!("{refresh}\n{wake}")
                            } else {
                                archive.accept(wake,&mut thread.directory)
                            };
                            if turn.steer(&input).await.is_err(){
                                // The directory has advanced, but this thread may never
                                // have received those topics. Rebuild on its next wake.
                                reusable = false;
                                if let Some(received)=archive.received.pop()
                                    && let Some(source)=received.wake.source{worker.feed.renew(source.address.resident)}
                            }else{worker.report.status.joined=worker.report.status.joined.saturating_add(1);}
                        }
                    }
                }
            };
            let answer = result?;
            // Compaction and the final host notification can arrive together.
            // One fresh turn can recover a missed steer. It has a separate
            // reservation, shares the original deadline and reuses staged work.
            let missed = thread.host.take_compaction();
            if recovered
                || archive.complete()
                || answer.result.is_err()
                || !(missed || archive.restoring())
                || deadline.is_elapsed()
                || !enabled(node, library)
                || !archive.valid(node, library)
            {
                if missed {
                    thread.directory.compacted();
                }
                break answer;
            }
            worker.report.settle(node, library, answer).await?;
            if worker.report.limited(library).is_some() {
                return Ok(None);
            }
            worker.report.reserve(library).await?;
            if !enabled(node, library) || !archive.valid(node, library) {
                return Ok(None);
            }
            let input =
                if missed { archive.refresh(&mut thread.directory) } else { archive.restate(&mut thread.directory) };
            turn = thread.host.start(&input, None).await.map_err(|_| "Codex could not resume the memory turn")?;
            recovered = true;
        };
        drop(tools);
        let finished = answer.result.clone();
        worker.report.settle(node, library, answer).await?;
        // A manual change, especially a note from the foreground, can
        // race any tool or the final response. Reopen from the committed
        // checkpoint instead of treating the cancellation as a host fault.
        if !enabled(node, library) || !archive.valid(node, library) {
            return Ok(None);
        }
        finished?;
        let changed = match archive.publish(node, library).await {
            Err(_) if !archive.valid(node, library) => return Ok(None),
            result => result?,
        };
        let status = &mut worker.report.status;
        status.changed = changed.added + changed.updated + changed.removed;
        status.recent.insert(0, changed);
        status.recent.truncate(fastctx_types::memories::Activity::KEPT);
        thread.accessed = Instant::now();
        // A new topic is announced on the next wake. For an edited topic
        // the worker already saw its new text through the revision tool.
        if reusable {
            thread.directory.committed(archive.stamps());
            self.0.insert(key, thread);
        }
        Ok(Some(archive))
    }
}

pub(super) struct Runner<'a> {
    pub node: &'a Arc<Node>,
    pub library: &'a Arc<Library>,
    pub feed: &'a mut Feed,
    pub tracker: &'a mut Tracker,
    pub report: &'a mut Report,
}

impl Runner<'_> {
    async fn join(&mut self, key: &str, active: &Archive) -> Option<Wake> {
        let candidate = self.feed.next(Some(key))?;
        let source = candidate.source.clone();
        let staged = active
            .received
            .iter()
            .rev()
            .find(|r| !r.wake.importing && r.wake.source.as_ref().is_some_and(|s| s.address == source.address))
            .map(|r| r.wake.ticket.checkpoint.clone());
        let reading = work::current(self.node, self.library, self.tracker, candidate, staged);
        match tokio::time::timeout(Duration::from_secs(3), reading).await {
            Ok(Ok(Some(wake))) if !wake.passages.is_empty() => {
                self.feed.done(&source, false);
                Some(wake)
            }
            Ok(Ok(None)) => {
                self.feed.done(&source, false);
                None
            }
            _ => {
                self.feed.defer(&source);
                None
            }
        }
    }
}
