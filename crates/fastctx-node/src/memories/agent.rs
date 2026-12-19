//! Each project gets its own Codex context. Idle threads are disposable;
//! the durable archive, never a host's compacted synopsis, is authoritative.

mod dispatch;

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
    pub fn take(&mut self, key: &str) -> Self {
        let mut next = Self::default();
        if let Some(thread) = self.0.remove(key) {
            next.0.insert(key.into(), thread);
        }
        next
    }

    pub fn keep(&mut self, other: Self) {
        self.0.extend(other.0);
        while self.0.len() > THREADS {
            let key = self
                .0
                .iter()
                .min_by_key(|(_, thread)| thread.accessed)
                .map(|(k, _)| k.clone())
                .expect("a cached thread");
            self.0.remove(&key);
        }
    }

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

    pub async fn process(&mut self, worker: &mut Runner<'_>, first: Wake) -> Result<bool, String> {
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
            return Ok(false);
        }
        if thread.host.take_compaction() {
            thread.directory.compacted();
        }
        let direct = first.owner.as_ref().map(|m| m.id.clone());
        archive.history = match &first.owner {
            Some(owner) => owner.previous.clone(),
            None if thread.directory.fresh() => worker.feed.mail.history(library, &key).await?,
            None => Vec::new(),
        };
        worker.report.status.active = Some(first.activity());
        let mut input = archive.accept(first, &mut thread.directory);
        if library.settings.import.is_some() {
            let mut request: serde_json::Value = serde_json::from_str(&input).map_err(|e| e.to_string())?;
            request["migration"] = worker.imports.directory(worker.feed, 0, 96 * 1024);
            input = request.to_string();
        }
        let mut tools = Inbox::bind(library, &thread.grant);
        worker.report.working(library).await?;
        if !enabled(node, library) || !archive.valid(node, library) {
            return Ok(false);
        }
        let mut turn = thread.host.start(&input, None).await.map_err(|_| "Codex could not start the memory turn")?;
        if let Some(id) = &direct {
            super::mail::receipt(library, &key, id, None).await?;
        }
        let mut check = tokio::time::interval(Duration::from_secs(1));
        check.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut reusable = true;
        let mut recovered = false;
        let mut broadcast = Instant::now();
        let answer = loop {
            let result = loop {
                tokio::select! {
                    biased;
                    answer=turn.finish()=>break answer,
                    _=check.tick()=>{
                        if !enabled(node,library) || !archive.valid(node,library){
                            break turn.stop().await;
                        }
                    }
                    ()=thread.host.compaction()=>{
                        // A compacted host may finish without making another
                        // tool call. Offer the index as soon as it signals.
                        if !thread.host.take_compaction(){ continue; }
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
                        }
                        let result = worker.dispatch(&mut archive, &mut thread.directory, &call.name, call.input, &mut broadcast).await;
                        match result {
                            Ok(reply) => {
                                let _ = call.reply.send(reply);
                                if library.settings.import.is_some() && worker.report.status.import_complete {
                                    break turn.stop().await;
                                }
                            }
                            Err(error) => {
                                let _ = call.reply.send(Err("the organizer needs to reopen its latest checkpoint".into()));
                                if let Ok(answer) = turn.stop().await {
                                    worker.report.settle(node, library, answer).await?;
                                }
                                if !enabled(node, library) || !archive.valid(node, library) { return Ok(false); }
                                return Err(error);
                            }
                        }
                    }
                    signal=worker.feed.signal()=>{
                        let Ok(signal)=signal else{break turn.stop().await};
                        worker.feed.update(node,library,signal).await;
                        if !enabled(node,library) { continue; }
                        let letter = if archive.owner_id().is_none() {
                            worker.feed.mail.next(library, Some(&key)).await?
                        } else { None };
                        let wake = if let Some(letter) = letter {
                            letter
                        } else {
                            if library.settings.import.is_some() { continue; }
                            let Some(next) = worker.join(&key,&archive).await else { continue };
                            next
                        };
                        if !wake.valid(node, library) || !archive.valid(node,library){break turn.stop().await}
                        let letter = wake.owner.as_ref().map(|m|m.id.clone());
                        let input = if thread.host.take_compaction() {
                            let refresh = archive.refresh(&mut thread.directory);
                            format!("{refresh}\n{}",archive.accept(wake,&mut thread.directory))
                        } else { archive.accept(wake,&mut thread.directory) };
                        if turn.steer(&input).await.is_err(){
                            reusable = false;
                            let wake = archive.extract(archive.received.len()-1);
                            if let Some(source)=wake.source{worker.feed.renew(source.address.resident)}
                            if letter.is_some() { worker.feed.mail.retry(&key); }
                        } else if let Some(id)=letter {
                            super::mail::receipt(library, &key, &id, None).await?;
                        }
                    }
                }
            };
            let answer = result?;
            // Compaction and the final host notification can arrive together.
            // One fresh turn can recover a missed steer. It has a separate
            // host request and resumes at the latest acknowledged source.
            let missed = thread.host.take_compaction();
            if recovered
                || worker.report.status.import_complete && library.settings.import.is_some()
                || answer.result.is_err()
                || !missed
                || !enabled(node, library)
                || !archive.valid(node, library)
            {
                if missed {
                    thread.directory.compacted();
                }
                break answer;
            }
            worker.report.settle(node, library, answer).await?;
            if !enabled(node, library) || !archive.valid(node, library) {
                return Ok(false);
            }
            let input = archive.refresh(&mut thread.directory);
            turn = thread.host.start(&input, None).await.map_err(|_| "Codex could not resume the memory turn")?;
            recovered = true;
        };
        drop(tools);
        let finished = answer.result.clone();
        let answer_text = answer.text.clone();
        worker.report.settle(node, library, answer).await?;
        // A manual change, especially a note from the foreground, can
        // race any tool or the final response. Reopen from the committed
        // checkpoint instead of treating the cancellation as a host fault.
        if !enabled(node, library) || !archive.valid(node, library) {
            return Ok(false);
        }
        if worker.report.status.import_complete && library.settings.import.is_some() {
            return Ok(true);
        }
        finished?;
        if let Some(id) = archive.owner_id() {
            if direct.as_deref() == Some(id) {
                if answer_text.trim().is_empty() || crate::credential_shape::in_text(&answer_text) {
                    return Err("the organizer did not return a readable reply".into());
                }
                super::mail::receipt(library, &key, id, Some(&answer_text)).await?;
            }
            // An accepted steer can arrive after the model's final sampling.
            // Only an explicit reply settles mail joined to other work.
            worker.feed.mail.retry(&key);
            archive.received.retain(|r| r.wake.owner.is_none());
        }
        for event in std::mem::take(&mut archive.received) {
            if let Some(ticket) = event.wake.ticket {
                worker.tracker.save(library, &ticket.name, ticket.checkpoint).await?;
            }
        }
        thread.accessed = Instant::now();
        if reusable && archive.key() == key {
            thread.directory.committed(archive.stamps());
            self.0.insert(key, thread);
        }
        Ok(true)
    }
}

pub(super) struct Runner<'a> {
    pub node: &'a Arc<Node>,
    pub library: &'a Arc<Library>,
    pub feed: &'a mut Feed,
    pub tracker: &'a mut Tracker,
    pub imports: &'a mut super::import::Import,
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
            .and_then(|r| r.wake.ticket.as_ref().map(|t| t.checkpoint.clone()));
        let reading = work::current(self.node, self.library, self.tracker, candidate, staged);
        match tokio::time::timeout(Duration::from_secs(3), reading).await {
            Ok(Ok(Some(wake))) => {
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
