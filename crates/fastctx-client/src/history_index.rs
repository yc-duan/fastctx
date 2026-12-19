//! Account-scoped directory pages for the storage view. Metadata can
//! arrive ahead of a history. Never claim that a title implies a copy.

use crate::timeline_copy::read_by;
use fastctx_content::v2::{ConversationMeta, HeldScope, Kind as _, Library};
use fastctx_net::link::Link;
use fastctx_types::{
    AccountName,
    data::CopyHeld,
    residents::About,
    storage::{Conversation, HistoryPage},
};
use serde_json::Value;

const PAGE: usize = 64;

/// Name a real conversation by its title, first words or stable id.
pub fn title(named: Option<&str>, first: Option<&str>, id: &str) -> String {
    named
        .into_iter()
        .chain(first)
        .map(str::trim)
        .find(|text| !text.is_empty())
        .unwrap_or(id)
        .lines()
        .next()
        .unwrap_or(id)
        .chars()
        .take(180)
        .collect()
}

pub fn page(
    library: &Library,
    link: &Link,
    account: &AccountName,
    after: Option<String>,
    paused: impl Fn(&HeldScope) -> bool,
    revoked: impl Fn(&str) -> bool,
) -> Result<HistoryPage, String> {
    let view = link.view();
    if !view.logged_in(&view.me, account) {
        return Err("sign in to see this account's conversations".into());
    }
    let held =
        library.held_page(view.hub.as_str(), after.as_deref().unwrap_or(""), PAGE + 1).map_err(|e| e.to_string())?;
    let next = (held.len() > PAGE).then(|| held[PAGE - 1].key.clone());
    let mut entries = Vec::new();
    for scope in held.into_iter().take(PAGE) {
        if revoked(&scope.key)
            || !fastctx_types::assets::of_conversation(&scope.key)
            || !read_by(&view.directory, &scope, std::slice::from_ref(account), Some(account))
        {
            continue;
        }
        let facts = library.page(&scope.key, ConversationMeta::STREAM, None, 16).map_err(|e| e.to_string())?;
        let body = |key: &str| facts.iter().find(|e| e.item == key.as_bytes()).map(|e| e.body.as_slice());
        let item = |key: &str| body(key).and_then(|bytes| serde_json::from_slice::<Value>(bytes).ok());
        let Some(about) = body("about").and_then(|bytes| serde_json::from_slice::<About>(bytes).ok()) else { continue };
        if scope.key.rsplit('/').next() != Some(about.id.as_str()) {
            continue;
        }
        let Some(place) = item("place") else { continue };
        let Some(machine) = place["machine"].as_str().and_then(|v| v.parse().ok()) else { continue };
        let machine = view.canonical(&machine).clone();
        let local = view.is_me(&machine);
        let size = library.history_size(&scope).map_err(|e| e.to_string())?;
        let cached = (!local && size.bytes() > 0 && paused(&scope))
            .then(|| CopyHeld { scope: scope.key.clone(), holding: scope.holding });
        let named = item("title");
        let label = match &about.origin {
            fastctx_types::residents::Origin::Colleague { label, .. } => Some(label.as_str()),
            _ => named.as_ref().and_then(|v| v["title"].as_str()),
        };
        let title = title(label, place["first_words"].as_str(), about.id.as_str());
        if revoked(&scope.key) {
            continue;
        }
        entries.push(Conversation {
            key: fastctx_types::storage::history_key(&scope.key),
            title,
            resident: about.id,
            machine,
            agent: about.host.agent,
            project: place["project"].as_str().and_then(|v| v.parse().ok()),
            archived: item("archived").is_some_and(|a| a["at"].is_string()),
            active_ms: place["active_ms"].as_i64().unwrap_or_else(|| about.born_at.as_millisecond()),
            local,
            readable: size.timeline,
            bytes: size.bytes(),
            cached,
        });
    }
    Ok(HistoryPage { entries, after: next })
}
