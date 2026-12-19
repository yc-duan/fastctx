//! Follow the most recent plan cards. An older page is needed only
//! when the visible transcript predates the earliest known card.
use super::{Address, BriefWatch, Ctx, Reader, Sub, Timestamp};
use fastctx_types::background::{
    Action, Answer,
    brief::{Edition, Page, Publication},
};
use std::collections::BTreeMap;

pub(crate) struct Update {
    reader: Reader,
    page: Option<Page>,
    before: Option<u64>,
}

#[derive(Default)]
pub(crate) struct Cards {
    reader: Option<Reader>,
    settings: u64,
    entries: BTreeMap<u64, Edition>,
    before: Option<u64>,
}

impl Cards {
    pub(crate) fn apply(&mut self, ctx: &Ctx, owner: &Address, update: Update) {
        if Reader::here(ctx, owner).as_ref() != Some(&update.reader) {
            return;
        }
        let Some(page) = update.page else {
            *self = Self::default();
            return;
        };
        let same = self.reader.as_ref() == Some(&update.reader) && page.settings == self.settings;
        if update.before.is_some() && (!same || update.before != self.before) {
            return;
        }
        if !same {
            self.entries.clear();
            self.settings = page.settings;
            self.reader = Some(update.reader);
        }
        if !same
            || update.before.is_some()
            || self.entries.is_empty()
            || (!page.cards.is_empty() && !page.cards.iter().any(|c| self.entries.contains_key(&c.card.version)))
        {
            self.before = page.before;
        }
        for mut row in page.cards {
            if &row.card.owner != owner || row.card.brief.is_none() {
                continue;
            }
            if let Some(old) = self.entries.get_mut(&row.card.version) {
                old.published = old.published.min(row.published);
                old.card.at = old.published;
                if old.revision >= row.revision {
                    continue;
                }
                row.published = old.published;
            }
            row.card.at = row.published;
            self.entries.insert(row.card.version, row);
        }
    }

    pub(crate) fn visible(&self, ctx: &Ctx, owner: &Address) -> Vec<&Publication> {
        if self.reader.is_none() || self.reader != Reader::here(ctx, owner) {
            return Vec::new();
        }
        self.entries.values().map(|row| &row.card).collect()
    }

    pub(crate) fn following(&self, ctx: &Ctx, address: &Address, first: Option<Timestamp>) -> Vec<Sub> {
        let Some(reader) = Reader::here(ctx, address) else { return Vec::new() };
        let identity = format!(
            "cards:{address}:{}:{}:{}:{}:{}:{}:{}",
            reader.id,
            reader.account,
            reader.opened,
            reader.device.0,
            reader.device.1,
            reader.source.0,
            reader.source.1
        );
        let owner = address.clone();
        let who = reader.clone();
        let mut subs = vec![Sub::new(identity.clone(), move |world, tell| async move {
            let mut again = fastctx_client::Again::default();
            loop {
                let error =
                    match BriefWatch::open(world.clone(), who.hub.clone(), who.account.clone(), owner.clone()).await {
                        Ok(mut updates) => loop {
                            match updates.next_page().await {
                                Ok(page) => {
                                    again.came();
                                    if !tell.tell(Update { reader: who.clone(), page: Some(page), before: None }) {
                                        return;
                                    }
                                }
                                Err(e) => break e,
                            }
                        },
                        Err(e) => e,
                    };
                if !tell.tell(Update { reader: who.clone(), page: None, before: None }) || error.is_refused() {
                    return;
                }
                again.broke(error.to_string());
                again.pause(&world, None).await;
            }
        })];
        if let Some(before) = self.before
            && let Some(first) = first
            && self.reader.as_ref() == Some(&reader)
            && self.entries.values().next().is_none_or(|row| first <= row.published)
        {
            let owner = address.clone();
            subs.push(Sub::new(format!("{identity}:{}:{before}", self.settings), move |world, tell| async move {
                let action = Action::BriefPage { owner, before };
                if let Ok(Answer::BriefPage { page }) =
                    fastctx_client::background::request(&world, &reader.hub, &reader.account, action).await
                {
                    tell.tell(Update { reader, page: Some(page), before: Some(before) });
                }
            }));
        }
        subs
    }
}
