//! Account storage, device inventory and explicit cleanup actions.

mod catalog;
pub(crate) mod delete;
pub(crate) mod host;
mod inventory;
mod paths;
pub(crate) mod places;
mod recordings;
mod scratch;
pub(crate) use inventory::Inventory;

use std::sync::Arc;

use fastctx_types::data::{DataCall, DataReply};
use fastctx_types::ipc::Failure;

use crate::Node;

pub(crate) async fn answer(node: &Arc<Node>, call: DataCall) -> Result<DataReply, Failure> {
    match call {
        DataCall::LocateFile { original, file } => {
            let link = crate::attachments::originals::link(node, &original)?;
            fastctx_net::storage::files::stored(&link, &original, &file).await
        }
        DataCall::Histories { hub, account, after } => {
            let (link, account) =
                crate::profile::scope(node, &crate::town::caller::Caller::User, hub.as_ref(), account.as_ref())?;
            let node = node.clone();
            let page = fastctx_platform::task::blocking(move || {
                let Some(assets) = &node.assets else { return Err("the local library is unavailable".to_string()) };
                let paused = assets.copies.paused_now();
                fastctx_client::history_index::page(
                    &assets.library,
                    &link,
                    &account,
                    after,
                    |s| paused.contains(&s.key),
                    |_| false,
                )
            })
            .await
            .map_err(Failure::new)?;
            Ok(DataReply::Histories { page })
        }
        DataCall::Storage { hub, account, request } => {
            let (link, account) =
                crate::profile::scope(node, &crate::town::caller::Caller::User, hub.as_ref(), account.as_ref())?;
            let earlier = match *request {
                fastctx_types::storage::Request::Save { .. } => {
                    node.assets.as_ref().and_then(|assets| assets.copies.earlier(&link, &account))
                }
                _ => None,
            };
            let mut answer = match *request {
                fastctx_types::storage::Request::Transfer { transfer }
                    if link.view().me().is_some_and(|me| fastctx_net::storage::id(me) == transfer.computer) =>
                {
                    let original = fastctx_net::storage::files::key(&link, &account, transfer.id.clone())
                        .map_err(Failure::refused)?;
                    crate::attachments::transfers::run(
                        node,
                        &link,
                        &node.machine(),
                        &account,
                        original.opened,
                        *transfer,
                    )
                    .await?
                }
                request => fastctx_net::storage::answer(&link, &account, request).await.map_err(Failure::new)?,
            };
            if let fastctx_types::storage::Answer::Settings { view } = &mut answer
                && view.supported
                && let Some(assets) = &node.assets
            {
                if let Some(old) = earlier {
                    // An explicit reset must survive the next restart.
                    let saving = node.clone();
                    fastctx_platform::task::blocking(move || {
                        if let Some(assets) = &saving.assets
                            && let Err(error) = assets.copies.retire(&old)
                        {
                            saving.log.line(format_args!("retiring a history choice: {error}"));
                        }
                    })
                    .await;
                } else {
                    assets.copies.include_earlier(&link, view);
                }
            }
            Ok(DataReply::Storage { answer: Box::new(answer) })
        }
        DataCall::List { kept: true } => Ok(DataReply::Unmeasured),
        DataCall::List { kept: false } => inventory::inspect(node).await,
        DataCall::ClearScratch { rooms } => {
            Ok(DataReply::ScratchCleared { results: scratch::clear(node, rooms).await })
        }
        DataCall::Delete { names } => Ok(DataReply::Deleted { deletions: delete::delete(node, names).await }),
        DataCall::ClearCache => {
            let root = node.root.join("cache");
            let bytes = fastctx_platform::task::spawn_blocking(move || -> std::io::Result<u64> {
                let viewed = root.join("viewed");
                let mut turn = fastctx_platform::viewed_cache::Turn::acquire(&viewed)?;
                let before = paths::tally(&root)?;
                turn.clear()?;
                for path in paths::entries(&root)? {
                    if path != viewed {
                        fastctx_platform::owned_directory::delete(&path)?;
                    }
                }
                Ok(before.saturating_sub(paths::tally(&root)?))
            })
            .await
            .map_err(|error| Failure::new(error.to_string()))?
            .map_err(|error| Failure::new(format!("clearing this machine's cache: {error}")))?;
            Ok(DataReply::CacheCleared { bytes })
        }
        DataCall::ClearCopies { hub, account, apply, only } => {
            let clearing = node.clone();
            let only: Option<std::collections::BTreeSet<(String, i64)>> =
                only.map(|held| held.into_iter().map(|one| (one.scope, one.holding)).collect());
            let cleared = fastctx_platform::task::spawn_blocking(move || {
                crate::assets::copies::clear(&clearing, &hub, &account, apply, only.as_ref(), None)
            })
            .await
            .map_err(|error| Failure::new(error.to_string()))?
            .map_err(Failure::not_run)?;
            Ok(DataReply::Cleared(cleared))
        }
        DataCall::Undescribed => {
            let scopes = crate::assets::undescribed::read(&node.world.assets())
                .into_iter()
                .map(|(scope, never)| {
                    let conversation = scope.rsplit('/').next().unwrap_or_default().to_string();
                    let kept = fastctx_types::ResidentId::try_from(conversation.as_str())
                        .is_ok_and(|id| node.residents.on_record(&id).is_some());
                    fastctx_types::data::Undescribed { scope, conversation, kept, why: never.why, at: never.at }
                })
                .collect();
            Ok(DataReply::Undescribed { scopes })
        }
        DataCall::Copies => {
            let node = node.clone();
            let accounts = fastctx_platform::task::spawn_blocking(move || crate::assets::copies::report(&node))
                .await
                .map_err(|error| Failure::new(error.to_string()))?;
            Ok(DataReply::Copies { accounts })
        }
        DataCall::SetCopies { hub, account, on, auto } => {
            use crate::assets::copies::State;
            let setting = node.clone();
            let state = (!auto).then_some(if on { State::On } else { State::Paused });
            fastctx_platform::task::spawn_blocking(move || {
                crate::assets::copies::set_here(&setting, &hub, &account, None, state)
            })
            .await
            .map_err(|error| Failure::new(error.to_string()))?
            .map_err(Failure::not_run)?;
            let node = node.clone();
            let accounts = fastctx_platform::task::spawn_blocking(move || crate::assets::copies::report(&node))
                .await
                .map_err(|error| Failure::new(error.to_string()))?;
            Ok(DataReply::Copies { accounts })
        }
        // Older frontends announce focus. Only an explicit choice changes a replica.
        DataCall::AppOpened { .. } => Ok(DataReply::Copies { accounts: Vec::new() }),
        DataCall::GuestDays { days } => {
            if days != 0 && !fastctx_types::data::OUTPUT_DAYS.contains(&days) {
                return Err(Failure::not_run("choose a supported retention period"));
            }
            let world = node.world.clone();
            fastctx_platform::task::blocking(move || crate::retention::set_guest_days(&world, days))
                .await
                .map_err(|e| Failure::new(e.to_string()))?;
            Ok(DataReply::GuestDays { days })
        }
        DataCall::OutputDays { days } => {
            let world = node.world.clone();
            let days = fastctx_platform::task::spawn_blocking(move || match days {
                Some(days) if !fastctx_types::data::OUTPUT_DAYS.contains(&days) => Err(std::io::Error::other(format!(
                    "a job's files stay one of {:?} days",
                    fastctx_types::data::OUTPUT_DAYS
                ))),
                Some(days) => crate::retention::set_days(&world, days).map(|()| days),
                None => crate::retention::days(&world),
            })
            .await
            .map_err(|error| Failure::new(error.to_string()))?
            .map_err(|error| Failure::new(error.to_string()))?;
            Ok(DataReply::OutputDays { days, output_retention: None })
        }
    }
}
