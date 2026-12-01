//! What this machine last took whole of each stream's succession, kept in
//! memory with the mark the hub gave of it. Asked after again with the mark,
//! a hub that finds the stream's facts unchanged says so in a word; the
//! facts kept here are then taken once more exactly as the whole answer was,
//! so nothing a whole answer does is left out, only its bytes on the line.
//!
//! What is kept serves only the holding period it was taken in: asked for
//! under another, it is let go. An answer asked for before its scope's kept
//! facts, or its hub's, were let go on purpose is not kept after it
//! (`Ticket`), so nothing let go comes back by an answer that was already on
//! its way. Nothing here outlives the process, and nothing is trusted from
//! it but facts whose signatures were checked as they came.

use crate::HubId;
use fastctx_content::v2::Signed;
use fastctx_platform::sync::Mutex;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The most what is kept takes in all, its bookkeeping counted; the least
/// lately used goes first.
const KEPT_BYTES: usize = 64 << 20;
/// What keeping one stream takes besides its facts and its names.
const PER_STREAM: usize = 256;
/// What keeping one fact takes besides its bytes.
const PER_FACT: usize = 64;
/// The length of the mark a hub gives.
pub(crate) const MARK: usize = 32;
/// How long a letting go is remembered: longer than any asking lasts.
const REMEMBERED: Duration = Duration::from_secs(600);

type Stream = (HubId, String, String);

#[derive(Default)]
pub(crate) struct Proofs {
    kept: Mutex<Kept>,
}

#[derive(Default)]
struct Kept {
    streams: HashMap<Stream, Entry>,
    /// The streams by when each was last used, the least lately first.
    order: BTreeMap<u64, Stream>,
    bytes: usize,
    uses: u64,
    /// When each scope's kept facts, by hub and scope, or each hub's, by hub
    /// alone, were last let go on purpose.
    forgotten: HashMap<(HubId, Option<String>), Instant>,
}

struct Entry {
    proof: Arc<Proof>,
    used: u64,
    bytes: usize,
}

/// A stream's facts as last taken whole, and the mark the hub gave of them.
pub(crate) struct Proof {
    /// The holding period of the scope they were taken in.
    pub(crate) holding: i64,
    pub(crate) mark: [u8; MARK],
    pub(crate) epochs: Vec<Signed>,
    pub(crate) gaps: Vec<Signed>,
}

/// When an asking began: what it brings is kept only where its scope's and
/// its hub's kept facts were not let go on purpose since.
#[derive(Clone, Copy)]
pub(crate) struct Ticket(Instant);

impl Kept {
    fn remove(&mut self, key: &Stream) {
        if let Some(gone) = self.streams.remove(key) {
            self.order.remove(&gone.used);
            self.bytes -= gone.bytes;
        }
    }

    fn touch(&mut self, key: &Stream) {
        self.uses += 1;
        let uses = self.uses;
        if let Some(entry) = self.streams.get_mut(key) {
            self.order.remove(&entry.used);
            entry.used = uses;
            self.order.insert(uses, key.clone());
        }
    }

    fn forget_where(&mut self, what: (HubId, Option<String>), gone: impl Fn(&Stream) -> bool) {
        let now = Instant::now();
        self.forgotten.retain(|_, at| now.duration_since(*at) < REMEMBERED);
        self.forgotten.insert(what, now);
        let keys: Vec<Stream> = self.streams.keys().filter(|key| gone(key)).cloned().collect();
        for key in keys {
            self.remove(&key);
        }
    }
}

fn key(hub: &HubId, scope: &str, stream: &str) -> Stream {
    (hub.clone(), scope.to_string(), stream.to_string())
}

impl Proofs {
    /// The ticket of an asking that begins now.
    pub(crate) fn ticket(&self) -> Ticket {
        Ticket(Instant::now())
    }

    /// The mark of what is kept of the stream, to ask after it with in the
    /// holding period `holding`; what was kept under another is let go.
    pub(crate) fn mark(&self, hub: &HubId, scope: &str, stream: &str, holding: i64) -> Option<[u8; MARK]> {
        let mut kept = self.kept.lock();
        let key = key(hub, scope, stream);
        let proof = kept.streams.get(&key)?.proof.clone();
        if proof.holding != holding {
            kept.remove(&key);
            return None;
        }
        kept.touch(&key);
        Some(proof.mark)
    }

    /// What is kept of the stream under `mark` in the holding period
    /// `holding`, to take again: none where it was let go since it was asked
    /// after, or another answer was kept meanwhile.
    pub(crate) fn of(&self, hub: &HubId, scope: &str, stream: &str, mark: &[u8], holding: i64) -> Option<Arc<Proof>> {
        let kept = self.kept.lock();
        let proof = &kept.streams.get(&key(hub, scope, stream))?.proof;
        (proof.mark == mark && proof.holding == holding).then(|| proof.clone())
    }

    /// Keeps a whole answer, every fact of it checked and taken, unless its
    /// scope's or its hub's kept facts were let go on purpose since `ticket`.
    pub(crate) fn keep(&self, hub: &HubId, scope: &str, stream: &str, ticket: Ticket, proof: Proof) {
        let names = 2 * (hub.as_str().len() + scope.len() + stream.len());
        let facts: usize =
            proof.epochs.iter().chain(&proof.gaps).map(|fact| PER_FACT + fact.fact.len() + fact.signature.len()).sum();
        let bytes = PER_STREAM + names + MARK + facts;
        let mut kept = self.kept.lock();
        let key = key(hub, scope, stream);
        kept.remove(&key);
        let since = |what: &(HubId, Option<String>)| kept.forgotten.get(what).is_some_and(|at| *at >= ticket.0);
        if since(&(hub.clone(), Some(scope.to_string()))) || since(&(hub.clone(), None)) || bytes > KEPT_BYTES {
            return;
        }
        kept.uses += 1;
        let used = kept.uses;
        kept.order.insert(used, key.clone());
        kept.streams.insert(key, Entry { proof: Arc::new(proof), used, bytes });
        kept.bytes += bytes;
        while kept.bytes > KEPT_BYTES {
            let Some((_, least)) = kept.order.first_key_value().map(|(used, key)| (*used, key.clone())) else { break };
            kept.remove(&least);
        }
    }

    /// Lets go what is kept of the stream.
    pub(crate) fn forget(&self, hub: &HubId, scope: &str, stream: &str) {
        self.kept.lock().remove(&key(hub, scope, stream));
    }

    /// Lets go what is kept of every stream of `hub`'s scope `scope`.
    pub(crate) fn forget_scope(&self, hub: &HubId, scope: &str) {
        self.kept
            .lock()
            .forget_where((hub.clone(), Some(scope.to_string())), |(of, within, _)| of == hub && within == scope);
    }

    /// Lets go what is kept of every scope of `hub`.
    pub(crate) fn forget_hub(&self, hub: &HubId) {
        self.kept.lock().forget_where((hub.clone(), None), |(of, _, _)| of == hub);
    }
}
