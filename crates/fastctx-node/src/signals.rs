//! Signals for residents, which the `run` calls waiting for their jobs
//! listen for: words came, so a call answers then rather than when its wait
//! is over; or the turn was interrupted, so the job it waits for stops with
//! it (`world-run.md`). A resident's signal is raised where it lives; a run
//! of it on the machine it works on hears of it from there
//! (`RemoteCall::WordsCame`, `RemoteCall::TurnInterrupted`).
//!
//! Words are remembered one by one until they go in: words that came while
//! no call waited, between one answer and the next call, make the next call
//! of the conversation's own agent answer at once. Each is let go of where it
//! went in (`gone_in`): with an answer that took it, as the host's own way in
//! handed it over, or with the words that started a turn. Words that went
//! into a turn under way are with the host, which tells its model of them
//! the next time it asks it: a call of the agent answered at once for them
//! after they went in lets the host ask sooner, and then they are let go of
//! (`answered_early`), or as the turn ends (`answered`). No answer a host is
//! given says that it asked its model since: it may ask before words that
//! went in, and asks only once every call it made, or every call a script it
//! runs makes, has its answer. Without this, they waited for the next call's
//! command to end. An interruption is never remembered: it stops only the
//! jobs waited for as it comes.

use fastctx_platform::sync::Mutex;
use fastctx_types::Address;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;
use tokio::time::Instant;

/// How long words that came are remembered: past that, they went in with a
/// turn's words or an answer long since.
const REMEMBERED: Duration = Duration::from_secs(10 * 60);

/// How a `run` call listens for words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Listening {
    /// For words that come from now on: a call of one of the conversation's
    /// subagents, or of a caller that did not say whose it is.
    FromNow,
    /// Also for words remembered here as not gone in: a call of the
    /// conversation's own agent.
    Remembered,
    /// Words wait already, as the machine the conversation lives on said:
    /// the call answers as soon as its job runs.
    Waiting,
}

#[derive(Default)]
pub struct Signals {
    came: Arc<Mutex<HashMap<Address, Entry>>>,
    /// Whether words are remembered until they go in.
    remembers: bool,
}

struct Entry {
    /// How often it was raised.
    sender: watch::Sender<u64>,
    /// The words that came and have not gone in, by when each came.
    waiting: HashMap<String, Instant>,
    /// Of those, the ones that went into a turn under way, by when.
    steered: HashMap<String, Instant>,
    /// Words let go of as no longer in the inbox, by when they came: the
    /// host may have them as its turn's now (`steered`).
    forgotten: HashMap<String, Instant>,
}

impl Entry {
    fn new() -> Self {
        Self {
            sender: watch::channel(0).0,
            waiting: HashMap::new(),
            steered: HashMap::new(),
            forgotten: HashMap::new(),
        }
    }

    /// How long the latest of the words waiting stays remembered; None where
    /// none waits.
    fn remembered(&mut self) -> Option<Duration> {
        self.waiting.retain(|_, came| came.elapsed() < REMEMBERED);
        self.forgotten.retain(|_, came| came.elapsed() < REMEMBERED);
        let steered = &mut self.steered;
        let waiting = &self.waiting;
        steered.retain(|words, _| waiting.contains_key(words));
        self.waiting.values().map(|came| REMEMBERED.saturating_sub(came.elapsed())).max()
    }
}

impl Signals {
    /// Signals that remember the words that came until they go in, for the
    /// next listener; as `default` where `remembers` is false.
    pub fn remembering(remembers: bool) -> Self {
        Self { came: Arc::default(), remembers }
    }

    /// The signal is raised for `resident`, for those listening now.
    pub fn raise(&self, resident: &Address) {
        if let Some(entry) = self.came.lock().get_mut(resident) {
            entry.sender.send_modify(|count| *count += 1);
        }
    }

    /// `words` came for `resident`: the signal is raised, and they are
    /// remembered until they go in.
    pub fn came(&self, resident: &Address, words: &str) {
        if !self.remembers {
            return self.raise(resident);
        }
        let mut entries = self.came.lock();
        if !entries.contains_key(resident) {
            let entry = Entry::new();
            self.retire_when_idle(resident.clone(), entry.sender.clone());
            entries.insert(resident.clone(), entry);
        }
        let entry = entries.get_mut(resident).expect("just found or made");
        entry.waiting.insert(words.to_string(), Instant::now());
        entry.sender.send_modify(|count| *count += 1);
    }

    /// The signal is raised for `resident` where a call listens now, and
    /// remembered by none: what another machine tells of words that came
    /// while a call of it waited here.
    pub fn nudge(&self, resident: &Address) {
        if let Some(entry) = self.came.lock().get_mut(resident)
            && entry.sender.receiver_count() > 0
        {
            entry.sender.send_modify(|count| *count += 1);
        }
    }

    /// Changes whenever the signal is raised for `resident` from now on, and
    /// at once where words that came are remembered as not gone in yet.
    pub fn watch(&self, resident: &Address) -> watch::Receiver<u64> {
        self.subscribe(resident, true)
    }

    /// Changes whenever the signal is raised for `resident` from now on,
    /// whatever is remembered: for a call of one of its subagents, which the
    /// conversation's words do not go in with, and for a call that tells
    /// another machine of them, where nothing listens yet as the call goes.
    pub fn watch_now(&self, resident: &Address) -> watch::Receiver<u64> {
        self.subscribe(resident, false)
    }

    fn subscribe(&self, resident: &Address, remembered: bool) -> watch::Receiver<u64> {
        let mut entries = self.came.lock();
        if !entries.contains_key(resident) {
            let entry = Entry::new();
            self.retire_when_idle(resident.clone(), entry.sender.clone());
            entries.insert(resident.clone(), entry);
        }
        let entry = entries.get_mut(resident).expect("just found or made");
        let mut receiver = entry.sender.subscribe();
        if remembered && self.remembers && entry.remembered().is_some() {
            receiver.mark_changed();
        }
        receiver
    }

    /// The words remembered for `resident` that have not gone in, other than
    /// those that went into its turn under way: those a call looks up before
    /// it counts them (`inbox::forget_gone`).
    pub fn remembered(&self, resident: &Address) -> Vec<String> {
        let mut entries = self.came.lock();
        let Some(entry) = entries.get_mut(resident) else { return Vec::new() };
        entry.remembered();
        let steered = &entry.steered;
        entry.waiting.keys().filter(|words| !steered.contains_key(*words)).cloned().collect()
    }

    /// Whether words came for `resident` that have not gone in.
    pub fn waiting(&self, resident: &Address) -> bool {
        self.remembers && self.came.lock().get_mut(resident).and_then(Entry::remembered).is_some()
    }

    /// `words` of `resident` went in: they make no call answer at once.
    pub fn gone_in<'a>(&self, resident: &Address, words: impl IntoIterator<Item = &'a str>) {
        if let Some(entry) = self.came.lock().get_mut(resident) {
            for words in words {
                entry.waiting.remove(words);
                entry.steered.remove(words);
                entry.forgotten.remove(words);
            }
        }
    }

    /// `words` of `resident` went into its turn under way: the host tells
    /// its model of them the next time it asks it (`answered_early`). Words
    /// that came are kept so, those let go of as they left the inbox for the
    /// host among them (`forget_unless_steered`), and a call that waits now
    /// answers for them; what never came as words is not.
    pub fn steered<'a>(&self, resident: &Address, words: impl IntoIterator<Item = &'a str>) {
        let mut entries = self.came.lock();
        let Some(entry) = entries.get_mut(resident) else { return };
        let now = Instant::now();
        let mut kept = false;
        for words in words {
            let came = entry.waiting.get(words).copied().or_else(|| entry.forgotten.remove(words));
            if let Some(came) = came {
                entry.waiting.insert(words.to_string(), came);
                entry.steered.insert(words.to_string(), now);
                kept = true;
            }
        }
        if kept {
            entry.sender.send_modify(|count| *count += 1);
        }
    }

    /// `words` of `resident` are no longer waiting where they were looked
    /// for: let go of, unless they went into its turn under way meanwhile,
    /// and kept aside a while in case they did as they left (`steered`).
    pub fn forget_unless_steered<'a>(&self, resident: &Address, words: impl IntoIterator<Item = &'a str>) {
        if let Some(entry) = self.came.lock().get_mut(resident) {
            for words in words {
                if !entry.steered.contains_key(words)
                    && let Some(came) = entry.waiting.remove(words)
                {
                    entry.forgotten.insert(words.to_string(), came);
                }
            }
        }
    }

    /// A call of `resident`'s own agent answered at `at` for words that
    /// came: its host may ask its model now, of the words that went into the
    /// turn under way before then; they make no other call answer at once.
    pub fn answered_early(&self, resident: &Address, at: Instant) {
        self.let_go_of_steered(resident, Some(at));
    }

    /// `resident`'s turn ended: what went into it went in with it.
    pub fn answered(&self, resident: &Address) {
        self.let_go_of_steered(resident, None);
    }

    fn let_go_of_steered(&self, resident: &Address, through: Option<Instant>) {
        if let Some(entry) = self.came.lock().get_mut(resident) {
            let gone: Vec<String> = entry
                .steered
                .iter()
                .filter(|(_, at)| through.is_none_or(|through| **at <= through))
                .map(|(words, _)| words.clone())
                .collect();
            for words in gone {
                entry.steered.remove(&words);
                entry.waiting.remove(&words);
            }
        }
    }

    /// Ends `resident`'s entry, whose signal `sender` raises, once nothing
    /// listens and no words are remembered for it any more. Called with the
    /// registry held, which the task it begins takes only later.
    fn retire_when_idle(&self, resident: Address, sender: watch::Sender<u64>) {
        let registry = Arc::downgrade(&self.came);
        fastctx_platform::task::spawn(async move {
            loop {
                sender.closed().await;
                let Some(registry) = registry.upgrade() else { return };
                let left = {
                    let mut entries = registry.lock();
                    // Subscription and retirement share the registry lock.
                    if sender.receiver_count() > 0 {
                        continue;
                    }
                    match entries.get_mut(&resident).and_then(Entry::remembered) {
                        Some(left) => left,
                        None => {
                            entries.remove(&resident);
                            if entries.is_empty() {
                                *entries = HashMap::new();
                            }
                            return;
                        }
                    }
                };
                drop(registry);
                tokio::time::sleep(left).await;
            }
        });
    }
}
