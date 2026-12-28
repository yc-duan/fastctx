//! A single piece can travel with the owning write. Larger projections
//! are staged first and stay pinned until the owner commits as usual.

use super::{Database, Error, IN_PARTS, PIECE, Priority, Reference, Result, Staged};
use fastctx_storage::rusqlite::Connection;

pub(crate) enum Attached {
    Ready(Staged),
    One { reference: Reference, manifest: Vec<u8>, piece: (String, Vec<u8>) },
}

impl Attached {
    pub(crate) fn prepare(db: &Database, scope: &str, bytes: Vec<u8>, priority: Priority) -> Result<Self> {
        if !Self::fits(bytes.len()) {
            return super::stage(db, scope, bytes, priority).map(Self::Ready);
        }
        Self::one(bytes)
    }

    pub(crate) fn fits(len: usize) -> bool {
        (1..=PIECE).contains(&len) && !IN_PARTS.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub(crate) fn one(bytes: Vec<u8>) -> Result<Self> {
        if !(1..=PIECE).contains(&bytes.len()) {
            return Err(Error::new("expected one projection piece"));
        }
        let reference = Reference { hash: super::hash(&bytes), bytes: bytes.len() as u64 };
        let manifest = super::encoded(&[&reference.hash])?;
        let piece = (reference.hash.clone(), bytes);
        Ok(Self::One { reference, manifest, piece })
    }

    pub(crate) fn admission(&self) -> usize {
        match self {
            Self::Ready(_) => 0,
            Self::One { manifest, piece, .. } => manifest.len() + piece.1.len() + 256,
        }
    }

    /// No intermediate pin is needed: a sweep can see the new piece only
    /// after this transaction has also installed its root.
    pub(crate) fn install(&self, db: &Connection, scope: &str) -> Result<&Reference> {
        match self {
            Self::Ready(staged) => Ok(&staged.reference),
            Self::One { reference, manifest, piece } => {
                if db.is_autocommit() {
                    return Err(Error::new("a projection requires its owning transaction"));
                }
                let before = db.total_changes();
                super::put_manifest(db, scope, reference, manifest)?;
                super::put_pieces(db, scope, reference, std::slice::from_ref(piece))?;
                super::completed(db, scope, reference)?;
                // A stale progress frame need not acquire a root. Include
                // any pieces it did write in the next collection.
                if db.total_changes() != before {
                    super::changed(db, scope)?;
                }
                Ok(reference)
            }
        }
    }

    pub(crate) fn finish(&self, db: &Connection, scope: &str) -> Result<()> {
        if let Self::Ready(staged) = self {
            super::finish(db, scope, staged)?;
        }
        Ok(())
    }
}
