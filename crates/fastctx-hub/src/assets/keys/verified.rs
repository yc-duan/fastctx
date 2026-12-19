//! Reuse successful descriptor verifications within one immutable keyring.
//! A directory change always requires a fresh access decision.

use fastctx_platform::{readings, sync::Mutex};
use sha2::{Digest, Sha256};
use std::sync::OnceLock;

const SLOTS: usize = 16_384;

#[derive(Default)]
pub(super) struct Verified {
    entries: OnceLock<Mutex<Vec<Option<[u8; 32]>>>>,
}

impl Verified {
    pub fn contains_or_verify(&self, statement: &[u8], word: &[u8], verify: impl FnOnce() -> bool) -> bool {
        let digest: [u8; 32] = Sha256::new()
            .chain_update((statement.len() as u64).to_le_bytes())
            .chain_update(statement)
            .chain_update(word)
            .finalize()
            .into();
        let slot = usize::from(u16::from_le_bytes([digest[0], digest[1]])) % SLOTS;
        let entries = self.entries.get_or_init(|| Mutex::new(vec![None; SLOTS]));
        if entries.lock()[slot] == Some(digest) {
            readings::counter("hub.assets.scope.reused").add(1);
            return true;
        }
        readings::counter("hub.assets.scope.verified").add(1);
        if !verify() {
            return false;
        }
        entries.lock()[slot] = Some(digest);
        true
    }
}
