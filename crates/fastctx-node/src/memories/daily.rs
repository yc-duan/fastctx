//! A single subscription routes notifications to independent project
//! contexts. The dispatcher is the only writer of account-wide activity.
use super::{
    Library, Node,
    agent::{Pool, Runner},
    feed::Feed,
    import::Import,
    progress::Tracker,
    report::Report,
    work::{self, Wake},
    worker::{Assignment, enabled},
};
use fastctx_types::memories::{Activity, Stage, WorkSource, problems};
use futures_util::{StreamExt, stream::FuturesUnordered};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
    time::Duration,
};
use tokio::{
    sync::{mpsc, watch},
    time::Instant,
};

struct Active {
    source: WorkSource,
    mail: watch::Sender<()>,
}

struct Retry {
    failures: u8,
    at: Option<Instant>,
}

async fn candidate(
    node: &Arc<Node>,
    library: &Arc<Library>,
    feed: &mut Feed,
    tracker: &mut Tracker,
    blocked: &BTreeSet<String>,
) -> Result<Option<Wake>, String> {
    while let Some(key) = feed.mail.available(blocked) {
        if let Some(wake) = feed.mail.next(library, Some(&key), true).await? {
            return Ok(Some(wake));
        }
    }
    while let Some(candidate) = feed.matching(|s| !blocked.contains(s)) {
        let source = candidate.source.clone();
        match work::current(node, library, tracker, candidate, None).await {
            Ok(Some(wake)) => return Ok(Some(wake)),
            Ok(None) => feed.done(&source, false),
            Err(_) => feed.defer(&source),
        }
    }
    Ok(None)
}

async fn run(
    node: &Arc<Node>,
    library: &Arc<Library>,
    mut pool: Pool,
    mut feed: Feed,
    change: Wake,
    tx: mpsc::Sender<Activity>,
) -> (String, Pool, Report, Result<bool, String>) {
    let mut report = Report::child(tx);
    let key = change.key().to_owned();
    let mut tracker = Tracker::default();
    let mut imports = Import::default();
    let mut runner = Runner {
        node,
        library,
        selected: None,
        feed: &mut feed,
        tracker: &mut tracker,
        imports: &mut imports,
        report: &mut report,
    };
    let result = pool.process(&mut runner, change).await;
    (key, pool, report, result)
}

pub(super) async fn serve(
    node: &Arc<Node>,
    library: &Arc<Library>,
    selected: &mut Assignment,
    report: &mut Report,
) -> Result<(), String> {
    let mut clock = super::dream::Clock::open(library).await?;
    // A previous runner may already have handed the entire account to
    // Dream. Wait before opening any ordinary source subscriptions.
    if clock.paused(library, selected).await? {
        return Ok(());
    }
    let mut feed = Feed::open(node, library, false).await?;
    let mut pool = Pool::default();
    let mut format = super::upgrade::Upgrade::default();
    let mut tracker = Tracker::default();
    let mut active = BTreeMap::<String, Active>::new();
    let mut retry = BTreeMap::<String, Retry>::new();
    let (tx, mut rx) = mpsc::channel(32);
    let mut tasks = FuturesUnordered::new();
    let mut dirty = !report.status.can_message
        || !report.status.can_suggest
        || report.status.settings != library.revision
        || report.status.stage != Stage::Ready;
    report.status.awaiting_completion = false;
    while library.current(node) && library.runner() {
        if tasks.is_empty() && clock.paused(library, selected).await? {
            return Ok(());
        }
        pool.expire(library);
        let now = Instant::now();
        for (key, item) in &mut retry {
            if item.at.is_some_and(|t| t <= now) {
                item.at = None;
                if feed.mail.known(key) {
                    feed.mail.retry(key);
                }
                for id in feed
                    .sources
                    .values()
                    .filter(|s| s.key() == key)
                    .map(|s| s.address.resident.clone())
                    .collect::<Vec<_>>()
                {
                    feed.renew(id);
                }
            }
        }
        // Scope serialization protects a conversation from being submitted
        // twice, while unrelated projects can progress during a long read.
        while tasks.len() < 4 {
            let blocked = active
                .keys()
                .chain(
                    retry
                        .iter()
                        .filter(|(_, r)| r.at.is_some() || r.failures >= problems::MAX_FAILURES)
                        .map(|(k, _)| k),
                )
                .cloned()
                .collect();
            let Some(wake) = candidate(node, library, &mut feed, &mut tracker, &blocked).await? else {
                break;
            };
            if !enabled(node, library, wake.key()) {
                if !library.current(node) {
                    return Ok(());
                }
                let key = wake.key().to_owned();
                retry.insert(key, Retry { failures: 0, at: Some(Instant::now() + Duration::from_secs(60)) });
                report.status.problem = Some(problems::WORKBENCH.into());
                dirty = true;
                continue;
            }
            let key = wake.key().to_owned();
            let (local, mail) = feed.branch(&key);
            let source = wake.activity();
            active.insert(key.clone(), Active { source, mail });
            tasks.push(Box::pin(run(node, library, pool.take(&key), local, wake, tx.clone())));
            dirty = true;
        }
        let pending = feed.len() as u32;
        if dirty || report.status.pending != pending {
            report.status.pending = pending;
            report.status.active_agents = active.values().map(|a| a.source.clone()).collect();
            report.status.active = report.status.active_agents.first().cloned();
            report.status.work = None;
            report.status.failures = retry.values().map(|r| r.failures).max().unwrap_or(0);
            let next = retry.values().filter_map(|r| r.at).min();
            report.status.retry = next.map(|at| {
                jiff::Timestamp::now()
                    + jiff::SignedDuration::from_secs(at.saturating_duration_since(Instant::now()).as_secs() as i64)
            });
            let stage = if !active.is_empty() {
                Stage::Running
            } else if retry.is_empty() {
                Stage::Ready
            } else if retry.values().all(|r| r.failures == 0) {
                Stage::Waiting
            } else {
                Stage::Failed
            };
            if retry.is_empty() {
                report.status.problem = None;
            }
            if let Err(error) = report.save(library, stage).await {
                if error.contains("paused for Dream") {
                    return Ok(());
                }
                return Err(error);
            }
            dirty = false;
        }
        if tasks.is_empty() && format.step(node, library, report).await? {
            dirty = true;
            // A queued notice should be considered before another page.
            if let Some(signal) = futures_util::FutureExt::now_or_never(feed.signal()) {
                feed.update(node, library, signal?).await;
            }
            continue;
        }
        // Every currently available conversation and letter was considered
        // above. Only a genuinely empty dispatcher can surrender admission.
        if tasks.is_empty() && library.coordinator() && clock.yield_if_due(library).await? {
            return Ok(());
        }
        let until = retry.values().filter_map(|r| r.at).min().map(|t| t.saturating_duration_since(Instant::now()));
        let until = until.into_iter().chain(format.wake().filter(|_| tasks.is_empty())).min();
        let sleep = match (until, pool.timeout()) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        tokio::select! {
            ()=clock.wait(tasks.is_empty() && library.coordinator())=>{clock.refresh(library).await?;}
            changed=selected.changed()=>{
                if changed.is_err() || !library.current(node) || !library.runner() {return Ok(());}
            }
            ()=async {if let Some(delay)=sleep {tokio::time::sleep(delay).await} else {std::future::pending().await}}=>{}
            result=feed.signal()=>{
                feed.update(node,library,result?).await;
                for (key,job) in &active {
                    if feed.mail.forward(key) {job.mail.send_replace(());}
                }
            }
            Some(activity)=rx.recv()=>{report.activity(activity);dirty=true;}
            Some((key,finished,usage,result))=tasks.next(),if !tasks.is_empty()=>{
                active.remove(&key);
                report.include(&usage);
                while let Ok(activity)=rx.try_recv(){report.activity(activity);}
                tracker=Tracker::default();
                if feed.mail.known(&key) {feed.mail.retry(&key);}
                match result {
                    Ok(true)=>{
                        pool.keep(finished);
                        report.completed();
                        retry.remove(&key);
                    }
                    Ok(false)=>{
                        retry.insert(key,Retry{at:Some(Instant::now()+Duration::from_secs(1)),failures:0});
                    }
                    Err(error)=>{
                        node.log.line(format_args!("memory organizer stopped: {}",error.chars().take(200).collect::<String>()));
                        if matches!(error.as_str(),problems::BUSY|problems::WORKBENCH|problems::LIMIT) {
                            let (why, delay) = match error.as_str() {
                                problems::BUSY => (problems::BUSY, 15),
                                problems::LIMIT => (problems::LIMIT, 300),
                                _ => (problems::WORKBENCH, 60),
                            };
                            report.status.problem = Some(why.into());
                            retry.insert(key, Retry { failures:0, at:Some(Instant::now()+Duration::from_secs(delay)) });
                            dirty=true;
                            continue;
                        }
                        report.status.problem=Some(problems::UNFINISHED.into());
                        let count=retry.get(&key).map_or(1,|r|r.failures.saturating_add(1));
                        let at=(count<problems::MAX_FAILURES).then(||Instant::now()+Duration::from_secs(300));
                        retry.insert(key,Retry{failures:count,at});
                    }
                }
                dirty=true;
            }
        }
    }
    Ok(())
}
