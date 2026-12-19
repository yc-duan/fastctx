//! Reuse stored originals in new and existing drafts without downloading them.

use crate::{
    app::Ctx,
    kit::panel::{Item, Menu},
    text,
    words::Words,
};
use fastctx_client::{World, storage};
use fastctx_types::{
    AccountName, Address, HubName,
    access::{Acting, HubAccount},
    storage::{Entry, View},
    town::MachineWho,
};
use std::sync::Arc;

#[derive(Clone)]
pub(crate) struct Original {
    pub view: Arc<View>,
    pub entry: Arc<Entry>,
}

impl Original {
    pub fn belongs(&self, account: &HubAccount) -> bool {
        self.view.network == account.hub && self.view.account == account.account
    }
    pub fn name(&self) -> &str {
        &self.entry.file.file.name
    }
}

pub(crate) fn account(ctx: &Ctx, who: &Address) -> Option<(HubName, AccountName)> {
    let world = ctx.world.as_ref()?;
    let active = world
        .who
        .machines
        .iter()
        .filter_map(|m| match m {
            MachineWho::Answered { reply, .. } => Some(&reply.residents),
            _ => None,
        })
        .flatten()
        .find(|r| r.about.machine == who.machine && r.about.id == who.resident)
        .map(|r| &r.about.acting);
    let accounts = super::settings::accounts(ctx);
    let mut eligible = accounts.iter().filter(|a| match active {
        Some(Acting::Accounts { accounts }) => accounts.iter().any(|l| l.hub == a.id && l.account == a.account),
        _ => true,
    });
    let first = eligible.next()?;
    if eligible.next().is_some() {
        let chosen = super::settings::who(ctx)?;
        if matches!(active,Some(Acting::Accounts{accounts}) if !accounts.iter().any(|a|a.hub==chosen.id&&a.account==chosen.account))
        {
            return None;
        }
        return Some((chosen.hub, chosen.account));
    }
    Some((first.hub.clone(), first.account.clone()))
}

pub(crate) fn label(w: &Words) -> &'static str {
    w.pick("从已存文件添加", "Add stored file")
}

pub(crate) async fn picker(world: &World, account: (HubName, AccountName), w: Words) -> Result<Menu<Original>, String> {
    let (hub, name) = account;
    let view = Arc::new(storage::settings(world, Some(hub), Some(name)).await.map_err(|e| e.to_string())?);
    let choices = storage::files(world, &view)
        .await
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|entry| {
            let detail = format!("{}  {}", entry.file.name, text::size(entry.file.file.size));
            let name = entry.file.file.name.clone();
            Item::new(name, Original { view: view.clone(), entry: Arc::new(entry) }).about(detail)
        })
        .collect::<Vec<_>>();
    if choices.is_empty() {
        return Err(w.pick("还没有已存文件", "No stored files yet").into());
    }
    Ok(Menu::new(format!("{} · {}", label(&w), view.account), choices).finding())
}
