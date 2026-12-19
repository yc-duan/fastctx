//! Work is always bound to a captured account and selected item revisions.

use super::{Area, Content, Settings, Who};
use crate::{view::Ask, words::Words};
use fastctx_client::{
    World,
    storage::{self, FileAction},
};
use fastctx_types::{
    Address,
    access::Written,
    data::{DataCall, DataReply, DeletionOutcome},
    storage::{Conversation, Entry, Policy},
};

pub(super) enum Update {
    Read(Result<Box<Content>, String>),
    Done(Result<String, String>),
    Review(Result<fastctx_types::data::Cleared, String>),
    ChooseTalk(Result<Vec<Conversation>, String>),
}

pub(super) fn load(area: Area, who: Option<Who>) -> Ask {
    Ask::new(move |world| async move {
        Update::Read(read(&world, area, who).await.map(Box::new).map_err(|e| e.to_string()))
    })
}

async fn read(world: &World, area: Area, who: Option<Who>) -> Result<Content, fastctx_client::Error> {
    let mut data = Content::default();
    if matches!(area, Area::Disk | Area::Working) {
        let DataReply::Listed(space) = world.data(DataCall::List { kept: false }).await? else {
            return Err(fastctx_client::Error::Unexpected("device usage".into()));
        };
        data.space = Some(space);
    } else if let Some(who) = who {
        let view = storage::settings(world, Some(who.hub), Some(who.account)).await?;
        if view.network != who.id {
            return Err(fastctx_client::Error::Other("the network changed".into()));
        }
        if view.supported {
            match area {
                Area::Files => data.files = storage::files(world, &view).await?,
                Area::History => data.history = storage::histories(world, &view).await?,
                _ => {}
            }
        }
        data.view = Some(view);
    }
    Ok(data)
}

pub(super) fn save(view: Settings, policy: Policy, w: Words) -> Ask {
    Ask::new(move |world| async move {
        Update::Done(
            storage::save(&world, &view, policy)
                .await
                .map(|_| w.pick("设置已保存", "Settings saved").to_owned())
                .map_err(|e| e.to_string()),
        )
    })
}

pub(super) enum FileChange {
    Move(String),
    Keep(bool),
    Delete,
    Draft(Address),
}

pub(super) fn files(view: Settings, entries: Vec<Entry>, change: FileChange, w: Words) -> Ask {
    Ask::new(move |world| async move {
        for (i, entry) in entries.iter().enumerate() {
            let result = match &change {
                FileChange::Draft(address) => storage::add_to_draft(&world, &view, entry, address).await.map(drop),
                method => {
                    let action = match method {
                        FileChange::Move(id) => FileAction::Move(id),
                        FileChange::Keep(on) => FileAction::Keep(*on),
                        FileChange::Delete => FileAction::Delete,
                        FileChange::Draft(_) => unreachable!(),
                    };
                    storage::change(&world, &view, entry, action).await.map(drop)
                }
            };
            if let Err(why) = result {
                return Update::Done(Err(format!("{i}/{} · {} · {why}", entries.len(), entry.file.file.name)));
            }
        }
        let note = if matches!(change, FileChange::Draft(_)) {
            w.pick("已添加到草稿，尚未发送", "Added to draft, not sent")
        } else {
            w.pick("已更新", "Updated")
        };
        Update::Done(Ok(note.to_owned()))
    })
}

pub(super) fn delete(who: Who, addresses: Vec<Address>, w: Words) -> Ask {
    Ask::new(move |world| async move {
        let mut queued = 0;
        for (i, address) in addresses.iter().enumerate() {
            let target = Written { name: address.machine.clone(), hub: Some(who.hub.clone()) };
            match world.forget_conversation(address.resident.clone(), target).await {
                Ok(fastctx_types::management::Forgetting::Queued) => queued += 1,
                Ok(_) => {}
                Err(why) => return Update::Done(Err(format!("{i}/{} · {address} · {why}", addresses.len()))),
            }
        }
        let note = if queued == 0 {
            w.pick("删除请求已确认", "Deletion acknowledged").to_owned()
        } else {
            format!("{} {queued}", w.pick("重新连接后删除", "Queued for deletion"))
        };
        Update::Done(Ok(note))
    })
}

pub(super) fn local(call: DataCall, w: Words) -> Ask {
    Ask::new(move |world| async move {
        let note = match world.data(call).await {
            Ok(DataReply::ScratchCleared { results } | DataReply::Deleted { deletions: results }) => {
                let failed: Vec<_> = results
                    .into_iter()
                    .filter_map(|result| match result.outcome {
                        DeletionOutcome::Deleted { .. } => None,
                        DeletionOutcome::Failed { why } | DeletionOutcome::Refused { why } => {
                            Some(format!("{} · {why}", result.name))
                        }
                    })
                    .collect();
                if let Some(first) = failed.first() {
                    Err(format!("{} {} · {first}", w.pick("未清理", "Kept"), failed.len()))
                } else {
                    Ok(w.pick("清理完成", "Cleared").into())
                }
            }
            Ok(DataReply::CacheCleared { .. }) => Ok(w.pick("已清理浏览缓存", "Viewer cache cleared").into()),
            Ok(DataReply::GuestDays { .. } | DataReply::OutputDays { .. }) => {
                Ok(w.pick("保留期限已更新", "Retention updated").into())
            }
            Ok(_) => Err("unexpected reply to a storage change".into()),
            Err(why) => Err(why.to_string()),
        };
        Update::Done(note)
    })
}
