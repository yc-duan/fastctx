//! A conversation's collaboration as the node keeps it while someone follows
//! it (`session::Watched::Collaboration`): read once, then kept by what
//! happens. The conversation's events fold into its native agents, the
//! residents' changes tell how it stands, and each colleague is followed
//! where it lives. What several follow is kept once for them all, and only
//! while one does.

mod branch;
mod elsewhere;
mod tree;

use crate::Node;
use fastctx_net::watch_queue;
use fastctx_types::{
    ResidentId,
    access::{Acting, Written},
    collaboration::{Follow, Tree},
    ipc::Failure,
    session::Watched,
};
use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
use tokio::sync::{Notify, OwnedSemaphorePermit, Semaphore, watch};

/// How long after a change the collaboration is worked out again, gathering
/// the changes that come with it: an agent at work tells many a second.
const SETTLE: Duration = Duration::from_millis(250);

/// How long a collaboration of this machine is still kept after the last
/// who followed it left: an interface that opens the same panel again, or
/// joins again after its connection broke, finds it as it stands, with
/// nothing read again. Its keeper goes on asking whether it may be seen.
const LINGER: Duration = Duration::from_secs(60);

/// How many whole histories are read for collaborations at once. Each is
/// several times its size in memory while it is read and folded, and a
/// conversation that asked many colleagues follows them all together
/// (2026-11-15: thirty-seven read at once took a node from 0.8 GB to 2.1).
const READS: usize = 2;

/// What those who follow a collaboration are told: the latest tree, or why
/// it can no longer be followed.
#[derive(Clone)]
pub(crate) enum Told {
    Tree { version: u64, tree: Arc<Tree> },
    Ended(Failure),
}

type Sender = Arc<watch::Sender<Option<Told>>>;
pub(crate) type Following = watch::Receiver<Option<Told>>;

/// The collaborations followed from this node, by what is followed and as
/// whom.
pub(crate) struct Followed {
    kept: fastctx_platform::sync::Mutex<HashMap<String, Kept>>,
    /// The version of the latest tree told, higher with each.
    version: AtomicU64,
    /// The turns of the whole histories read for them (`READS`).
    reads: Arc<Semaphore>,
}

impl Default for Followed {
    fn default() -> Self {
        Self { kept: Default::default(), version: AtomicU64::default(), reads: Arc::new(Semaphore::new(READS)) }
    }
}

/// One collaboration kept: what those who follow it are told, and the word
/// to its keeper that one came to follow it.
struct Kept {
    told: Sender,
    came: Arc<Notify>,
}

/// A whole history's turn to be read for a collaboration, held until what
/// was read of it has been folded and let go.
pub(crate) type Turn = OwnedSemaphorePermit;

pub(crate) async fn turn(node: &Node) -> Turn {
    node.collaboration_followed.reads.clone().acquire_owned().await.expect("never closed")
}

/// What one keeper keeps: `id`'s collaboration as `acting` sees it, on
/// `machine` when it is not this one.
#[derive(Clone)]
struct Key {
    id: ResidentId,
    machine: Option<Written>,
    follow: Follow,
    acting: Acting,
}

impl Key {
    fn name(&self) -> String {
        serde_json::to_string(&(&self.id, &self.machine, self.follow, &self.acting)).expect("plain values")
    }
}

/// Follows `id`'s collaboration as `acting` sees it, on `machine` when it
/// lives elsewhere: what is told comes on the returned receiver, nothing
/// until the first tree is worked out. What was told already counts as a
/// change, so its first `changed` returns at once.
pub(crate) fn follow(
    node: &Arc<Node>,
    id: &ResidentId,
    machine: Option<Written>,
    follow: Follow,
    acting: &Acting,
) -> Following {
    let key = Key { id: id.clone(), machine, follow, acting: acting.clone() };
    let name = key.name();
    let mut kept = node.collaboration_followed.kept.lock();
    let mut following = match kept.get(&name) {
        Some(kept) => {
            let following = kept.told.subscribe();
            kept.came.notify_one();
            following
        }
        None => {
            let (told, following) = watch::channel(None);
            let (told, came) = (Arc::new(told), Arc::new(Notify::new()));
            kept.insert(name.clone(), Kept { told: told.clone(), came: came.clone() });
            let node = node.clone();
            fastctx_platform::lasting::spawn(move || {
                keep(node.clone(), key.clone(), name.clone(), told.clone(), came.clone())
            });
            following
        }
    };
    following.mark_changed();
    following
}

/// Keeps a collaboration for as long as one follows it and a while after
/// (`LINGER`), or until it can no longer be followed.
async fn keep(node: Arc<Node>, key: Key, name: String, told: Sender, came: Arc<Notify>) {
    let what = match (&key.machine, key.follow) {
        (None, Follow::Tree) => format!("{}'s collaboration", key.id),
        (None, Follow::Branch) => format!("{}'s own collaboration", key.id),
        (Some(machine), _) => format!("{}'s collaboration on {machine}", key.id),
    };
    let started = std::time::Instant::now();
    node.log.line(format_args!("following {what}"));
    loop {
        // One followed on another machine is not kept on: whether this
        // device may still see it is asked again each time it is followed.
        let linger = if key.machine.is_none() { LINGER } else { Duration::ZERO };
        let ended = while_followed(work(&node, &key, &told), &told, &came, linger).await;
        let lasted = crate::talk::lasted(started);
        match &ended {
            Some(failure) => {
                node.log.line(format_args!("stopped following {what} after {lasted}: {}", failure.message))
            }
            None => node.log.line(format_args!("stopped following {what} after {lasted}: no one follows it")),
        }
        let mut kept = node.collaboration_followed.kept.lock();
        match ended {
            Some(failure) => {
                told.send_replace(Some(Told::Ended(failure)));
            }
            // One came to follow it as the last one left.
            None if told.receiver_count() > 0 => continue,
            None => {}
        }
        if kept.get(&name).is_some_and(|current| Arc::ptr_eq(&current.told, &told)) {
            kept.remove(&name);
        }
        return;
    }
}

/// Runs `working` while one follows what `told` tells and for `linger` after
/// the last one left: its failure when it ends by itself, none when no one
/// came back in that time.
async fn while_followed(
    working: impl Future<Output = Failure>,
    told: &Sender,
    came: &Notify,
    linger: Duration,
) -> Option<Failure> {
    tokio::pin!(working);
    loop {
        tokio::select! {
            failure = &mut working => return Some(failure),
            () = told.closed() => {}
        }
        tokio::select! {
            failure = &mut working => return Some(failure),
            () = came.notified() => continue,
            () = tokio::time::sleep(linger) => {}
        }
        if told.receiver_count() == 0 {
            return None;
        }
    }
}

async fn work(node: &Arc<Node>, key: &Key, told: &Sender) -> Failure {
    match (&key.machine, key.follow) {
        (None, Follow::Branch) => branch::keep(node, &key.id, &key.acting, told).await,
        (None, Follow::Tree) => tree::keep(node, &key.id, &key.acting, told).await,
        (Some(machine), follow) => elsewhere::keep(node, &key.id, machine, follow, &key.acting, told).await,
    }
}

/// Tells those who follow `tree`, when it is not what they were told last.
fn tell(node: &Node, told: &Sender, tree: Tree) {
    told.send_if_modified(|current| {
        if matches!(current, Some(Told::Tree { tree: last, .. }) if **last == tree) {
            return false;
        }
        let version = node.collaboration_followed.version.fetch_add(1, Ordering::Relaxed) + 1;
        *current = Some(Told::Tree { version, tree: Arc::new(tree) });
        true
    });
}

/// The failure that ends a keeper as the node stops.
fn stopping() -> Failure {
    Failure::new("the node is stopping")
}

/// Watches a conversation's collaboration on any machine for the user here
/// (`Call::Watch::collaboration`): the tree, then again each time it
/// changes, until the watch is dropped or the collaboration can no longer
/// be followed.
pub(crate) async fn watch(
    node: &Arc<Node>,
    acting: &Acting,
    resident: ResidentId,
    machine: Option<Written>,
) -> Result<watch_queue::Receiver<Result<Watched, Failure>>, Failure> {
    let here = machine.is_none() && node.residents.about(&resident).is_some();
    let elsewhere = match machine {
        _ if here => None,
        Some(machine) if node.is_here(&machine) => None,
        Some(machine) => Some(machine),
        None => Some(crate::talk::locate_as(node, acting, &resident).await?).filter(|machine| !node.is_here(machine)),
    };
    let mut following = follow(node, &resident, elsewhere, Follow::Tree, acting);
    let (sender, receiver) = watch_queue::channel(|piece: &Result<Watched, Failure>| match piece {
        Ok(piece) => watch_queue::watched_size(piece),
        Err(error) => (error.message.len(), None),
    });
    // Said in the log as a machine's watch is (`serve`): which watches come
    // and go, and how soon, shows what the keepers above are kept for.
    let (watching, what, opened) =
        (node.clone(), format!("a watch here of {resident}'s collaboration"), std::time::Instant::now());
    node.log.line(format_args!("{what} opened"));
    fastctx_platform::task::spawn(async move {
        let why = loop {
            tokio::select! {
                changed = following.changed() => if changed.is_err() { break "its keeper went" },
                () = sender.closed() => break "the watcher left",
            }
            let told = following.borrow_and_update().clone();
            match told {
                Some(Told::Tree { version, tree }) => {
                    let tree = Box::new(Arc::unwrap_or_clone(tree));
                    if sender.send(Ok(Watched::Collaboration { version, tree })).is_err() {
                        break "the watcher left";
                    }
                }
                Some(Told::Ended(failure)) => {
                    let _ = sender.send(Err(failure));
                    break "it can no longer be followed";
                }
                None => {}
            }
        };
        watching.log.line(format_args!("{what} ended after {}: {why}", crate::talk::lasted(opened)));
    });
    Ok(receiver)
}

/// The next tree `following` tells after what was seen of it: `Err` when the
/// collaboration can no longer be followed, `None` when its keeper went
/// with the node.
pub(crate) async fn next(following: &mut Following) -> Option<Result<(u64, Tree), Failure>> {
    loop {
        following.changed().await.ok()?;
        let told = following.borrow_and_update().clone();
        match told {
            Some(Told::Tree { version, tree }) => return Some(Ok((version, Arc::unwrap_or_clone(tree)))),
            Some(Told::Ended(failure)) => return Some(Err(failure)),
            None => {}
        }
    }
}

/// Hands the collaboration of a conversation of this machine to whoever
/// asked through `link`, over `stream`, until they close it: each tree,
/// signed here, as it changes.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn serve(
    node: &Arc<Node>,
    asker: &crate::admission::Asker,
    link: &Arc<fastctx_net::link::Link>,
    from: &fastctx_types::MachineName,
    resident: ResidentId,
    watch: u64,
    follow: Follow,
    mut stream: fastctx_net::data::Stream,
) -> Result<fastctx_types::remote::RemoteReply, Failure> {
    let what = format!("{from}'s watch of {resident}'s collaboration");
    let started = std::time::Instant::now();
    let ended = |why: &str| {
        node.log.line(format_args!("{what} ended after {}: {why}", crate::talk::lasted(started)));
        Ok(fastctx_types::remote::RemoteReply::Watched)
    };
    let acting = Acting::one(asker.hub.clone(), asker.account.clone());
    let mut following = self::follow(node, &resident, None, follow, &acting);
    node.log.line(format_args!("{what} opened"));
    let mut n = 0;
    loop {
        let told = tokio::select! {
            told = next(&mut following) => told,
            why = stream.ended() => return ended(why.as_deref().unwrap_or("it closed the watch")),
        };
        match told {
            Some(Ok((version, tree))) => {
                let watched = Watched::Collaboration { version, tree: Box::new(tree) };
                let piece = crate::talk::Piece { watch, n, watched };
                let signed = link.sign(fastctx_net::sign::Domain::Event, &piece);
                if let Err(why) = fastctx_net::watch_stream::send(&mut stream, &signed).await {
                    return ended(&format!("sending: {why}"));
                }
                n += 1;
            }
            Some(Err(failure)) => {
                // Closed rather than dropped, so the watcher waits for the
                // answer that says why.
                stream.close().await;
                return Err(failure);
            }
            None => return ended("the node stopped"),
        }
    }
}

#[cfg(test)]
mod lingering {
    use super::*;

    fn told() -> (Sender, Following) {
        let (told, following) = watch::channel(None);
        (Arc::new(told), following)
    }

    /// Kept while one follows it and through the linger after the last one
    /// left; one who comes back in that time finds the same work going on,
    /// and with no one back it ends.
    #[tokio::test]
    async fn kept_a_while_after_the_last_one_left() {
        let (told, following) = told();
        let came = Notify::new();
        let kept = while_followed(std::future::pending::<Failure>(), &told, &came, Duration::from_millis(200));
        tokio::pin!(kept);
        assert!(tokio::time::timeout(Duration::from_millis(50), &mut kept).await.is_err());
        drop(following);
        assert!(tokio::time::timeout(Duration::from_millis(50), &mut kept).await.is_err());
        let again = told.subscribe();
        came.notify_one();
        assert!(tokio::time::timeout(Duration::from_millis(400), &mut kept).await.is_err());
        drop(again);
        assert!(
            tokio::time::timeout(Duration::from_secs(5), &mut kept).await.expect("ends after the linger").is_none()
        );
    }

    #[tokio::test]
    async fn ends_with_its_work() {
        let (told, _following) = told();
        let ended =
            while_followed(async { Failure::new("gone") }, &told, &Notify::new(), Duration::from_secs(60)).await;
        assert_eq!(ended.map(|failure| failure.message), Some("gone".to_string()));
    }
}
