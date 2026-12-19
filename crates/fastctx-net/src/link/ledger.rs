//! The projects' ledgers at the hub, as this machine reads and writes them.
//! Entries come back as their authors signed them, each checked here.

use fastctx_types::MachineName;
use fastctx_types::access::TownId;
use jiff::Timestamp;

use super::Link;
use crate::ledger::{Entry, File};
use crate::sign::Signed;
use crate::wire::{Question, Told};

/// Entries of a project, each with its number, and whether more follow.
pub type Page = (Vec<PageItem>, bool);

/// One entry of a page, in its place. One whose signature does not check
/// out is kept in its place with why, so what follows it can still be
/// taken in order; it is never used.
pub struct PageItem {
    pub seq: u64,
    pub entry: Option<Entry>,
    pub signed: Signed,
    pub refused: Option<String>,
}

impl Link {
    /// An entry of `town` by this machine, written now.
    pub fn entry(&self, town: &TownId, machines: Option<Vec<MachineName>>, files: Vec<File>) -> Entry {
        Entry {
            submission: None,
            hub: self.inner.hub.clone(),
            town: town.clone(),
            author: self.inner.me(),
            key: self.inner.key.public(),
            at: Timestamp::now(),
            machines,
            files,
        }
    }

    /// Signs an entry as this machine.
    pub fn sign_entry(&self, entry: &Entry) -> Signed {
        crate::ledger::sign(&self.inner.key, entry)
    }

    /// Keeps an entry in its project's ledger at the hub. Returns its number.
    pub async fn ledger_write(&self, town: &TownId, entry: Signed) -> Result<u64, String> {
        self.ledger_submit(town, entry, None).await
    }

    /// Updates the fields visible to the editor without discarding unseen locations.
    pub async fn ledger_submit(
        &self,
        town: &TownId,
        entry: Signed,
        edit: Option<crate::ledger::ProjectEdit>,
    ) -> Result<u64, String> {
        let mut edit = edit;
        if let Some(editor) = &edit {
            let view = self.view();
            if !view.project_edits {
                self.check_legacy_edit(town, editor, &entry).await?;
                edit = None;
            }
        }
        match self.inner.ask(Question::LedgerWrite { town: town.clone(), entry, edit }).await? {
            Told::Written { seq } => Ok(seq),
            _ => Err("the hub answered something else".to_string()),
        }
    }

    /// An older hub replaces the whole record. Verify the editor has a
    /// complete copy before letting it replace any locations. Limit raw
    /// reads to the project owner's eligible computer and skip note bodies.
    async fn check_legacy_edit(
        &self,
        town: &TownId,
        edit: &crate::ledger::ProjectEdit,
        proposed: &Signed,
    ) -> Result<(), String> {
        const PARTIAL: &str =
            "this hub needs a complete project record; edit on the owner's computer or update the hub";
        let view = self.view();
        if !view.project_memory
            || !view.member_keeps_project(&view.me, town)
            || view.project(town).is_none_or(|p| p.owner != edit.account)
            || view.me().and_then(|m| m.home.as_ref()) != Some(&edit.account)
        {
            return Err(PARTIAL.into());
        }
        let index = self.project_index(&edit.account, town).await?;
        let path = fastctx_types::project::record_path(index.record.version);
        let proposed: Entry = proposed.claim().map_err(|e| e.to_string())?;
        let [file] = proposed.files.as_slice() else { return Err(PARTIAL.into()) };
        let next: fastctx_types::project::Record = serde_json::from_slice(&file.bytes.0).map_err(|e| e.to_string())?;
        if next.version.checked_sub(1) != Some(index.record.version) {
            return Err("another version of the project's record was written already".into());
        }
        let mut end = index.seq;
        let mut window = 8_u64;
        while end > 0 {
            let start = end.saturating_sub(window);
            let mut after = start;
            while after < end {
                let (page, _, through) = self.ledger_projection(town, after).await?;
                if through <= after {
                    return Err(PARTIAL.into());
                }
                for file in page.into_iter().filter_map(|item| item.entry).flat_map(|entry| entry.files) {
                    if file.path != path {
                        continue;
                    }
                    let old: fastctx_types::project::Record =
                        serde_json::from_slice(&file.bytes.0).map_err(|e| e.to_string())?;
                    let same = |a: &MachineName, b: &MachineName| view.same(a, b);
                    if old.machines != index.record.machines
                        || old.places != index.record.places
                        || old.canon != next.canon
                        || (!edit.machines
                            && (old.machines.len() != next.machines.len()
                                || !old.machines.iter().zip(&next.machines).all(|(a, b)| same(a, b))))
                        || (!edit.places && old.places != next.places)
                    {
                        return Err(PARTIAL.into());
                    }
                    return Ok(());
                }
                after = through;
            }
            end = start;
            window = window.saturating_mul(2);
        }
        Err(PARTIAL.into())
    }

    /// The legacy catalog, with each project's latest entry. Current hubs
    /// list projects available to this machine's accounts.
    pub async fn ledger_towns(&self) -> Result<Vec<(TownId, u64)>, String> {
        match self.inner.ask(Question::LedgerTowns).await? {
            Told::Towns { towns } => Ok(towns),
            _ => Err("the hub answered something else".to_string()),
        }
    }

    /// Every project this machine may use, without subscribing to their
    /// ledgers.
    pub async fn ledger_catalog(&self) -> Result<Vec<(TownId, u64)>, String> {
        match self.inner.ask(Question::LedgerCatalog).await? {
            Told::Towns { towns } => Ok(towns),
            _ => Err("the hub answered something other than the projects".to_string()),
        }
    }

    /// The entries of a project after `after`.
    pub async fn ledger_read(&self, town: &TownId, after: u64) -> Result<Page, String> {
        let answer = self.inner.ask(Question::LedgerRead { town: town.clone(), after }).await?;
        self.page(town, answer)
    }

    /// History's old revisions stay at the hub; current documents have their
    /// own replica stream. The cursor accounts for omitted history entries.
    pub async fn ledger_projection(&self, town: &TownId, after: u64) -> Result<(Vec<PageItem>, bool, u64), String> {
        if !self.view().shared_records {
            let (items, more) = self.ledger_read(town, after).await?;
            let through = items.last().map_or(after, |item| item.seq);
            return Ok((items, more, through));
        }
        let answer = self.inner.ask(Question::LedgerProjection { town: town.clone(), after }).await?;
        let Told::LedgerProjection { entries, through, more } = answer else {
            return Err("the hub did not return a project projection".into());
        };
        if through < after || entries.iter().any(|(seq, _)| *seq <= after || *seq > through) {
            return Err("the project projection has an invalid cursor".into());
        }
        let (items, more) = self.page(town, Told::Entries { entries, more })?;
        if items
            .iter()
            .any(|item| item.entry.as_ref().is_some_and(|entry| crate::topic_history::has_history(&entry.files)))
        {
            return Err("the project projection unexpectedly included historical document bodies".into());
        }
        Ok((items, more, through))
    }

    /// None means no control connection, or that it ended before answering.
    /// Refusals and invalid answers remain errors, not offline cache hits.
    pub async fn try_ledger_catalog(&self) -> Result<Option<Vec<(TownId, u64)>>, String> {
        let Some(connection) = self.inner.connection() else { return Ok(None) };
        match self.inner.ask_on(connection, Question::LedgerCatalog).await? {
            Some(Told::Towns { towns }) => Ok(Some(towns)),
            None => Ok(None),
            _ => Err("the hub answered something other than the projects".to_string()),
        }
    }

    /// Reads and checks a page of a project without waiting for
    /// reconnection. None has the same connection meaning as
    /// `try_ledger_catalog`.
    pub async fn try_ledger_read(&self, town: &TownId, after: u64) -> Result<Option<Page>, String> {
        let Some(connection) = self.inner.connection() else { return Ok(None) };
        let Some(answer) = self.inner.ask_on(connection, Question::LedgerRead { town: town.clone(), after }).await?
        else {
            return Ok(None);
        };
        self.page(town, answer).map(Some)
    }

    /// The entries an answer holds, each checked.
    fn page(&self, town: &TownId, answer: Told) -> Result<Page, String> {
        let (entries, more) = match answer {
            Told::Entries { entries, more } => (entries, more),
            _ => return Err("the hub answered something else".to_string()),
        };
        let hub = &self.inner.hub;
        let read = entries
            .into_iter()
            .map(|(seq, signed)| match crate::ledger::open(&signed, hub, town) {
                Ok(entry) => PageItem { seq, entry: Some(entry), signed, refused: None },
                Err(error) => PageItem { seq, entry: None, signed, refused: Some(error) },
            })
            .collect();
        Ok((read, more))
    }
}
