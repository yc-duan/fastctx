//! A plan revision, never ordinary conversation traffic, schedules a card.
//! Reconnecting recovers missing publications. A newer save replaces queued
//! work for that conversation, and the hub rejects obsolete publications.

use super::{
    Assignment, Link, Node, Role,
    cards::{Outcome, Previous, Worker},
    revisions::{Queue, Revision},
};
use fastctx_net::{background, link::Status, memories};
use fastctx_types::{AccountName, account_records::Changed, background::SETTINGS, plan};
use futures_util::{StreamExt, stream, stream::FuturesUnordered};
use jiff::Timestamp;
use std::collections::VecDeque;
use std::sync::Arc;
use tokio::sync::broadcast;

#[derive(Clone, PartialEq, Eq)]
struct Owner(AccountName, Timestamp, Timestamp);

fn owner(link: &Link) -> Option<Owner> {
    let Status::Online { since, .. } = link.status() else { return None };
    let view = link.view();
    if !link.view_current() || !view.background_codex || !view.conversation_plans {
        return None;
    }
    let account = view.me()?.home.as_ref()?;
    let user = view.account(account)?;
    if user.locked || !memories::private(&view, account, &view.me) {
        return None;
    }
    Some(Owner(account.clone(), user.opened, since))
}

pub(crate) fn follow(node: &Arc<Node>, link: &Arc<Link>) {
    let (worker, connection) = (node.clone(), link.clone());
    fastctx_platform::lasting::spawn(move || run(worker.clone(), connection.clone()));
}

async fn run(node: Arc<Node>, link: Arc<Link>) {
    let mut status = link.subscribe();
    let mut views = node.views.subscribe();
    let mut changes = link.record_changes();
    let mut again = crate::again::Again::default();
    let mut previous = None;
    let mut pending = Pending::default();
    while !matches!(&*status.borrow_and_update(), Status::Stopped { .. })
        && node.link_of(link.hub()).is_some_and(|l| Arc::ptr_eq(&l, &link))
    {
        let who = owner(&link);
        let selected = match &who {
            Some(Owner(account, ..)) => background::assignment(&link, account, Role::Plan).await,
            None => Ok(None),
        }
        .map(|choice| choice.filter(|a| a.here(&link)));
        let result = {
            let revision = selected.as_ref().ok().and_then(Option::as_ref).map(|a| a.version);
            let remote = selected
                .as_ref()
                .ok()
                .and_then(Option::as_ref)
                .filter(|a| a.settings.runner.via.is_some())
                .map(|a| a.settings.runner.clone());
            let endpoint =
                || remote.as_ref().and_then(|r| who.as_ref().and_then(|o| super::remote::destination(&link, &o.0, r)));
            let connected = endpoint();
            let changed_assignment = async {
                loop {
                    tokio::select! {
                        _=status.changed()=>break,
                        update=changes.recv()=>match update {
                            // An unrelated project change also refreshes the
                            // directory. The reader reconciles pending work.
                            Ok(None) if owner(&link)==who && endpoint()==connected=>{},
                            other if changed(&other,&who,revision)=>break,
                            _=>{},
                        },
                        update=views.changed()=>if update.is_err() || owner(&link)!=who{break},
                    }
                }
            };
            match selected {
                Ok(Some(duty)) => {
                    // A dropped subscription need not mean a new assignment.
                    // Only the same account, connection and configuration
                    // can resume these timers.
                    let scope = (who.clone(), duty.version, connected.clone());
                    if previous.as_ref() != Some(&scope) {
                        pending = Pending::default();
                        previous = Some(scope);
                    }
                    if remote.is_some() && connected.is_none() {
                        changed_assignment.await;
                        Ok(())
                    } else {
                        serve(&node, &link, &duty, &mut pending, changed_assignment).await
                    }
                }
                Ok(None) => {
                    previous = None;
                    pending = Pending::default();
                    changed_assignment.await;
                    Ok(())
                }
                Err(error) => Err(error),
            }
        };
        if let Err(error) = result {
            node.log.line(format_args!("plan summaries are waiting: {}", error.chars().take(160).collect::<String>()));
            tokio::select! {
                _=status.changed()=>{},
                ()=tokio::time::sleep(again.next())=>{},
            }
        } else {
            again = Default::default();
        }
    }
}

fn changed(
    update: &Result<Option<Changed>, broadcast::error::RecvError>,
    who: &Option<Owner>,
    revision: Option<u64>,
) -> bool {
    match update {
        Ok(Some(c)) => who.as_ref().is_some_and(|w| {
            c.account == w.0
                && c.metadata.kind == SETTINGS
                && c.metadata.key == Role::Plan.key()
                && (c.metadata.deleted || revision.is_none_or(|v| c.metadata.version > v))
        }),
        Ok(None) | Err(_) => true,
    }
}

async fn serve(
    node: &Arc<Node>,
    link: &Arc<Link>,
    assigned: &Assignment,
    pending: &mut Pending,
    retire: impl Future<Output = ()>,
) -> Result<(), String> {
    let worker = Worker { node, link, assigned };
    let mut recent = VecDeque::<Previous>::new();
    let mut readers = super::continuity::Readers::default();
    let mut access = link.record_changes();
    let mut listed = false;
    let mut running = FuturesUnordered::new();
    let from = assigned.settings.since;
    let account = &assigned.account.account;
    let watch = link.watch_account_records(account.clone(), plan::KIND.into())?.for_summaries(assigned.version);
    let mut events = stream::unfold(watch, |mut watch| async move {
        let event = watch.next().await;
        Some((event, watch))
    })
    .boxed();
    tokio::pin!(retire);
    let worker = &worker;
    // A slow illustration must not delay the next conversation's list.
    // At most one of each runs for this account, both using the node budget.
    let result = loop {
        if !assigned.here(link) || !link.view().conversation_plans {
            break Ok(());
        }
        let text = pending.summaries.due();
        let art = pending.drawings.due();
        let due = text.into_iter().chain(art).min();
        let expiry = readers.due();
        tokio::select! {
            biased;
            ()=&mut retire=>break Ok(()),
            finished=running.next(), if !running.is_empty()=>{
                if let Some((done,idle)) = finished {
                    if let Some(cover) = pending.finish(node, done) {
                        recent.retain(|p| p.key != cover.key);
                        recent.push_front(cover);
                        recent.truncate(64);
                    }
                    if let Some(reader)=idle {readers.remember(node,reader);}
                }
            }
            ()=async{tokio::time::sleep_until(expiry.expect("an idle reader")).await},if expiry.is_some()=>{
                readers.retire(worker);
            }
            record=access.recv(),if expiry.is_some() || !recent.is_empty()=>match record {
                Ok(Some(change)) if change.account==*account && change.metadata.deleted &&
                   matches!(change.metadata.kind.as_str(),plan::KIND|fastctx_types::owned_records::KIND)=>{
                   readers.take(&change.metadata.key);
                   recent.retain(|p|{
                       if p.key!=change.metadata.key{return true;}
                       p.cancel();
                       false
                   });
                }
                Ok(None)=>{
                    readers.retire(worker);
                    recent.retain(|p|{
                        if p.authorized(worker) {return true;}
                        p.cancel();
                        false
                    });
                }
                Ok(Some(_))=>{},
                Err(broadcast::error::RecvError::Lagged(_))=>{
                    readers=Default::default();
                    for p in recent.drain(..){p.cancel();}
                }
                Err(broadcast::error::RecvError::Closed)=>break Ok(()),
            },
            event=events.next()=>match event{
                Some(Ok(event))=>{
                    pending.summaries.take(event,from,&mut pending.drawings);
                    listed = true;
                },
                other=>break Err(other.and_then(Result::err).unwrap_or_else(||"plan listing closed".into())),
            },
            ()=async{match due{Some(at)=>tokio::time::sleep_until(at).await,None=>std::future::pending().await}}, if listed=>{
                let drawing=due!=text;
                let next=if drawing {pending.drawings.pop()} else {pending.summaries.pop()};
                let Some(next)=next else {continue};
                let previous=recent.iter().find(|p|p.key==next.head.key).cloned();
                let mut carry=if drawing {None} else {readers.take(&next.head.key)};
                running.push(async move {
                    let result=worker.publish(&next.head,drawing,previous,&mut carry).await;
                    ((drawing,next,result),carry)
                });
            },
        }
    };
    // Close both turns before another login can take over. Preserve retry
    // delays if only the listing failed, never the contents of a card.
    while let Some((done, _)) = running.next().await {
        let _ = pending.finish(node, done);
    }
    result
}

type Completed = (bool, Revision, Result<Outcome, String>);

#[derive(Default)]
struct Pending {
    summaries: Queue,
    drawings: Queue,
}

impl Pending {
    fn finish(&mut self, node: &Node, (drawing, revision, result): Completed) -> Option<Previous> {
        let queue = if drawing { &mut self.drawings } else { &mut self.summaries };
        let refreshed = queue.finish();
        match result {
            Ok(Outcome::Remember(cover)) => {
                if cover.brief.pending() {
                    self.drawings.draw(revision.head);
                }
                return Some(cover);
            }
            Ok(Outcome::Done) => {}
            Err(error) if error == super::OBSOLETE => {
                if refreshed {
                    queue.recheck(revision);
                }
            }
            Err(error) => {
                let status = if queue.retry(revision) { "is waiting to retry" } else { "stopped retrying" };
                node.log.line(format_args!("a plan summary {status}: {}", error.chars().take(140).collect::<String>()));
            }
        }
        None
    }
}
