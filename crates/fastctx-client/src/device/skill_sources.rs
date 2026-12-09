//! The skill sources of the account a device is logged in to
//! (`fastctx_types::skill_sources`). They are records of the account, so a
//! device with no node of its own reads them, and says which the account
//! uses and which skills it picked, over its link to the hub
//! (`fastctx_net::link::skill_sources`), as a node does for its computer. A
//! device has no folders to name as a source.

use super::{Session, failed};
use crate::Error;
use fastctx_net::link::skill_sources as records;
use fastctx_types::AccountName;
use fastctx_types::skill_files::{Reply, Request};

/// What a session keeps read of one account's sources: their records, and
/// the account's own word on them.
#[derive(Clone, Default)]
pub(super) struct Held {
    sources: records::Read,
    said: records::Said,
}

/// Whether `request` is of the account's sources, which the hub leaves to
/// whoever asks.
pub(super) fn asks(request: &Request) -> bool {
    matches!(
        request,
        Request::Sources | Request::UseSource { .. } | Request::SourceFolder { .. } | Request::SourceSkill { .. }
    )
}

/// Answers what is asked of the account's sources: the sources, which are
/// in use and which skills are picked, after the change asked for where one
/// is.
pub(super) async fn asked(session: &Session, account: &AccountName, request: Request) -> Result<Reply, Error> {
    let link = &session.link;
    let mut held = session.skill_sources.lock().get(account).cloned().unwrap_or_default();
    let answered = async {
        match request {
            Request::Sources => {}
            Request::UseSource { source, enabled, off } => {
                let found = records::found(link, account, &mut held.sources).await?;
                let id = records::resolve(&found, &source)?;
                records::use_source(link, account, &id, enabled, off.as_deref()).await?;
            }
            Request::SourceSkill { name, on, source } => {
                let found = records::found(link, account, &mut held.sources).await?;
                let (id, name) = match source {
                    Some(word) => (records::resolve(&found, &word)?, name),
                    None => records::skill_of(&found, &name)
                        .ok_or_else(|| format!("no skill of a source is called {name}"))?,
                };
                let source = found
                    .iter()
                    .find(|one| one.id == id)
                    .ok_or_else(|| fastctx_types::skill_sources::words::unknown(&id))?;
                if !source.items.iter().any(|item| item.name == name) {
                    return Err(format!("{} holds no skill called {name}", source.label));
                }
                records::switch(link, account, source, &name, on).await?;
            }
            Request::SourceFolder { .. } => {
                return Err("a folder is named as a source on the computer it is on".to_string());
            }
            _ => return Err("this is not asked of the account's skill sources".to_string()),
        }
        let (sources, settings, picks) = records::listed(link, account, &mut held.sources, &mut held.said).await?;
        Ok(Reply::Sources { sources, settings, folders: None, picks: Some(picks.on) })
    }
    .await;
    session.skill_sources.lock().insert(account.clone(), held);
    answered.map_err(failed)
}
