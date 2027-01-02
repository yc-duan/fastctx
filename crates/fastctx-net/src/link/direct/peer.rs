//! One direct link: dialing it and keeping it, and everything that passes
//! on it until it ends. Either end calls the other over it, answers the
//! other's calls, and sends a heartbeat; three heartbeats unanswered and it
//! is taken for dead, as the line to the hub is.

use fastctx_platform::sync::Mutex;
use std::net::SocketAddr;
use std::sync::Arc;

use fastctx_types::access::Purpose;
use fastctx_types::{AccountName, MachineName};
use futures_util::{SinkExt as _, StreamExt as _};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::Message as WsMessage;

use super::super::{CallEvent, CallOn, Inner};
use crate::again::{STABLE, backoff};
use crate::directory::View;
use crate::peer::{self, Frame, Intent};
use crate::sign::{Domain, PublicKey};
use crate::transport::Socket;
use crate::wire::{CallStatus, HEARTBEAT, SILENCE};

/// The most frames that wait for a direct link's writer, and the most
/// bytes of them: past that the other machine takes nothing, and the link
/// ends (`crate::queue`).
const QUEUED: usize = 8192;
const QUEUED_BYTES: usize = 64 * 1024 * 1024;
/// What a person waits on (a stop, words, a control, short answers) goes
/// ahead of what is queued, as far as this much; past it, with the rest.
const SOON: usize = 1024;
const SOON_BYTES: usize = 4 * 1024 * 1024;

/// A frame for the writer, as it is written; and whom to tell once it is.
pub(crate) struct Queued {
    bytes: Vec<u8>,
    written: Option<oneshot::Sender<()>>,
}

/// One live direct link.
pub(crate) struct PeerConn {
    pub name: MachineName,
    /// The key it proved it holds.
    pub key: PublicKey,
    /// Tells this link apart from earlier and later ones with the same
    /// machine.
    pub generation: u64,
    /// Whether this machine dialed it; that end dials the data connections
    /// that go with calls over it.
    pub dialed: bool,
    /// Where the other machine was reached, when this one dialed it.
    pub at: Vec<SocketAddr>,
    /// Whether the other machine reads `Frame::Cancel`.
    pub cancels: bool,
    /// Frames for the writer, as they are written.
    out: crate::queue::Sender<Queued>,
    /// Frames a person waits on, written ahead of what waits in `out`.
    soon: crate::queue::Sender<Queued>,
    /// Heartbeats and their answers, written ahead of what waits in `out`:
    /// one every few seconds each way, so this way needs no bound.
    first: mpsc::Sender<Queued>,
    ms: Mutex<Option<u32>>,
    closed: watch::Sender<Option<String>>,
}

impl PeerConn {
    fn new(
        name: MachineName,
        key: PublicKey,
        dialed: bool,
        at: Vec<SocketAddr>,
        cancels: bool,
    ) -> (Arc<Self>, Writing) {
        let (out, frames) = crate::queue::bounded(QUEUED, QUEUED_BYTES, "direct.outgoing");
        let (soon, soons) = crate::queue::bounded(SOON, SOON_BYTES, "direct.outgoing.soon");
        let (first, firsts) = mpsc::channel(8);
        let (closed, _) = watch::channel(None);
        let conn = Self {
            name,
            key,
            generation: super::super::ways::connection_number(),
            dialed,
            at,
            cancels,
            out,
            soon,
            first,
            ms: Mutex::new(None),
            closed,
        };
        (Arc::new(conn), Writing { frames, soons, firsts, soon_run: 0 })
    }

    /// Sends what a person waits on ahead of what is queued; when that way
    /// is full, with the rest. Whether it went the soon way.
    pub fn send_soon(&self, frame: Frame) -> Result<bool, ()> {
        let bytes = peer::encode(&frame);
        let size = bytes.len();
        match self.soon.try_send(Queued { bytes, written: None }, size) {
            Ok(()) => Ok(true),
            Err(queued) => self.out.send(queued, size).map(|()| false).map_err(|_| ()),
        }
    }

    /// `write`, ahead of what is queued when the frame is short.
    pub async fn write_soon(&self, frame: Frame) -> Result<(), String> {
        let bytes = peer::encode(&frame);
        if bytes.len() > crate::link::outgoing::SOON_ANSWER {
            return self.write(frame).await;
        }
        let (written, received) = oneshot::channel();
        let size = bytes.len();
        if let Err(queued) = self.soon.try_send(Queued { bytes, written: Some(written) }, size) {
            self.out.send(queued, size).map_err(|_| "the direct link ended before the frame was queued".to_string())?;
        }
        received.await.map_err(|_| "the direct link ended before the frame was written".to_string())
    }

    pub fn send(&self, frame: Frame) -> Result<(), ()> {
        self.queue(&frame, None)
    }

    /// Sends `frame` and waits until it is written: an answer holds what it
    /// holds here until it has gone, not only until it is queued.
    pub async fn write(&self, frame: Frame) -> Result<(), String> {
        let (written, received) = oneshot::channel();
        self.queue(&frame, Some(written))
            .map_err(|()| "the direct link ended before the frame was queued".to_string())?;
        received.await.map_err(|_| "the direct link ended before the frame was written".to_string())
    }

    fn queue(&self, frame: &Frame, written: Option<oneshot::Sender<()>>) -> Result<(), ()> {
        let bytes = peer::encode(frame);
        let size = bytes.len();
        self.out.send(Queued { bytes, written }, size).map_err(|_| ())
    }

    /// Sends a heartbeat or its answer ahead of everything queued.
    fn send_first(&self, frame: Frame) -> Result<(), ()> {
        match self.first.try_send(Queued { bytes: peer::encode(&frame), written: None }) {
            // Every pending pulse reports liveness. The next one includes
            // newer byte counts even if this one was coalesced.
            Ok(()) | Err(mpsc::error::TrySendError::Full(_)) => Ok(()),
            Err(mpsc::error::TrySendError::Closed(_)) => Err(()),
        }
    }

    /// The round trip as last measured.
    pub fn ms(&self) -> Option<u32> {
        *self.ms.lock()
    }

    pub(crate) fn is_open(&self) -> bool {
        self.closed.borrow().is_none()
    }

    /// Ends the link, saying why.
    pub fn close(&self, reason: String) {
        self.closed.send_if_modified(|closed| {
            if closed.is_some() {
                return false;
            }
            *closed = Some(reason);
            true
        });
    }

    /// Resolves once the link ended, with why.
    pub async fn ended(&self) -> String {
        let mut closed = self.closed.subscribe();
        loop {
            if let Some(reason) = closed.borrow_and_update().clone() {
                return reason;
            }
            if closed.changed().await.is_err() {
                return "the link ended".to_string();
            }
        }
    }

    pub fn on(&self) -> CallOn {
        CallOn::Peer(self.name.clone(), self.generation)
    }
}

/// The writer's end of a direct link: heartbeats first, then what a person
/// waits on, then the rest in the order queued.
pub(crate) struct Writing {
    frames: crate::queue::Receiver<Queued>,
    soons: crate::queue::Receiver<Queued>,
    firsts: mpsc::Receiver<Queued>,
    /// Frames the soon way took in a row: past `SOON_RUN`, a queued one goes.
    soon_run: usize,
}

impl Writing {
    async fn recv(&mut self) -> Option<Queued> {
        if let Ok(first) = self.firsts.try_recv() {
            return Some(first);
        }
        if self.soon_run >= crate::link::outgoing::SOON_RUN
            && let Some(frame) = self.frames.try_recv()
        {
            self.soon_run = 0;
            return Some(frame);
        }
        tokio::select! {
            biased;
            Some(frame) = self.firsts.recv() => Some(frame),
            Some(frame) = self.soons.recv() => {
                self.soon_run += 1;
                Some(frame)
            }
            frame = self.frames.recv() => {
                self.soon_run = 0;
                frame
            }
        }
    }
}

/// A call another machine made over a direct link, while this one answers
/// it: what it was allowed under, and how to cut it when that is taken back.
pub(crate) struct Answering {
    conn: std::sync::Weak<PeerConn>,
    id: u64,
    account: AccountName,
    purpose: Purpose,
    cut: watch::Sender<Option<String>>,
}

/// Keeps a call being answered in the register until it is answered.
pub(crate) struct AnsweringGuard {
    inner: std::sync::Weak<Inner>,
    key: u64,
    /// Says why, when the call is cut.
    pub cut: watch::Receiver<Option<String>>,
}

impl AnsweringGuard {
    /// Whether the call's answer is still to be sent: it was not cut.
    pub fn wanted(&self) -> bool {
        self.cut.borrow().is_none()
    }
}

impl Drop for AnsweringGuard {
    fn drop(&mut self) {
        if let Some(inner) = self.inner.upgrade() {
            inner.direct.answering.lock().remove(&self.key);
        }
    }
}

impl Inner {
    /// Registers the call `id` that `conn`'s machine made for `account` and
    /// `purpose`, while this machine answers it.
    pub(crate) fn answering(
        self: &Arc<Self>,
        conn: &Arc<PeerConn>,
        id: u64,
        account: AccountName,
        purpose: Purpose,
    ) -> AnsweringGuard {
        let key = self.next_id();
        let (cut, receiver) = watch::channel(None);
        let answering = Answering { conn: Arc::downgrade(conn), id, account, purpose, cut };
        self.direct.answering.lock().insert(key, answering);
        AnsweringGuard { inner: Arc::downgrade(self), key, cut: receiver }
    }

    /// Cuts every call being answered over a direct link whose right the
    /// roster no longer gives, as the hub cuts the calls it passes on: the
    /// caller is told, and the call's data connections end.
    pub(crate) fn cut_lapsed(&self, view: &View) {
        let me = &view.me;
        let mut answering = self.direct.answering.lock();
        let lapsed: Vec<(u64, String)> = answering
            .iter()
            .filter_map(|(key, call)| {
                let from = call.conn.upgrade().map(|conn| conn.name.clone())?;
                view.admits(&from, &call.account, me, call.purpose)
                    .err()
                    // Its hub's assets sealed, a call answered over a direct
                    // link ends as one the hub carried does: an answer to
                    // work aside (design §28.41).
                    .or_else(|| {
                        let sealed = view
                            .assets_sealed
                            .as_ref()
                            .filter(|_| call.purpose != fastctx_types::access::Purpose::Echo);
                        sealed.map(|why| format!("{}{why}", fastctx_types::assets::SEALED_RELAY))
                    })
                    .map(|why| (*key, why))
            })
            .collect();
        for (key, why) in lapsed {
            let Some(call) = answering.remove(&key) else { continue };
            let reason = format!("the right it was made under was taken back: {why}");
            if let Some(conn) = call.conn.upgrade() {
                self.node.log(format!("cut a direct call from {}: {why}", conn.name));
                let _ = conn.send(Frame::Cut { id: call.id, reason: reason.clone() });
                self.answers.stop(&conn.on(), call.id, &reason);
            }
            call.cut.send_replace(Some(reason));
        }
    }
}

/// Keeps a direct link with `peer` at `at`: dials it, and dials again
/// whenever it drops or cannot be made, leaving a line for every try.
pub(super) async fn keep(
    inner: Arc<Inner>,
    peer: MachineName,
    at: Vec<SocketAddr>,
    needed: Arc<tokio::sync::Notify>,
    attempts: Arc<std::sync::atomic::AtomicU64>,
) {
    let mut failures: u32 = 0;
    let mut network = inner.network.subscribe();
    loop {
        let started = Instant::now();
        let why = match dial(&inner, &peer, &at).await {
            Ok((conn, socket, frames, address, route)) => {
                if !inner.direct_up(&conn, Some(&needed)) {
                    return;
                }
                inner.node.log(format!("a direct link with {peer} is up, to {address} {route}"));
                let mut down = Down::new(&inner, &conn);
                let (reason, moved) = serve(inner.clone(), conn.clone(), socket, frames, Some(&mut network)).await;
                down.reason = reason.clone();
                drop(down);
                if moved || started.elapsed() >= STABLE {
                    failures = 0;
                }
                format!("the link went down: {reason}")
            }
            Err(why) => why,
        };
        failures = failures.saturating_add(1);
        let wait = backoff(failures);
        let next = if wait.is_zero() {
            "trying again at once".to_string()
        } else {
            format!("trying again in {:.1} s", wait.as_secs_f64())
        };
        inner.node.log(format!(
            "no direct link with {peer} (try {failures}, which took {:.1} s): {why}; what goes to it goes through the hub; {next}",
            started.elapsed().as_secs_f64()
        ));
        attempts.fetch_add(1, std::sync::atomic::Ordering::Release);
        inner.direct.mark(&peer, false, Some(why));
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            () = needed.notified() => {}
            changed = network.changed() => {
                if changed.is_err() {
                    return;
                }
                failures = 0;
            }
        }
    }
}

type Linked = (Arc<PeerConn>, Socket, Writing, SocketAddr, fastctx_types::world::Route);

/// Dials `peer` at `at` and has it prove who it is.
async fn dial(inner: &Inner, peer: &MachineName, at: &[SocketAddr]) -> Result<Linked, String> {
    let key =
        inner.view().member(peer).map(|member| member.key).ok_or_else(|| format!("{peer} is not in the roster"))?;
    let dialed = crate::dial::dial_peer(at, peer::LINK_PATH, crate::wire::MAX_CONTROL_FRAME).await?;
    let mut socket = dialed.socket;
    let hello = Frame::Hello {
        protocol: peer::PROTOCOL,
        version: env!("CARGO_PKG_VERSION").to_string(),
        hub: inner.hub.clone(),
        intent: Intent::Link {
            key: inner.key.public(),
            proof: inner.key.sign(Domain::Peer, &dialed.binding),
            cancels: true,
        },
    };
    peer::send(&mut socket, &hello).await?;
    let cancels = match peer::next(&mut socket).await? {
        Frame::Welcome { name, proof, cancels } => {
            if name != *peer {
                return Err(format!("{name} answered at {}, not {peer}", dialed.address));
            }
            key.verify(Domain::Peer, &dialed.binding, &proof)
                .map_err(|_| format!("what answered at {} does not hold {peer}'s key", dialed.address))?;
            cancels
        }
        Frame::Refused { reason } => return Err(format!("{peer} refused the link: {reason}")),
        _ => return Err(format!("{peer} answered the link with something other than a welcome")),
    };
    let (conn, frames) = PeerConn::new(peer.clone(), key, true, at.to_vec(), cancels);
    Ok((conn, socket, frames, dialed.address, dialed.route))
}

/// A link another machine opened to this one, once it proved who it is;
/// `cancels`, whether it reads `Frame::Cancel`.
pub(super) async fn taken(
    inner: Arc<Inner>,
    name: MachineName,
    key: PublicKey,
    cancels: bool,
    socket: Socket,
    from: SocketAddr,
) {
    let (conn, frames) = PeerConn::new(name.clone(), key, false, Vec::new(), cancels);
    inner.node.log(format!("a direct link from {name} came in from {from}"));
    inner.direct_up(&conn, None);
    let mut down = Down::new(&inner, &conn);
    // The machine that dialled keeps the link and dials again, so a change
    // in this machine's network does not end it here; its silence does.
    let (reason, _) = serve(inner.clone(), conn.clone(), socket, frames, None).await;
    down.reason = reason.clone();
    drop(down);
    inner.node.log(format!("the direct link from {name} ended: {reason}"));
}

/// Takes a link down once it is dropped: when serving it ends, and when
/// the task keeping it is stopped in the middle, so the calls on it hear so
/// either way.
struct Down<'a> {
    inner: &'a Inner,
    conn: &'a Arc<PeerConn>,
    /// Why it went down.
    reason: String,
}

impl<'a> Down<'a> {
    fn new(inner: &'a Inner, conn: &'a Arc<PeerConn>) -> Self {
        Self { inner, conn, reason: "this machine stopped keeping the link".to_string() }
    }
}

impl Drop for Down<'_> {
    fn drop(&mut self) {
        self.conn.close(self.reason.clone());
        self.inner.answers.stop_all(&self.conn.on(), "the direct link it came on ended");
        self.inner.direct_down(self.conn, &self.reason);
    }
}

impl Inner {
    fn direct_up(&self, conn: &Arc<PeerConn>, dialer: Option<&Arc<tokio::sync::Notify>>) -> bool {
        let older = {
            // Cancellation can race the last poll of a handshake. Only the
            // current keeper can publish a dialed connection for this peer.
            let keepers = dialer.map(|_| self.direct.keepers.lock());
            if let (Some(keepers), Some(dialer)) = (&keepers, dialer)
                && keepers.get(&conn.name).is_none_or(|keeper| !Arc::ptr_eq(&keeper.needed, dialer))
            {
                return false;
            }
            let mut links = self.direct.links.lock();
            let ends = links.entry(conn.name.clone()).or_default();
            let end = if conn.dialed { &mut ends.dialed } else { &mut ends.taken };
            end.replace(conn.clone())
        };
        if let Some(older) = older {
            older.close("a newer link with the same machine replaced it".to_string());
        }
        self.direct.mark(&conn.name, true, None);
        self.ways_changed();
        // Renamed as the link was being made, after the roster was last
        // followed: let go as following it would (`follow_links`).
        if let Some(member) = self.view().member(&conn.name).filter(|member| member.name != conn.name) {
            conn.close(format!("{} is named {} now", conn.name, member.name));
        }
        true
    }

    fn direct_down(&self, conn: &Arc<PeerConn>, reason: &str) {
        let still_up = {
            let mut links = self.direct.links.lock();
            if let Some(ends) = links.get_mut(&conn.name) {
                for end in [&mut ends.dialed, &mut ends.taken] {
                    if end.as_ref().is_some_and(|live| live.generation == conn.generation) {
                        *end = None;
                    }
                }
            }
            let up = links.get(&conn.name).is_some_and(|ends| ends.dialed.is_some() || ends.taken.is_some());
            if !up {
                links.remove(&conn.name);
            }
            up
        };
        if !still_up {
            self.direct.mark(&conn.name, false, Some(reason.to_string()));
        }
        // As with the hub's line: the way is gone before its calls hear so.
        self.ways_changed();
        self.fail_calls_on(&conn.on(), reason);
    }
}

/// Everything that passes on a link once both ends proved who they are,
/// until it ends; returns why it ended, and whether because this machine's
/// `network` changed, when the old way may no longer be there.
async fn serve(
    inner: Arc<Inner>,
    conn: Arc<PeerConn>,
    socket: Socket,
    mut frames: Writing,
    mut network: Option<&mut watch::Receiver<u64>>,
) -> (String, bool) {
    let pulse = crate::transport::control_pulse(&socket);
    let writing = pulse.clone();
    let (mut sink, mut stream) = socket.split();
    let (writer_done, mut writer_stopped) = tokio::sync::oneshot::channel::<()>();
    let (finish, mut finishing) = tokio::sync::oneshot::channel::<String>();
    // The writer outlives the link by as long as it takes to say why it
    // ended, so whoever ends it is not held up by a peer that went silent.
    // No write goes on once nothing of it went for the silence, and the
    // link's end stops one under way: what it began is then not finished,
    // and nothing follows.
    let writer = fastctx_platform::task::spawn(async move {
        let _done = writer_done;
        loop {
            tokio::select! {
                frame = frames.recv() => match frame {
                    Some(Queued { bytes, written }) => {
                        let message = WsMessage::Binary(bytes.into());
                        tokio::select! {
                            sent = writing.writing(sink.send(message)) => {
                                if !sent.is_ok_and(|sent| sent.is_ok()) {
                                    return;
                                }
                                if let Some(written) = written {
                                    let _ = written.send(());
                                }
                            }
                            _ = &mut finishing => return,
                        }
                    }
                    None => break,
                },
                reason = &mut finishing => {
                    if let Ok(reason) = reason {
                        let refusal = WsMessage::Binary(peer::encode(&Frame::Refused { reason }).into());
                        let _ = tokio::time::timeout(SILENCE, sink.send(refusal)).await;
                    }
                    break;
                }
            }
        }
        let _ = tokio::time::timeout(SILENCE, sink.close()).await;
    });
    let pinged: Arc<Mutex<crate::beats::Probes>> = Arc::default();
    let heartbeat = {
        let (conn, pinged, pulse) = (conn.clone(), pinged.clone(), pulse.clone());
        fastctx_platform::task::spawn(async move {
            let mut n = 0;
            let mut beats = crate::beats::Beats::from_now("direct.heartbeat", "direct.heartbeat.late");
            loop {
                tokio::time::sleep(HEARTBEAT).await;
                beats.beat();
                n += 1;
                pinged.lock().sent(n);
                if conn.send_first(Frame::Ping { n, took: Some(pulse.taken()) }).is_err() {
                    return;
                }
            }
        })
    };
    let ended = conn.clone();
    let ended = ended.ended();
    tokio::pin!(ended);
    // Anything the other machine sends shows it is there, a pong or not.
    let mut heard = Instant::now();
    let mut last_ping = 0;
    if let Some(network) = network.as_mut() {
        network.mark_unchanged();
    }
    let mut moved = false;
    // The kinds of frame this machine passed over, each said once.
    let mut unread = std::collections::BTreeSet::new();
    let reason = loop {
        let next = tokio::select! {
            biased;
            () = tokio::time::sleep_until(heard + SILENCE) => {
                // A frame still coming in shows it is there.
                if let Some(at) = pulse.since(heard) {
                    heard = at;
                    continue;
                }
                break format!("nothing came from it for {} s", SILENCE.as_secs());
            }
            reason = &mut ended => break reason,
            _ = &mut writer_stopped => break "writing to it failed".to_string(),
            () = conn.out.overflowed() => break "it took nothing while frames for it piled up".to_string(),
            changed = network_changed(&mut network) => {
                moved = changed;
                break "this machine's network changed".to_string();
            }
            next = stream.next() => next,
        };
        let frame: Frame = match next {
            None | Some(Ok(WsMessage::Close(_))) => break "it closed the link".to_string(),
            Some(Err(error)) => break crate::dial::describe(&error),
            Some(Ok(WsMessage::Binary(bytes))) => match serde_json::from_slice(&bytes) {
                Ok(frame) => frame,
                // A newer machine's frame this one does not know is passed
                // over: the link stays, as the line to the hub does.
                Err(error) => {
                    heard = Instant::now();
                    let kind = serde_json::from_slice::<serde_json::Value>(&bytes)
                        .ok()
                        .and_then(|frame| frame["f"].as_str().map(str::to_string))
                        .unwrap_or_else(|| "?".to_string());
                    if unread.insert(kind.clone()) {
                        inner.node.log(format!(
                            "passing over a frame from {} this version cannot read ({kind}): {error}",
                            conn.name
                        ));
                    }
                    continue;
                }
            },
            Some(Ok(_)) => {
                heard = Instant::now();
                continue;
            }
        };
        heard = Instant::now();
        match frame {
            // What the other machine says it took keeps this one's writes
            // to it going (`crate::pulse`).
            Frame::Ping { n, took } => {
                if let Some(took) = took {
                    pulse.told(took);
                }
                let _ = conn.send_first(Frame::Pong { n, took: Some(pulse.taken()) });
            }
            Frame::Pong { n, took } => {
                if let Some(took) = took {
                    pulse.told(took);
                }
                if n > last_ping {
                    last_ping = n;
                    if let Some(sent) = pinged.lock().answered(n) {
                        let ms = super::super::line::millis(sent.elapsed());
                        *conn.ms.lock() = Some(ms);
                    }
                }
            }
            // Answered on the node's runtime, as a call through the hub is.
            Frame::Call { id, message } => {
                let stop = inner.answers.open(&inner, conn.on(), id);
                inner.on_node(super::super::answering::answer(
                    inner.clone(),
                    super::super::Replier::Peer(conn.clone(), id),
                    message,
                    stop,
                ));
            }
            Frame::Answer { id, message } => inner.call_event(&conn.on(), id, CallEvent::Answered(message)),
            Frame::Cut { id, reason } => {
                inner.call_event(&conn.on(), id, CallEvent::Status(CallStatus::Cut { reason }));
            }
            Frame::Cancel { id } => inner.answers.stop(&conn.on(), id, "its caller gave it up"),
            Frame::Refused { reason } => break format!("it ended the link: {reason}"),
            Frame::Hello { .. } | Frame::Welcome { .. } => {
                let _ = conn.send(Frame::Refused { reason: "a second hello on one link".to_string() });
                break "it said hello again on a link already open".to_string();
            }
        }
    };
    heartbeat.abort();
    conn.close(reason.clone());
    // Nobody hears the answers to the calls that came on it.
    inner.answers.stop_all(&conn.on(), "the direct link it came on ended");
    let _ = finish.send(reason.clone());
    // The writer says why and closes, or gives up within its own bounds;
    // past them it is stopped, so no task outlives its link for long.
    let stopping = writer.abort_handle();
    fastctx_platform::task::spawn(async move {
        if tokio::time::timeout(SILENCE * 3, writer).await.is_err() {
            stopping.abort();
        }
    });
    (reason, moved)
}

/// Whether `network` changed, once it does; never without one, and false
/// when the node it belongs to is going away.
async fn network_changed(network: &mut Option<&mut watch::Receiver<u64>>) -> bool {
    match network {
        Some(network) => network.changed().await.is_ok(),
        None => std::future::pending().await,
    }
}
