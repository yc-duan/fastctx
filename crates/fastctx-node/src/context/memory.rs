//! Bodies derived from account records stay in memory on the conversation's
//! host. Persisted context blocks retain only hashes and delivery cursors.

use fastctx_platform::sync::Mutex;
use fastctx_types::{ResidentId, ipc::Failure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Body {
    pub source: String,
    pub text: String,
}
#[derive(Default)]
pub(crate) struct Bodies(Mutex<BTreeMap<(ResidentId, String), Body>>, super::directories::Delivered);

impl Bodies {
    pub(crate) fn has_text(&self, id: &ResidentId, name: &str) -> bool {
        self.0.lock().get(&(id.clone(), name.into())).is_some_and(|body| !body.text.is_empty())
    }

    pub(crate) fn has_source(&self, id: &ResidentId, name: &str, source: &str) -> bool {
        self.0.lock().get(&(id.clone(), name.into())).is_some_and(|body| body.source == source)
    }

    pub(crate) fn remove(&self, id: &ResidentId) {
        self.0.lock().retain(|(resident, _), _| resident != id);
        self.1.remove(id);
    }

    pub(crate) fn confirm_directory(&self, id: &ResidentId, name: &str, revision: u64, hash: &str) {
        if !self.1.confirmed(id, name, revision)
            && let Some((text, _)) = self.with_fact(id, name, hash)
        {
            self.1.confirm(id, name, revision, &text);
        }
    }

    pub(super) fn directory_changes(&self, id: &ResidentId, name: &str, revision: u64, text: &str) -> Option<String> {
        self.1.changes(id, name, revision, text)
    }
    /// Keeps a block's body and what it says changed together: who reads them
    /// (`with_fact`) finds both or neither of a revision.
    pub(super) fn put_with_fact(&self, id: &ResidentId, name: &str, source: &str, text: &str, fact: &str) {
        let mut bodies = self.0.lock();
        let body_key = (id.clone(), name.to_owned());
        let fact_key = (id.clone(), format!("{name}-fact"));
        if bodies.get(&body_key).is_none_or(|body| body.source != source || body.text != text) {
            bodies.insert(body_key, Body { source: source.into(), text: text.into() });
        }
        if bodies.get(&fact_key).is_none_or(|body| body.source != source || body.text != fact) {
            bodies.insert(fact_key, Body { source: source.into(), text: fact.into() });
        }
    }
    /// A block's body and what it says changed, as kept for `source`.
    pub(super) fn with_fact(&self, id: &ResidentId, name: &str, source: &str) -> Option<(String, String)> {
        let bodies = self.0.lock();
        let text = bodies.get(&(id.clone(), name.into())).filter(|body| body.source == source)?.text.clone();
        let fact = bodies
            .get(&(id.clone(), format!("{name}-fact")))
            .filter(|body| body.source == source)
            .map(|body| body.text.clone())
            .unwrap_or_default();
        Some((text, fact))
    }
}

pub(crate) async fn for_session(
    node: &std::sync::Arc<crate::Node>,
    session: &str,
) -> Result<serde_json::Value, Failure> {
    let id = node
        .residents
        .resident_of_thread(session)
        .ok_or_else(|| Failure::new("the Claude session has not been paired"))?;
    // A host snapshot and its background refresh publish the same blocks.
    // Serialize those two writers for this conversation alone.
    let refreshing = node.contexts.refreshing(&id);
    let _refreshing = refreshing.lock().await;
    node.residents.active(&id)?;
    let (about, town) = node.residents.about(&id).ok_or_else(|| Failure::new("unknown conversation"))?;
    if about.host.agent.as_str() != "claude" {
        return Err(Failure::refused("this is not a Claude session"));
    }
    let memory = crate::memories::prepare(node, &id, town.as_ref(), &about.acting);
    super::blocking::with(node, &id, super::refresh_local_now).await.map_err(crate::record_migration::failure)?;
    crate::plan::context(node, &id, &about.acting).await?;
    crate::context::sources::skills(node, &id, &about.acting).await?;
    if let Err(error) = crate::history::context::refresh(node, &id, town.as_ref(), &about.origin, &about.acting).await {
        node.log.line(format_args!("refreshing the history context of {id}: {error}"));
    }
    memory.await;
    super::blocking::with(node, &id, move |node, id| crate::memories::project(node, id, town.as_ref(), &about.acting))
        .await
        .map_err(crate::record_migration::failure)?;
    let bodies: BTreeMap<_, _> = node
        .context_bodies
        .0
        .lock()
        .iter()
        .filter(|((resident, _), _)| resident == &id)
        .map(|((_, name), body)| (name.clone(), body.clone()))
        .collect();
    serde_json::to_value(bodies).map_err(|error| Failure::new(error.to_string()))
}
