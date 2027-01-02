//! A node a guardian keeps, and how it hands the World to its successor
//! (`world-network.md`, 加入了就一直连着).
//!
//! On Windows a guardian runs as the system and keeps the user's node
//! running: under the user's restricted identity before they sign in, under
//! their full one after. To change identities it starts a successor, which
//! says it is prepared and waits; it asks the running node to yield when
//! idle; the running node stops starting turns, lets the running ones end,
//! says it yielded and exits; the successor is then told to take over.
//! Words that come meanwhile are kept and go in once the successor serves.
//!
//! Idle here means: no Codex turn runs or awaits its durable outcome, none
//! is being started, and no call is being answered. Claude Code's sessions run
//! in its own processes and go on across the change; a watch is a stream,
//! not a call, and its watcher comes back to the successor.

use fastctx_platform::sync::Mutex;
use std::fs::File;
use std::io::Write as _;
use std::sync::Arc;
use std::sync::mpsc;

use fastctx_platform::service_channel::{ServiceCommand, ServiceEvent};
use tokio::sync::Notify;

use crate::Node;

pub(crate) const WAITING: &str = "the node is handing over to its successor; the words go in once it serves";

/// What a guardian handed the node: the channel, and which identity it
/// runs under.
pub struct Supervision {
    pub control: File,
    pub events: File,
    pub identity: Identity,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Identity {
    /// The user's restricted identity, before they sign in.
    S4u,
    /// The user's full identity, from their signed-in session.
    Interactive,
    /// SYSTEM, for the managed computer SYSTEM installed for itself.
    System,
}

impl Supervision {
    /// Says the node is prepared, and waits for the guardian to let it take
    /// the World. The pipe reader remains active during lock acquisition
    /// and recovery, so losing the guardian stops even a node not serving.
    pub(crate) fn prepare(mut self) -> std::io::Result<Prepared> {
        ServiceEvent::Prepared.write(&mut self.events)?;
        let (commands, control) = mpsc::channel();
        std::thread::spawn(move || {
            loop {
                match ServiceCommand::read(&mut self.control) {
                    Ok(Some(command)) => {
                        if commands.send(command).is_err() {
                            return;
                        }
                    }
                    Ok(None) => {
                        let _ = writeln!(std::io::stderr(), "the guardian is gone; a node nobody keeps stops");
                        crate::ending::exit(0);
                    }
                    Err(error) => {
                        let _ = writeln!(std::io::stderr(), "reading the guardian's channel: {error}; stopping");
                        crate::ending::exit(1);
                    }
                }
            }
        });
        loop {
            match control.recv().expect("the pipe reader exits the process on closure") {
                ServiceCommand::Activate => {
                    return Ok(Prepared { control, events: self.events, identity: self.identity });
                }
                // A yield asked of a node not yet serving has nothing to
                // yield; the guardian asks only nodes that serve.
                ServiceCommand::YieldWhenIdle | ServiceCommand::CancelYield => {}
            }
        }
    }
}

pub(crate) struct Prepared {
    control: mpsc::Receiver<ServiceCommand>,
    events: File,
    identity: Identity,
}

/// Whether the node may start turns, and what it is in the middle of.
#[derive(Default)]
pub(crate) struct Handoff {
    state: Mutex<State>,
    changed: Notify,
    watching: std::sync::atomic::AtomicBool,
}

#[derive(Default)]
struct State {
    /// The guardian asked for the World to be handed on when idle.
    yielding: bool,
    guardian: bool,
    maintenance: bool,
    /// Idle while yielding: the node is on its way out, and takes nothing
    /// more on.
    committed: bool,
    /// Codex turns being started now.
    starting: usize,
    /// Calls being answered now.
    calls: usize,
}

/// Something under way the node waits for before it yields; dropping it
/// says it is done.
pub(crate) struct Busy {
    handoff: Arc<Handoff>,
    kind: Kind,
    _work: fastctx_platform::doing::Work,
}

enum Kind {
    Starting,
    Call,
}

impl Drop for Busy {
    fn drop(&mut self) {
        {
            let mut state = self.handoff.state.lock();
            match self.kind {
                Kind::Starting => state.starting -= 1,
                Kind::Call => state.calls -= 1,
            }
        }
        self.handoff.changed.notify_waiters();
    }
}

impl Handoff {
    pub(crate) async fn pause_for_uninstall(&self) {
        {
            let mut state = self.state.lock();
            state.maintenance = true;
            state.yielding = true;
        }
        loop {
            let changed = self.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            if self.state.lock().starting == 0 {
                return;
            }
            changed.await;
        }
    }
    pub fn yielding(&self) -> bool {
        self.state.lock().yielding
    }

    pub fn cancel(&self) -> bool {
        let mut state = self.state.lock();
        if state.committed {
            return false;
        }
        state.maintenance = false;
        state.yielding = state.guardian;
        drop(state);
        self.changed();
        true
    }
    /// May words be submitted now? Even a busy thread may finish before
    /// `turn/start` reaches it, so all new submissions wait while yielding.
    pub fn start_turn(self: &Arc<Self>) -> Option<Busy> {
        let mut state = self.state.lock();
        if state.committed || state.yielding {
            return None;
        }
        state.starting += 1;
        Some(Busy {
            handoff: self.clone(),
            kind: Kind::Starting,
            _work: fastctx_platform::doing::Work::begin("handoff: starting a turn"),
        })
    }

    /// A call is being answered; `None` once the node is on its way out.
    pub fn call(self: &Arc<Self>) -> Option<Busy> {
        let mut state = self.state.lock();
        if state.committed {
            return None;
        }
        state.calls += 1;
        Some(Busy {
            handoff: self.clone(),
            kind: Kind::Call,
            _work: fastctx_platform::doing::Work::begin("handoff: answering a call"),
        })
    }

    /// Something the node waits on to yield may have changed, such as a
    /// turn ending.
    pub fn changed(&self) {
        self.changed.notify_waiters();
    }

    /// Why words wait while the node hands over.
    pub(crate) fn waiting_why(_node: &Node) -> String {
        WAITING.into()
    }
}

/// Follows the guardian's commands until it is gone, and exits once the
/// node has yielded. The guardian's channel closing means it is gone, and a
/// node nobody keeps does not stay.
pub(crate) fn follow(node: Arc<Node>, supervision: Prepared) {
    let Prepared { control, events, identity } = supervision;
    node.log.line(format_args!("serving under the guardian, as {identity:?}"));
    let events = Arc::new(Mutex::new(events));
    let say = {
        let node = node.clone();
        let events = events.clone();
        move |event: ServiceEvent| {
            if let Err(error) = event.write(&mut *events.lock()) {
                node.log.line(format_args!("telling the guardian {event:?}: {error}"));
            }
        }
    };
    say(ServiceEvent::Serving);
    let watching = node.clone();
    let say_yielded = say.clone();
    node.handoff.watching.store(true, std::sync::atomic::Ordering::SeqCst);
    fastctx_platform::lasting::spawn(move || yield_when_idle(watching.clone(), say_yielded.clone()));
    let reading = node.clone();
    let runtime = tokio::runtime::Handle::current();
    std::thread::spawn(move || {
        loop {
            let command = control.recv().expect("the pipe reader exits the process on closure");
            // A command whose handling faults is lost alone: the guardian's next
            // one is heard all the same.
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match command {
                ServiceCommand::YieldWhenIdle => {
                    reading.log.line("the guardian asks for the World to be handed on when idle");
                    let mut state = reading.handoff.state.lock();
                    state.guardian = true;
                    state.yielding = true;
                    drop(state);
                    reading.handoff.changed();
                }
                ServiceCommand::CancelYield => {
                    let resumed = {
                        let mut state = reading.handoff.state.lock();
                        let resumed = state.guardian && !state.committed;
                        if resumed {
                            state.guardian = false;
                            state.yielding = state.maintenance;
                        }
                        resumed
                    };
                    if resumed {
                        reading.log.line("the guardian called the handover off; serving on");
                        say(ServiceEvent::Serving);
                        reading.handoff.changed();
                        crate::speech::resume(&reading, &runtime);
                    }
                }
                // Activate is for a node not yet serving.
                ServiceCommand::Activate => {}
            }));
        }
    });
}

/// A node no guardian keeps hands the World over: a service now keeps
/// this World's node, and the service's node waits for the World. It goes
/// as a kept one does, once idle, with nobody to tell.
pub(crate) fn hand_over(node: Arc<Node>) {
    node.log.line("a service keeps this World's node now: handing the World over once idle");
    retire(node);
}

pub(crate) fn close_editor(node: Arc<Node>) {
    node.log.line("the last editor window closed; stopping when idle");
    retire(node);
}

fn retire(node: Arc<Node>) {
    {
        let mut state = node.handoff.state.lock();
        state.maintenance = true;
        state.yielding = true;
    }
    node.handoff.changed();
    if !node.handoff.watching.swap(true, std::sync::atomic::Ordering::SeqCst) {
        fastctx_platform::lasting::spawn(move || yield_when_idle(node.clone(), |_| {}));
    }
}

/// How long a node asked to yield waits for the calls it answers once no turn
/// runs or starts: a call that never ends would otherwise hold the handover
/// for good. Those cut short are asked again of the successor.
const CALLS_WAIT_AT_MOST: std::time::Duration = std::time::Duration::from_secs(30 * 60);
/// How often a node waiting to yield says what it waits for.
const SAYS_EVERY: std::time::Duration = std::time::Duration::from_secs(60);

/// Waits until the node yields: asked to, with no Codex turn running or
/// starting, all reported ends settled, and no call being answered, or only
/// calls for longer than `CALLS_WAIT_AT_MOST`. Then nothing more is taken on,
/// the guardian is told, and the node exits; its successor takes the World.
async fn yield_when_idle(node: Arc<Node>, say: impl Fn(ServiceEvent)) {
    // Since when only calls being answered hold the node.
    let mut only_calls: Option<std::time::Instant> = None;
    let mut said = std::time::Instant::now();
    loop {
        let changed = node.handoff.changed.notified();
        tokio::pin!(changed);
        changed.as_mut().enable();
        {
            let mut state = node.handoff.state.lock();
            if state.yielding {
                let settled = node.codex.settled();
                only_calls =
                    (state.starting == 0 && settled).then(|| only_calls.unwrap_or_else(std::time::Instant::now));
                let calls_waited = only_calls.is_some_and(|since| since.elapsed() >= CALLS_WAIT_AT_MOST);
                if state.starting == 0 && settled && (state.calls == 0 || calls_waited) {
                    if state.calls > 0 {
                        node.log.line(format_args!(
                            "handing the World on with {} calls still being answered, after {} minutes",
                            state.calls,
                            CALLS_WAIT_AT_MOST.as_secs() / 60
                        ));
                    }
                    state.committed = true;
                    break;
                }
                if said.elapsed() >= SAYS_EVERY {
                    node.log.line(format_args!(
                        "waiting to hand the World on: {} turns starting, {} calls being answered, Codex {}",
                        state.starting,
                        state.calls,
                        if settled { "settled" } else { "not settled" }
                    ));
                    said = std::time::Instant::now();
                }
            } else {
                only_calls = None;
                said = std::time::Instant::now();
            }
        }
        // Looked at again on each change, and at least as often as it says
        // what it waits for.
        tokio::select! {
            () = changed => {}
            () = tokio::time::sleep(SAYS_EVERY) => {}
        }
    }
    node.log.line("idle: handing the World on to the successor");
    say(ServiceEvent::Yielded);
    #[cfg(target_os = "linux")]
    crate::login_transfer::managed::restart(&node);
    crate::ending::exit(0);
}
