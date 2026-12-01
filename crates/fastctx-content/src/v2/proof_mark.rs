//! The mark of a stream's signed facts: one value for all its epochs and
//! gap facts as one reading found them. A device that took them whole asks
//! with the mark whether they still stand, and is told so in a word rather
//! than given every fact again.

use super::{Library, Signed};
use crate::Result;
use fastctx_storage::rusqlite::{OptionalExtension, params};
use sha2::{Digest, Sha256};

const MARK: &[u8] = b"fastctx-succession-mark/1";
const SAME: &[u8] = b"fastctx-succession-same/1";

/// A stream's facts as one reading found them, and their mark.
pub struct MarkedSuccession {
    pub epochs: Vec<Signed>,
    pub gaps: Vec<Signed>,
    pub mark: [u8; 32],
}

/// What a hub signs to say that the facts of `mark` are all the stream's
/// facts as it answers.
pub fn same_statement(mark: &[u8]) -> Vec<u8> {
    [SAME, mark].concat()
}

impl Library {
    /// The signed descriptors of `stream`'s epochs, in order, and its gap
    /// facts, read in one transaction with the library's generation, and
    /// the mark of exactly these under `owner`: another reading gives the
    /// same mark only where it finds the same facts in the same library.
    pub fn succession_marked(&self, owner: &[u8], scope: &str, stream: &str) -> Result<MarkedSuccession> {
        // A library that has none yet is given its generation first, so every
        // mark is bound to the generation it was read under.
        self.generation()?;
        let (owner, scope, stream) = (owner.to_vec(), scope.to_string(), stream.to_string());
        Ok(self.database().read_now(move |db| {
            // One snapshot for the three readings: a fact written between
            // them belongs to the next asking whole.
            let reading = db.unchecked_transaction()?;
            let generation: Option<Vec<u8>> = reading
                .prepare_cached("SELECT value FROM stamps WHERE name = ?1")?
                .query_row([super::changes::GENERATION], |row| row.get(0))
                .optional()?;
            let rows = |sql: &str| -> fastctx_storage::Result<Vec<Signed>> {
                let mut statement = reading.prepare_cached(sql)?;
                let rows = statement
                    .query_map(params![scope, stream], |row| Ok(Signed { fact: row.get(0)?, signature: row.get(1)? }))?;
                Ok(rows.collect::<std::result::Result<_, _>>()?)
            };
            let epochs = rows(
                "SELECT e.fact, e.signature FROM hub_epochs e JOIN streams s ON s.id = e.stream JOIN scopes c ON c.id = s.scope
                 WHERE c.key = ?1 AND s.name = ?2 ORDER BY e.epoch",
            )?;
            let gaps = rows(
                "SELECT g.fact, g.signature FROM gaps g JOIN streams s ON s.id = g.stream JOIN scopes c ON c.id = s.scope
                 WHERE c.key = ?1 AND s.name = ?2 ORDER BY g.epoch, g.from_sequence",
            )?;
            let mut hasher = Sha256::new();
            let mut part = |bytes: &[u8]| {
                hasher.update((bytes.len() as u64).to_le_bytes());
                hasher.update(bytes);
            };
            part(MARK);
            part(generation.as_deref().unwrap_or_default());
            part(&owner);
            part(scope.as_bytes());
            part(stream.as_bytes());
            for facts in [&epochs, &gaps] {
                part(&(facts.len() as u64).to_le_bytes());
                for fact in facts.iter() {
                    part(&fact.fact);
                }
            }
            let mark = hasher.finalize().into();
            Ok(MarkedSuccession { epochs, gaps, mark })
        })?)
    }
}
