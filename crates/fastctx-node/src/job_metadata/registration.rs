//! A freshly reserved job has no pre-SQL sidecars. Remember its full
//! incarnation only in the bounded migration cache, never by short ID.
//! After eviction or restart the ordinary migration checks still apply.

use super::{Job, OWED, io, records};
use fastctx_types::NoticeId;
use std::path::Path;

impl Job {
    pub(crate) fn newly_reserved(&self) -> io::Result<()> {
        let (_, scope) = records::locate(&self.directory)?;
        let world = crate::record_migration::world(&self.directory)?;
        crate::record_migration::scheduler::ready(&world, &scope, &self.prefix);
        Ok(())
    }

    /// Persist the dispatch identity and completion route before spawning
    /// the supervisor. A renamed owner's old room can be a different scope.
    pub(crate) fn accept_dispatch(
        &self,
        incoming: &Path,
        body: &[u8],
        dispatch: &NoticeId,
        debt: Option<&[u8]>,
    ) -> io::Result<()> {
        let (directory, family, key) = records::items::prepare(incoming)?;
        if directory.path() != self.directory.path() {
            if let Some(debt) = debt {
                self.put_raw("owed", debt)?;
            }
            records::items::create(incoming, body)?;
            return self.put_raw("run-request", dispatch.as_str().as_bytes());
        }
        let listed = self.record.to_string_lossy().into_owned();
        let bytes = body.len() + listed.len() * 2 + key.len() + 512;
        let (id, body, owed, debt) =
            (dispatch.to_string(), body.to_vec(), self.family("owed"), debt.map(<[u8]>::to_vec));
        self.change("run-request", bytes, move |rows, request| {
            if rows.exists(&family, &key)? {
                return Err(fastctx_storage::Error::new(
                    "this dispatch was already accepted; its previous execution was not repeated",
                ));
            }
            if let Some(debt) = debt {
                rows.put_raw(&owed, "value", &debt)?;
                rows.put(OWED, &listed, &listed)?;
            }
            rows.put_raw(&family, &key, &body)?;
            rows.put_raw(request, "value", id.as_bytes())
        })
    }
}
