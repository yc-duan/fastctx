//! Data connections: one per transfer, paired by the hub and relayed message
//! for message, so a large transfer never holds up the heartbeats, calls and
//! letters on the control connections.
//!
//! A call or an answer that comes with a data connection names it
//! (`fastctx_net::wire::Ticket`), and the hub registers it then, with what
//! that call was allowed under. Each end connects with the stream's number;
//! the first to arrive waits for the other, the second hands its connection
//! to the first, which relays in both directions until either side ends.
//! The hub pairs two ends only when both are the machines the registration
//! names, and only while what the call was allowed under still holds; when
//! the directory takes it back, the pair is cut (`cut_streams`). One message
//! is in flight per direction, so the slower side sets the pace, and none
//! may take longer than the silence to pass on.
//!
//! An end or a registration expires after a minute without pairing, even
//! when neither end comes. It waits less once its call is over or the
//! machine that named it left the hub (`forget`). A paired registration
//! belongs to the relay until its ends close. How many ends may wait and
//! how many pairs may be relayed at once is bounded, so one
//! machine gone wrong cannot fill the hub with transfers.

#[cfg(feature = "change-drill")]
pub(crate) mod change_probe;
mod lifetime;
pub(crate) mod pace;

pub(crate) use lifetime::expire;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use fastctx_net::sign::{PublicKey, Signature};
use fastctx_net::wire::{Down, End, Refusal, SILENCE, Ticket};
use fastctx_types::MachineName;
use futures_util::{SinkExt as _, StreamExt as _};
use tokio::sync::oneshot;
use tokio::time::Instant;

use crate::control::Standing;
use crate::{Hub, Socket, refuse, send};

/// How long a registration or an end waits for pairing.
const PAIRING: Duration = Duration::from_secs(60);

/// How many ends of one member may wait for the other at once: a screen
/// reading hundreds of files through the hub opens as many, and an end
/// pairs in moments; the totals below are what bound the hub's connections.
const WAITING_FOR_ONE: usize = 1024;
/// How many ends may wait at once in all.
const WAITING: usize = 8192;
/// How many pairs the hub relays at once.
const LIVE: usize = 8192;
/// How many of those may be background sync: never so many that what
/// someone waits for finds no room.
const LIVE_BACKGROUND: usize = LIVE / 2;

#[derive(Default)]
pub(crate) struct Pairing {
    registered: HashMap<u64, Registration>,
    by_session: HashMap<(MachineName, u64), HashSet<u64>>,
    waiting: HashMap<u64, WaitingEnd>,
    live: HashMap<u64, Live>,
}

struct Registration {
    /// Distinguishes a new registration using the same stream number.
    serial: u64,
    /// Set by the first mention; later mentions do not extend the wait.
    deadline: Instant,
    source: MachineName,
    sink: MachineName,
    standings: Vec<Standing>,
    /// The sessions of the members whose calls or answers named it.
    by: Vec<(MachineName, u64)>,
    /// A call naming it asked for background sync (`pace`).
    background: bool,
}

#[derive(Clone)]
struct Waiting {
    /// Tells this end apart from any other that came with its number.
    serial: u64,
    end: End,
    member: MachineName,
}

struct WaitingEnd {
    waiting: Waiting,
    hand_over: oneshot::Sender<(Socket, oneshot::Receiver<String>)>,
    /// Tells the waiting end why it waits no longer.
    called_off: oneshot::Sender<String>,
}

struct Live {
    serial: u64,
    standings: Vec<Standing>,
    cut: Option<oneshot::Sender<String>>,
    background: bool,
}

/// How many ends wait for the other, pairs are relayed, and connections
/// are registered, now.
pub(crate) fn counts(hub: &Hub) -> (usize, usize, usize) {
    let pairing = hub.data.lock();
    (pairing.waiting.len(), pairing.live.len(), pairing.registered.len())
}

/// The most different standings one data connection is registered under.
/// A call and its answer name one or two; each is checked whenever the
/// directory changes, so a connection named by calls without end is refused
/// rather than checked without end.
const STANDINGS: usize = 16;

/// Notes the data connection `ticket` names, allowed under `standing`, as
/// the session `generation` of `by` asked. Refused when it is registered
/// under `STANDINGS` others already: the call naming it is refused too, as
/// a standing not kept could not cut it.
pub(crate) fn register(
    hub: &Hub,
    ticket: &Ticket,
    standing: &Standing,
    by: &MachineName,
    generation: u64,
    background: bool,
) -> Result<(), String> {
    // Sealed meanwhile, no stream but an answer to work's is paired: one a
    // call answered after the seal's cutting looked would go on unseen
    // (design §28.41).
    if standing.purpose != fastctx_types::access::Purpose::Echo
        && let Some(why) = crate::control::sealed(hub)
    {
        return Err(why);
    }
    // Its ends are known by their names now: the members that come to pair
    // it are.
    let (source, sink) = {
        let store = hub.store();
        let directory = store.indexed();
        (directory.canonical(&ticket.source).clone(), directory.canonical(&ticket.sink).clone())
    };
    let mut pairing = hub.data.lock();
    let registration = pairing.registered.entry(ticket.stream).or_insert_with(|| Registration {
        serial: hub.next(),
        deadline: Instant::now() + PAIRING,
        source: source.clone(),
        sink: sink.clone(),
        standings: Vec::new(),
        by: Vec::new(),
        background: false,
    });
    if registration.source != source || registration.sink != sink {
        drop(pairing);
        hub.log.line(format_args!(
            "two calls named one data connection between different machines; the second was not registered"
        ));
        return Ok(());
    }
    registration.background |= background;
    if !registration.standings.contains(standing) {
        if registration.standings.len() >= STANDINGS {
            return Err(format!("its data connection is named by {STANDINGS} calls already"));
        }
        registration.standings.push(standing.clone());
    }
    let owner = (by.clone(), generation);
    if !registration.by.contains(&owner) {
        registration.by.push(owner.clone());
        pairing.by_session.entry(owner).or_default().insert(ticket.stream);
    }
    Ok(())
}

/// The call the data connection `stream` goes with is over before its ends
/// were paired: an end waiting for the other is told `why`, and the
/// connection is no longer registered. A pair already relayed goes on until
/// its ends close it, as they do once their call is over.
pub(crate) fn forget(hub: &Hub, stream: u64, why: &str) {
    hub.data.lock().forget(stream, why);
}

impl Pairing {
    fn delete_registration(&mut self, stream: u64) {
        if let Some(registration) = self.registered.remove(&stream) {
            for owner in registration.by {
                if let Some(streams) = self.by_session.get_mut(&owner) {
                    streams.remove(&stream);
                    if streams.is_empty() {
                        self.by_session.remove(&owner);
                    }
                }
            }
        }
    }
    fn forget(&mut self, stream: u64, why: &str) {
        if self.live.contains_key(&stream) {
            return;
        }
        self.delete_registration(stream);
        if let Some(waiting) = self.waiting.remove(&stream) {
            let _ = waiting.called_off.send(why.to_string());
        }
    }

    fn forget_waiting(&mut self, stream: u64, serial: u64, why: &str) -> bool {
        if self.waiting.get(&stream).is_some_and(|waiting| waiting.waiting.serial == serial) {
            self.forget(stream, why);
            true
        } else {
            false
        }
    }
}

/// Forgets what the session `generation` of `name` registered and nobody
/// paired yet; an end waiting for the other end of one is told so.
pub(crate) fn member_left(hub: &Hub, name: &MachineName, generation: u64) {
    let mut pairing = hub.data.lock();
    let owner = (name.clone(), generation);
    let streams = pairing.by_session.remove(&owner).unwrap_or_default();
    for stream in streams {
        let empty = if let Some(registration) = pairing.registered.get_mut(&stream) {
            registration.by.retain(|by| *by != owner);
            registration.by.is_empty()
        } else {
            false
        };
        if empty && !pairing.live.contains_key(&stream) {
            pairing.forget(stream, &format!("{name}, whose call it goes with, left the hub"));
        }
    }
}

/// Cuts every pair whose standing lapsed, and calls off the ends waiting
/// for a connection whose call lapsed.
pub(crate) fn cut_streams(hub: &Hub) {
    let standings: Vec<(u64, Vec<Standing>)> = {
        let pairing = hub.data.lock();
        pairing
            .live
            .iter()
            .map(|(stream, live)| (*stream, live.standings.clone()))
            .chain(pairing.registered.iter().map(|(stream, registration)| (*stream, registration.standings.clone())))
            .collect()
    };
    let lapsed: Vec<(u64, String)> = {
        let store = hub.store();
        let directory = store.indexed();
        standings
            .into_iter()
            .filter_map(|(stream, standings)| {
                standings
                    .iter()
                    .find_map(|standing| {
                        standing
                            .identity_changed(&store)
                            .or_else(|| {
                                directory
                                    .authorize(
                                        &standing.account,
                                        fastctx_net::authorization::Action::Call {
                                            from: &standing.from,
                                            to: &standing.to,
                                            purpose: standing.purpose,
                                        },
                                    )
                                    .err()
                                    .map(|error| error.message)
                            })
                            // Sealed meanwhile, a stream of anything but an
                            // answer to work ends too (design §28.41).
                            .or_else(|| {
                                (standing.purpose != fastctx_types::access::Purpose::Echo)
                                    .then(|| crate::control::sealed(hub))
                                    .flatten()
                            })
                    })
                    .map(|why| (stream, why))
            })
            .collect()
    };
    let mut pairing = hub.data.lock();
    for (stream, why) in lapsed {
        if let Some(cut) = pairing.live.get_mut(&stream).and_then(|live| live.cut.take()) {
            let _ = cut.send(why);
        } else if !pairing.live.contains_key(&stream) {
            pairing.delete_registration(stream);
            if let Some(waiting) = pairing.waiting.remove(&stream) {
                let _ = waiting.called_off.send(format!("the right its call was made under was taken back: {why}"));
            }
        }
    }
}

pub(crate) async fn end(
    hub: Arc<Hub>,
    mut socket: Socket,
    binding: [u8; 32],
    key: PublicKey,
    proof: Signature,
    stream: u64,
    end: End,
) {
    let me = match hub.member(&key, &proof, &binding) {
        Ok(me) => me,
        Err(reason) => {
            hub.log.line(format_args!("refused a data connection: {reason}"));
            refuse(&mut socket, reason).await;
            return;
        }
    };
    // Keep the first end visible until handover commits, so cancellation
    // and expiry can still find it while the second checks the pair.
    let (hand_over, mut handed) = oneshot::channel();
    let (called_off, mut calling_off) = oneshot::channel();
    let serial = hub.next();
    let waiting = {
        let mut pairing = hub.data.lock();
        if pairing.live.contains_key(&stream) {
            Err("this data connection is already paired".to_string())
        } else if let Some(found) = pairing.waiting.get(&stream) {
            let registration = pairing.registered.get(&stream).map(|registration| registration.serial);
            Ok(Some((found.waiting.clone(), registration)))
        } else {
            let mine = pairing.waiting.values().filter(|waiting| waiting.waiting.member == me).count();
            if pairing.waiting.len() >= WAITING || mine >= WAITING_FOR_ONE {
                let reason = format!(
                    "the hub has {} data connections waiting for their other end; try again",
                    pairing.waiting.len()
                );
                pairing.forget(stream, &reason);
                Err(reason)
            } else {
                let waiting = Waiting { serial, end, member: me.clone() };
                pairing.waiting.insert(stream, WaitingEnd { waiting, hand_over, called_off });
                Ok(None)
            }
        }
    };
    match waiting {
        Err(reason) => {
            hub.log.line(format_args!("refused a data connection of {me}: {reason}"));
            refuse(&mut socket, Refusal::Broken { reason }).await;
        }
        Ok(Some((waiting, registration))) => match pair(&hub, stream, &waiting, end, &me) {
            Ok((_, _, standings)) => {
                // The first end relays. Capacity, ownership and handover
                // are decided together, before either end can give up.
                let (cut, cutting) = oneshot::channel();
                let handed = {
                    let mut pairing = hub.data.lock();
                    let current =
                        pairing.waiting.get(&stream).is_some_and(|first| first.waiting.serial == waiting.serial);
                    let registered = pairing
                        .registered
                        .get(&stream)
                        .is_some_and(|found| Some(found.serial) == registration && found.deadline > Instant::now());
                    let refused = if !current {
                        Some("the other end is no longer waiting".to_string())
                    } else if !registered {
                        Some("the data connection's registration ended before pairing".to_string())
                    } else if pairing.live.len() >= LIVE {
                        Some(format!("the hub relays {} transfers already; try again", pairing.live.len()))
                    } else if pairing.registered.get(&stream).is_some_and(|found| found.background)
                        && pairing.live.values().filter(|live| live.background).count() >= LIVE_BACKGROUND
                    {
                        Some(pace::BUSY.to_string())
                    } else {
                        None
                    };
                    if let Some(reason) = refused {
                        pairing.forget_waiting(stream, waiting.serial, &reason);
                        Err((socket, reason))
                    } else {
                        let first = pairing.waiting.remove(&stream).expect("still waiting under this lock");
                        let background = pairing.registered.get(&stream).is_some_and(|found| found.background);
                        pairing
                            .live
                            .insert(stream, Live { serial: waiting.serial, standings, cut: Some(cut), background });
                        first.hand_over.send((socket, cutting)).map_err(|(socket, _)| {
                            pairing.live.remove(&stream);
                            pairing.delete_registration(stream);
                            (socket, "the other end left".to_string())
                        })
                    }
                };
                match handed {
                    // A transfer paired is told only as it ends, where it
                    // carried much or took long (`TOLD_FROM_BYTES`).
                    Ok(()) => {}
                    Err((mut socket, reason)) => {
                        hub.log.line(format_args!("refused to pair a data connection of {me}: {reason}"));
                        refuse(&mut socket, Refusal::Broken { reason }).await;
                    }
                }
            }
            Err(reason) => {
                hub.data.lock().forget_waiting(stream, waiting.serial, &reason);
                hub.log.line(format_args!("refused to pair a data connection of {me}: {reason}"));
                refuse(&mut socket, Refusal::Broken { reason }).await;
            }
        },
        Ok(None) => {
            let active = lifetime::Active::new(&hub, stream, serial);
            let peer = tokio::select! {
                handed = &mut handed => Ok(handed.map_err(|_| "the other end left".to_string())),
                // The waiting end gave up or vanished.
                _ = socket.next() => Err("this end left".to_string()),
                () = tokio::time::sleep(PAIRING) => {
                    Err(format!("the other end did not come within {} s", PAIRING.as_secs()))
                }
                Ok(why) = &mut calling_off => Err(why),
            };
            // A simultaneous handover wins only if it committed before the
            // wait was removed. Its sender was consumed under that lock.
            let peer = match peer {
                Err(why) => {
                    let still = hub.data.lock().forget_waiting(stream, serial, &why);
                    if still { Err(why) } else { (&mut handed).await.map_err(|_| why) }
                }
                Ok(handed) => handed,
            };
            match peer {
                Ok((mut peer, mut cutting)) => {
                    let began = Instant::now();
                    // Whom the other end is, and what for, as what the pair
                    // was allowed under names it: what passes to each is
                    // counted as written to it as it goes (`crate::egress`).
                    // Background sync is paced, by the account it is for and
                    // the machine that asked (`pace`).
                    let (other, purpose, paced, asker_first) = hub
                        .data
                        .lock()
                        .live
                        .get(&stream)
                        .and_then(|live| {
                            live.standings.first().map(|standing| {
                                let other =
                                    if standing.from == me { standing.to.clone() } else { standing.from.clone() };
                                let paced = live.background.then(|| (standing.account.clone(), standing.from.clone()));
                                // The end that asked sends what begins each
                                // exchange (`pace::Place::pass`).
                                (Some(other), Some(standing.purpose), paced, standing.from == me)
                            })
                        })
                        .unwrap_or_default();
                    // A pair cut while it waits its turn ends there.
                    let admitted = match paced {
                        Some((account, device)) => tokio::select! {
                            admitted = hub.pace.admit(&account, &device, pace::admit_wait()) => admitted.map(Some),
                            _ = &mut cutting => Err("the transfer was ended as it waited its turn"),
                        },
                        None => Ok(None),
                    };
                    let place = match admitted {
                        Ok(place) => place,
                        Err(why) => {
                            // Told to both ends: the machine that asked asks
                            // again in a later pass.
                            refuse(&mut socket, Refusal::Broken { reason: why.into() }).await;
                            refuse(&mut peer, Refusal::Broken { reason: why.into() }).await;
                            drop(active);
                            return;
                        }
                    };
                    let counted = Counted {
                        hub: &hub,
                        kind: crate::egress::relayed(purpose, place.is_some()),
                        first: &me,
                        second: other.as_ref(),
                    };
                    let passed = relay(socket, peer, cutting, &counted, place, asker_first).await;
                    let carried = passed.carried.1 + passed.returned.1;
                    drop(active);
                    let took = began.elapsed();
                    TRANSFERS.record(took);
                    // Each of the many small ones is kept in the hub's
                    // readings, not its log: two lines each, copied to the
                    // system's logs too, filled a hub's disk (2026-11-20).
                    if carried >= TOLD_FROM_BYTES || took >= TOLD_FROM {
                        hub.log.line(format_args!(
                            "a transfer of {me} ended; {carried} bytes passed in {} s",
                            took.as_secs()
                        ));
                    }
                }
                Err(reason) => {
                    drop(active);
                    refuse(&mut socket, Refusal::Broken { reason }).await;
                }
            }
        }
    }
}

/// How long each transfer the hub relayed took (`fastctx doctor readings`).
static TRANSFERS: std::sync::LazyLock<&'static fastctx_platform::readings::Timing> =
    std::sync::LazyLock::new(|| fastctx_platform::readings::timing("hub.transfer"));

/// A transfer is told in the hub's log as it ends where it carried at least
/// this many bytes, both ways, or took at least `TOLD_FROM`.
const TOLD_FROM_BYTES: u64 = 1 << 20;
const TOLD_FROM: std::time::Duration = std::time::Duration::from_secs(30);

/// Checks that the two ends of `stream` are the machines a registration
/// names and that what it was allowed under still holds. Returns the source,
/// the sink, and what the pair was allowed under.
fn pair(
    hub: &Hub,
    stream: u64,
    waiting: &Waiting,
    end: End,
    me: &MachineName,
) -> Result<(MachineName, MachineName, Vec<Standing>), String> {
    if waiting.end == end {
        return Err("two ends of one kind presented one stream".to_string());
    }
    let (source, sink) = match end {
        End::Source => (me.clone(), waiting.member.clone()),
        End::Sink => (waiting.member.clone(), me.clone()),
    };
    let standings = {
        let pairing = hub.data.lock();
        let registration =
            pairing.registered.get(&stream).ok_or("no call the hub passed on named this data connection")?;
        if registration.source != source || registration.sink != sink {
            return Err(format!(
                "the data connection is for {} to {}, not {source} to {sink}",
                registration.source, registration.sink
            ));
        }
        registration.standings.clone()
    };
    let covers =
        |member: &MachineName| standings.iter().any(|standing| standing.from == *member || standing.to == *member);
    if !covers(&source) || !covers(&sink) {
        return Err(format!("no call allowed both {source} and {sink} on this data connection"));
    }
    {
        let store = hub.store();
        let directory = &store.book.directory;
        if let Some(why) = standings.iter().find_map(|standing| {
            directory.admits(&standing.from, &standing.account, &standing.to, standing.purpose).err()
        }) {
            return Err(why);
        }
    }
    Ok((source, sink, standings))
}

/// What a relay passed each way: from the first end to the second, and
/// back, each as messages and bytes.
#[derive(Default)]
struct Passed {
    carried: (u64, u64),
    returned: (u64, u64),
}

/// How much passes one way before it is counted, short of the transfer's
/// end: a transfer that goes on for minutes shows in the hub's health
/// while it goes.
const COUNTED_EVERY: u64 = 256 * 1024;

/// Where a relay counts what it passes: as written to the end it went to,
/// under `kind`.
struct Counted<'a> {
    hub: &'a Hub,
    kind: &'static str,
    first: &'a MachineName,
    second: Option<&'a MachineName>,
}

impl Counted<'_> {
    /// Counts what went to the second end since `noted`, or to the first.
    fn note(&self, to_second: bool, passed: (u64, u64), noted: &mut (u64, u64)) {
        let (messages, bytes) = (passed.0 - noted.0, passed.1 - noted.1);
        if messages == 0 && bytes == 0 {
            return;
        }
        let member = if to_second { self.second } else { Some(self.first) };
        if let Some(member) = member {
            self.hub.health.egress.added(member, self.kind, messages, bytes);
        }
        *noted = passed;
    }
}

/// Waits until the hub's pace lets a message of data pass in `place`, the
/// place let go of while waiting so the other way goes on: pings and the
/// like pass at once; one booked at a rate since set anew is booked again.
/// `asks`: the message is of the end that asked, which begins exchanges.
/// Why the transfer ends instead (`pace::Place::pass`).
async fn paced(
    place: &tokio::sync::Mutex<Option<pace::Place>>,
    message: &crate::WsMessage,
    asks: bool,
) -> Option<&'static str> {
    if !matches!(message, crate::WsMessage::Binary(_) | crate::WsMessage::Text(_)) {
        return None;
    }
    let mut asks = asks;
    loop {
        let booked = match place.lock().await.as_mut() {
            Some(place) => place.pass(message.len(), asks),
            None => return None,
        };
        let (until, epoch) = match booked {
            Ok(booked) => booked,
            Err(busy) => return Some(busy),
        };
        tokio::time::sleep_until(until).await;
        if place.lock().await.as_ref().is_none_or(|place| place.current(epoch)) {
            return None;
        }
        asks = false;
    }
}

/// Relays between the two ends until either is done or the pair is cut;
/// returns what passed, each way (codex-d515b194). An end that does not
/// take a message within the silence ends the pair, as one that says
/// nothing ends it at its own end. Background sync passes in its `place`,
/// each message as the hub's pace lets it (`pace`).
async fn relay(
    mut first: Socket,
    mut second: Socket,
    cutting: oneshot::Receiver<String>,
    counted: &Counted<'_>,
    place: Option<pace::Place>,
    asker_first: bool,
) -> Passed {
    let place = tokio::sync::Mutex::new(place);
    if !paired(&mut first).await || !paired(&mut second).await {
        return Passed::default();
    }
    let mut carried = (0_u64, 0_u64);
    let mut returned = (0_u64, 0_u64);
    let (mut carried_noted, mut returned_noted) = ((0_u64, 0_u64), (0_u64, 0_u64));
    let (first_pulse, second_pulse) = (crate::pulse_of(&first), crate::pulse_of(&second));
    let (mut first_sink, mut first_stream) = first.split();
    let (mut second_sink, mut second_stream) = second.split();
    // Each message is passed on for as long as it moves: an end's pings say
    // how much it took of what the hub sent it (`fastctx_net::pulse`), and
    // go on to the other end, which counts them as the far end's own. Each
    // direction ends with why, when the end it wrote to took nothing.
    let forward = async {
        while let Some(Ok(message)) = first_stream.next().await {
            told(&first_pulse, &message);
            carried.0 += 1;
            carried.1 += message.len() as u64;
            if carried.1 - carried_noted.1 >= COUNTED_EVERY {
                counted.note(true, carried, &mut carried_noted);
            }
            if message.is_close() {
                break;
            }
            if let Some(busy) = paced(&place, &message, asker_first).await {
                return Some(Ended::Busy(busy));
            }
            match second_pulse.writing(second_sink.send(message)).await {
                Ok(Ok(())) => {}
                Ok(Err(_)) => break,
                Err(quiet) => return Some(Ended::Quiet(quiet.to_string())),
            }
        }
        None
    };
    let backward = async {
        while let Some(Ok(message)) = second_stream.next().await {
            told(&second_pulse, &message);
            returned.0 += 1;
            returned.1 += message.len() as u64;
            if returned.1 - returned_noted.1 >= COUNTED_EVERY {
                counted.note(false, returned, &mut returned_noted);
            }
            if message.is_close() {
                break;
            }
            if let Some(busy) = paced(&place, &message, !asker_first).await {
                return Some(Ended::Busy(busy));
            }
            match first_pulse.writing(first_sink.send(message)).await {
                Ok(Ok(())) => {}
                Ok(Err(_)) => break,
                Err(quiet) => return Some(Ended::Quiet(quiet.to_string())),
            }
        }
        None
    };
    // A pair whose cut is dropped unsent ended some other way.
    let cut = async {
        if cutting.await.is_err() {
            std::future::pending::<()>().await;
        }
    };
    // A WebSocket close does not pass through as half a close: when either
    // side is done, the transfer is. The end whose far end took nothing is
    // told so in the close, as its own write would have found out.
    // A place idle a while is given back (`pace::Place::look`).
    let idle = async {
        loop {
            tokio::time::sleep(pace::idle_look()).await;
            if let Some(place) = place.lock().await.as_mut() {
                place.look();
            }
        }
    };
    // The end whose far end took nothing is told so; a pace that ends the
    // transfer is told to both, the end that asked asking again later.
    let (first_why, second_why) = match tokio::select! {
        why = forward => why.map(|why| (why, true)),
        why = backward => why.map(|why| (why, false)),
        () = cut => None,
        () = idle => None,
    } {
        Some((Ended::Busy(busy), _)) => (Some(busy.to_string()), Some(busy.to_string())),
        Some((Ended::Quiet(quiet), true)) => (Some(quiet), None),
        Some((Ended::Quiet(quiet), false)) => (None, Some(quiet)),
        None => (None, None),
    };
    close(&mut first_sink, first_why).await;
    close(&mut second_sink, second_why).await;
    counted.note(true, carried, &mut carried_noted);
    counted.note(false, returned, &mut returned_noted);
    Passed { carried, returned }
}

/// Why a direction of a pair ended: the end it wrote to took nothing, or
/// the hub's pace ended the transfer.
enum Ended {
    Quiet(String),
    Busy(&'static str),
}

/// Closes an end of a pair, saying `why` when there is something to say.
async fn close(sink: &mut futures_util::stream::SplitSink<Socket, crate::WsMessage>, why: Option<String>) {
    use tokio_tungstenite::tungstenite::protocol::{CloseFrame, frame::coding::CloseCode};
    if let Some(why) = why {
        let frame = CloseFrame { code: CloseCode::Away, reason: why.into() };
        let _ = tokio::time::timeout(SILENCE, sink.send(crate::WsMessage::Close(Some(frame)))).await;
    }
    let _ = tokio::time::timeout(SILENCE, sink.close()).await;
}

/// Notes what an end's ping says it took of what the hub sent it.
fn told(pulse: &fastctx_net::pulse::Pulse, message: &crate::WsMessage) {
    if let crate::WsMessage::Ping(said) = message
        && let Some(took) = fastctx_net::pulse::said(said)
    {
        pulse.told(took);
    }
}

/// Tells an end it is paired; whether it took that within the silence.
async fn paired(socket: &mut Socket) -> bool {
    tokio::time::timeout(SILENCE, send(socket, &Down::Paired)).await.is_ok_and(|sent| sent.is_ok())
}
