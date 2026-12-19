//! Publishing a directory edit requires both its database transaction and
//! the independent witness. A failed witness cannot undo the transaction.

use super::{BookEdit, Store, rows::Changes};
use std::io;

pub(super) enum Failure {
    Write(io::Error),
    Witness(io::Error),
}

impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Self {
        Self::Write(error)
    }
}

impl Store {
    pub fn save_book(&mut self) -> io::Result<()> {
        self.commit_directory(false)
    }

    /// Settings and their audit must move together, including during repair.
    pub(crate) fn save_hub_and_book(&mut self) -> io::Result<()> {
        self.commit_directory(true)
    }

    fn commit_directory(&mut self, settings: bool) -> io::Result<()> {
        self.renew_shares()?;
        let edit = self.book_rows.effective(std::mem::take(&mut self.book_edit));
        let publishing = self.publishing.clone();
        let _changing = self.changes_authority(&edit).then(|| publishing.write());
        let mut changes = Changes { bodies: self.body_changes(&edit)?, ..Changes::default() };
        let next = settings.then(|| self.hub_rows.stage(&self.metadata.hub, &mut changes)).transpose()?;
        if let Err(failure) = self.book_rows.save_with(
            &self.metadata.shelf,
            self.witness.as_deref(),
            &mut self.metadata.book,
            changes,
            &edit,
        ) {
            if settings {
                self.hub_rows.lost();
            }
            return Err(match failure {
                Failure::Write(error) => error,
                Failure::Witness(error) => match self.restore_directory(settings) {
                    Ok(()) => io::Error::other(format!(
                        "the hub could not update its witness; the previous directory was restored: {error}"
                    )),
                    Err(restore) => io::Error::other(format!(
                        "the directory commit is unconfirmed: its witness failed ({error}) and the previous directory could not be restored ({restore})"
                    )),
                },
            });
        }
        if let Some(next) = next {
            self.hub_rows.committed(next);
        }
        self.metadata.book_saves += 1;
        self.publish_edit(true, settings, false, &edit);
        Ok(())
    }

    /// No reader has been given this edit yet. Write the last published
    /// snapshot back before returning a refusal, even if the hub restarts
    /// before the next edit. Append a new chain entry, never rewind the
    /// witness. The normal catch-up path covers both commits.
    fn restore_directory(&mut self, settings: bool) -> io::Result<()> {
        let committed = self.published.as_ref().ok_or_else(|| io::Error::other("no published directory"))?.load_full();
        let mut book = committed.book.clone();
        let bodies = match &self.bodies {
            Some(bodies) => bodies.changes(&book.directory)?,
            None => Vec::new(),
        };
        let mut changes = Changes { bodies, ..Changes::default() };
        let next = settings.then(|| self.hub_rows.stage(&committed.hub, &mut changes)).transpose()?;
        self.book_rows.save_with(&self.metadata.shelf, None, &mut book, changes, &BookEdit::Full).map_err(
            |failure| match failure {
                Failure::Write(error) | Failure::Witness(error) => error,
            },
        )?;
        if let Some(next) = next {
            self.hub_rows.committed(next);
        }
        Ok(())
    }

    /// Bodies' members as the directory about to be saved has them, where an
    /// edit may have changed them (design §6.2): a whole save, or one of the
    /// shares or the machines; an account's own edit keeps who it is.
    fn body_changes(&self, edit: &BookEdit) -> io::Result<Vec<crate::assets::bodies::BodyChange>> {
        match &self.bodies {
            Some(bodies) if edit.may_change_bodies() => bodies.changes(&self.book.directory),
            _ => Ok(Vec::new()),
        }
    }

    /// New shares waiting, and those whose basis this directory no longer
    /// has, wait at a revision of this save (design §6.3).
    fn renew_shares(&mut self) -> io::Result<()> {
        // This save takes the chain's next number.
        let seq = self
            .metadata
            .shelf
            .0
            .read_now(crate::assets::chain::latest)
            .map_err(io::Error::other)?
            .map_or(0, |(seq, _)| seq)
            + 1;
        if crate::shares::renew(&mut self.book.directory, seq) {
            self.book_edit = BookEdit::Full;
        }
        Ok(())
    }
}
