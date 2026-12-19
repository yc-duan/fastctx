//! Plan cards are presentation data. Read their original publication time
//! without appending anything to a conversation or waking its host.

use super::memories::Access;
use fastctx_types::{
    Address,
    background::{
        BRIEF, Role, SETTINGS, Settings,
        brief::{Edition, Page, Publication},
    },
    owned_records, plan,
};
use std::collections::BTreeMap;

impl Access<'_> {
    pub(super) fn cards(&self, owner: &Address, before: Option<u64>) -> Result<Page, String> {
        let key = owner.resident.as_str();
        let mut page = Page::default();
        let Some(active) = self.held(SETTINGS, Role::Plan.key())? else { return Ok(page) };
        let settings: Settings = serde_json::from_value(active.body).map_err(|e| e.to_string())?;
        if !settings.on
            || self.records.entries.get(&(owned_records::KIND.into(), key.into())).is_some_and(|r| r.metadata.deleted)
        {
            return Ok(page);
        }
        let Some(plan) = self.records.entries.get(&(plan::KIND.into(), key.into())).filter(|p| !p.metadata.deleted)
        else {
            return Ok(page);
        };
        let Some(latest) = self.held(BRIEF, key)? else { return Ok(page) };
        let store = self.hub.store();
        let directory = &store.book.directory;
        let Some(machine) = directory.member(&owner.machine) else { return Ok(page) };
        if !fastctx_net::memories::private(directory, self.account, &machine.name) {
            return Ok(page);
        }
        let newest: Publication = serde_json::from_value(latest.body.clone()).map_err(|e| e.to_string())?;
        if newest.owner.resident != owner.resident
            || !directory.same(&newest.owner.machine, &owner.machine)
            || newest.at < settings.since
        {
            return Ok(page);
        }
        page.settings = active.metadata.version;
        let (mut rows, earlier) =
            crate::assets::mirror::cards::earlier(&self.hub.assets, self.account, self.opened, &latest, before)?;
        page.before = earlier;
        // An earlier release may have published the latest record before
        // its conversation acquired an asset stream.
        if before.is_none() && rows.iter().all(|r| r.metadata.version != latest.metadata.version) {
            rows.push(latest);
        }
        let mut cards = BTreeMap::<u64, Edition>::new();
        for row in rows {
            let mut card: Publication = serde_json::from_value(row.body).map_err(|e| e.to_string())?;
            if card.owner.resident != owner.resident
                || !directory.same(&card.owner.machine, &owner.machine)
                || card.version > plan.metadata.version
            {
                continue;
            }
            if card.at < settings.since {
                page.before = None;
                continue;
            }
            let Some(brief) = card.brief.as_mut() else { continue };
            brief.validate()?;
            if !settings.illustrated()
                || (brief.pending() && (card.settings != page.settings || card.version != plan.metadata.version))
            {
                brief.picture = None;
            }
            card.owner = owner.clone();
            let published = cards.get(&card.version).map_or(row.metadata.at, |old| old.published);
            cards.insert(card.version, Edition { published, revision: row.metadata.version, card });
        }
        page.cards = cards.into_values().collect();
        Ok(page)
    }
}
