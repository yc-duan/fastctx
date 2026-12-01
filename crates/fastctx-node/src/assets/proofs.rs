//! What this machine last took whole of each stream's succession, kept in
//! memory with the mark the hub gave of it. Asked after again with the mark,
//! a hub that finds the stream's facts unchanged says so in a word; the
//! facts kept here are then taken once more exactly as the whole answer was,
//! so nothing a whole answer does is left out, only its bytes on the line.
//!
//! Nothing here outlives the process, and nothing is trusted from it but
//! facts whose signatures were checked as they came.

use crate::HubId;
use fastctx_content::v2::Signed;
use fastctx_platform::sync::Mutex;
use std::collections::HashMap;

/// The most the kept facts take in all; the least lately used go first.
const KEPT_BYTES: usize = 64 << 20;

type Stream = (HubId, String, String);

#[derive(Default)]
pub(crate) struct Proofs {
    kept: Mutex<Kept>,
}

#[derive(Default)]
struct Kept {
    streams: HashMap<Stream, Proof>,
    bytes: usize,
    /// Counts uses, to tell which was used least lately.
    uses: u64,
}

struct Proof {
    mark: Vec<u8>,
    epochs: Vec<Signed>,
    gaps: Vec<Signed>,
    bytes: usize,
    used: u64,
}

impl Proofs {
    /// The mark of what is kept of the stream, to ask after it with.
    pub(crate) fn mark(&self, hub: &HubId, scope: &str, stream: &str) -> Option<Vec<u8>> {
        let mut kept = self.kept.lock();
        kept.uses += 1;
        let uses = kept.uses;
        let proof = kept.streams.get_mut(&(hub.clone(), scope.to_string(), stream.to_string()))?;
        proof.used = uses;
        Some(proof.mark.clone())
    }

    /// The facts kept under `mark`, to take again: none where they were let
    /// go since they were asked after, or another answer was kept meanwhile.
    pub(crate) fn of(&self, hub: &HubId, scope: &str, stream: &str, mark: &[u8]) -> Option<(Vec<Signed>, Vec<Signed>)> {
        let kept = self.kept.lock();
        let proof = kept.streams.get(&(hub.clone(), scope.to_string(), stream.to_string()))?;
        (proof.mark == mark).then(|| (proof.epochs.clone(), proof.gaps.clone()))
    }

    /// Keeps a whole answer, every fact of it checked and taken, under the
    /// mark the hub gave of it.
    pub(crate) fn keep(
        &self,
        hub: &HubId,
        scope: &str,
        stream: &str,
        mark: Vec<u8>,
        epochs: Vec<Signed>,
        gaps: Vec<Signed>,
    ) {
        let bytes =
            mark.len() + epochs.iter().chain(&gaps).map(|fact| fact.fact.len() + fact.signature.len()).sum::<usize>();
        if bytes > KEPT_BYTES {
            self.forget(hub, scope, stream);
            return;
        }
        let mut kept = self.kept.lock();
        kept.uses += 1;
        let proof = Proof { mark, epochs, gaps, bytes, used: kept.uses };
        if let Some(before) = kept.streams.insert((hub.clone(), scope.to_string(), stream.to_string()), proof) {
            kept.bytes -= before.bytes;
        }
        kept.bytes += bytes;
        while kept.bytes > KEPT_BYTES {
            let Some(least) = kept.streams.iter().min_by_key(|(_, proof)| proof.used).map(|(key, _)| key.clone())
            else {
                break;
            };
            if let Some(gone) = kept.streams.remove(&least) {
                kept.bytes -= gone.bytes;
            }
        }
    }

    /// Lets go what is kept of the stream.
    pub(crate) fn forget(&self, hub: &HubId, scope: &str, stream: &str) {
        let mut kept = self.kept.lock();
        if let Some(gone) = kept.streams.remove(&(hub.clone(), scope.to_string(), stream.to_string())) {
            kept.bytes -= gone.bytes;
        }
    }

    /// Lets go what is kept of every stream of the scope.
    pub(crate) fn forget_scope(&self, scope: &str) {
        let mut kept = self.kept.lock();
        let gone: Vec<Stream> = kept.streams.keys().filter(|(_, of, _)| of == scope).cloned().collect();
        for key in gone {
            if let Some(gone) = kept.streams.remove(&key) {
                kept.bytes -= gone.bytes;
            }
        }
    }
}
