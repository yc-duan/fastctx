//! A new Claude conversation's first turn takes a turn of its login, as
//! every turn does (`turn_slots`, `world-usage.md`): with none free, the
//! conversation is there with its first words, and its session starts once
//! one is. A mark in its directory says it waits, so a node that restarts
//! meanwhile goes on waiting rather than calling the fate of its first
//! words unknown: no session was asked for yet. The mark goes only once
//! Claude Code is asked: until then, what any wake is checked against
//! (`lifecycle::wake::check`, the account's layer among it) holds the first
//! turn back, and a start that fails before reaching Claude Code is tried
//! again later as it stands.

use std::sync::Arc;
use std::time::Duration;

use fastctx_types::ResidentId;
use fastctx_types::layout::ConversationDir;
use fastctx_types::residents::Activity;

use crate::Node;

/// The mark of a conversation whose session waits for its login's turn.
const MARK: &str = "waiting-for-its-login";

/// How often a waiting first turn asks for its login's turn again: well
/// within the time its place in line is kept unasked.
const ASK_AGAIN: Duration = Duration::from_secs(2);

/// The longest a first turn whose start failed before reaching Claude Code
/// waits before it is tried again.
const RETRY_AT_MOST: Duration = Duration::from_secs(60);

pub(super) fn mark(directory: &ConversationDir) -> std::io::Result<()> {
    fastctx_platform::publish(&directory.path().join(MARK), b"", fastctx_platform::Permissions::Private)
}

pub(super) fn marked(directory: &ConversationDir) -> bool {
    fastctx_platform::disk::is_file(directory.path().join(MARK))
}

fn unmark(directory: &ConversationDir) -> std::io::Result<()> {
    match fastctx_platform::disk::remove_file(directory.path().join(MARK)) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Refuses the first words of `id`, which never went to Claude Code: its
/// conversation was sealed, or its work stopped, as they waited. The mark
/// goes with them once every one of them stands refused. Whether all did.
async fn refuse_first(node: &Arc<Node>, id: &ResidentId, refusal: fastctx_types::ipc::Failure) -> bool {
    let directory = node.world.conversation(id);
    let first = {
        let directory = directory.clone();
        fastctx_platform::task::blocking(move || {
            crate::inbox::those(&directory, |input| input.state == fastctx_types::residents::PendingState::Waking)
        })
        .await
    };
    let mut whole = true;
    match first {
        Ok(first) => {
            for input in first {
                if let Err(failure) =
                    crate::lifecycle::refused::reject(node, id, &input.delivery.id, refusal.clone()).await
                    && !crate::lifecycle::refused::reported(&failure)
                {
                    node.log.line(format_args!("refusing {id}'s first words: {}", failure.message));
                    // Kept refused and no longer waiting, what follows a
                    // refusal may be undone still: made good by a sweep.
                    node.risk.refuse_again(id, &input.delivery.id);
                    whole = false;
                }
            }
        }
        Err(error) => {
            node.log.line(format_args!("reading {id}'s first words: {error}"));
            whole = false;
        }
    }
    if !whole {
        return false;
    }
    if let Err(error) = unmark(&directory) {
        node.log.line(format_args!("{id} no longer waits for its login: {error}"));
        return false;
    }
    true
}

/// Waits for a turn of `id`'s login, then starts its session with its first
/// words. A conversation deleted meanwhile is let go.
pub(super) fn wait(node: &Arc<Node>, id: ResidentId) {
    let node = node.clone();
    fastctx_platform::lasting::spawn(move || {
        let (node, id) = (node.clone(), id.clone());
        async move {
            node.ready_for(&id).await;
            let directory = node.world.conversation(&id);
            let mut again = ASK_AGAIN;
            loop {
                match node.residents.takes(&id) {
                    crate::residents::Takes::Now => {}
                    // A deletion under way may yet leave it as it was: it waits on.
                    crate::residents::Takes::Later => {
                        tokio::time::sleep(ASK_AGAIN).await;
                        continue;
                    }
                    crate::residents::Takes::Never => {
                        // Sealed, or its work stopped, before its session was
                        // asked for: its first words never go, and are refused.
                        // Refused again a while later where some could not be.
                        if let Err(refusal) = node.residents.active(&id)
                            && refusal.is_refused()
                            && !refuse_first(&node, &id, refusal).await
                        {
                            tokio::time::sleep(ASK_AGAIN).await;
                            continue;
                        }
                        return;
                    }
                }
                let Some((about, _)) = node.residents.about(&id) else { return };
                // Busy in line, where making it idle failed before, holds no turn
                // of its login: it is made idle again, as often as it takes,
                // before it waits for anything (codex-87c8bbd9's eighth look).
                idle_again(&node, &id);
                // Held back as any wake is: while its account is in Connect, its
                // home is away, its assistance or its project's access does not
                // hold; and while it may not be started as it was born, before it
                // takes a turn of its login (codex-87c8bbd9).
                if crate::lifecycle::wake::check(&node, &id, &about).await.is_err()
                    || crate::assists::host::kept(&node, &id)
                        .and_then(|isolated| crate::assists::may_still_start(&node, &about, isolated))
                        .is_err()
                {
                    tokio::time::sleep(ASK_AGAIN).await;
                    continue;
                }
                // Its first session started by an assistance holds off that
                // assistance's closing for good until it was asked and answered
                // (`purges::permit`); one closed already is not started.
                let Ok(_permit) = crate::purges::permit(&node, about.born_as.as_deref().unwrap_or_default()) else {
                    tokio::time::sleep(ASK_AGAIN).await;
                    continue;
                };
                if crate::turn_slots::admit(&node, &id, &about).is_err() {
                    tokio::time::sleep(ASK_AGAIN).await;
                    continue;
                }
                let prepared = match super::prepare_launch(&node, &id).await {
                    Ok(prepared) => prepared,
                    Err(failure) => {
                        // The turn of its login it took goes to the next meanwhile.
                        crate::turn_slots::unstarted(&node, &id, &about);
                        node.log.line(format_args!(
                            "preparing {id}'s first turn, which waited for its login; tried again in {} s: {}",
                            again.as_secs(),
                            failure.message
                        ));
                        tokio::time::sleep(again).await;
                        again = (again * 2).min(RETRY_AT_MOST);
                        continue;
                    }
                };
                let started = node
                    .residents
                    .change_now(&node.world, &id, |now| {
                        now.activity = Activity::Busy;
                        now.since = jiff::Timestamp::now();
                    })
                    .and_then(|()| {
                        // Still in line, it is not busy: idle again, as it waits
                        // (codex-87c8bbd9's seventh look).
                        unmark(&directory).inspect_err(|_| idle_again(&node, &id))
                    });
                if let Err(error) = started {
                    crate::turn_slots::unstarted(&node, &id, &about);
                    node.log.line(format_args!(
                        "starting {id}'s first turn, which waited for its login; tried again: {error}"
                    ));
                    tokio::time::sleep(again).await;
                    again = (again * 2).min(RETRY_AT_MOST);
                    continue;
                }
                // Claude Code is asked from here: what comes of it is settled
                // with the first words, as for any new conversation.
                if let Err(failure) = super::begin_launch(&node, &id, prepared).await {
                    node.log
                        .line(format_args!("starting {id}'s session, which waited for its login: {}", failure.message));
                }
                return;
            }
        }
    });
}

/// A first turn still in line made idle again, as one waiting for its login
/// is: one marked Busy holds no turn of its login, nothing being asked of
/// Claude Code.
pub(super) fn idle_again(node: &Arc<Node>, id: &ResidentId) {
    if !node.residents.now(id).is_some_and(|now| now.activity == Activity::Busy && now.turn.is_none()) {
        return;
    }
    let idle = node.residents.change_now(&node.world, id, |now| {
        if now.activity == Activity::Busy && now.turn.is_none() {
            now.activity = Activity::Idle;
            now.since = jiff::Timestamp::now();
        }
    });
    if let Err(error) = idle {
        node.log.line(format_args!("letting {id}'s first turn wait idle: {error}"));
    }
}
