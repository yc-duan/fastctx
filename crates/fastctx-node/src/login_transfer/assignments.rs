//! Assignment records belong to their accounts, not to a computer. Rebind
//! only choices that point to this exact device and login, and use the
//! account's normal versioned writes. A concurrent edit wins over the move.
use super::*;
use fastctx_net::{background, link::Link, memories, storage};
use fastctx_types::{
    background::{Role, SETTINGS, Settings},
    memories::{Runner, dream},
};

struct Move<'a> {
    ticket: &'a Ticket,
    offer: &'a Signed,
    home: &'a Path,
    from: String,
    to: String,
}

impl Move<'_> {
    fn change(&self, choice: &mut Runner) -> bool {
        if choice.via.is_some()
            || choice.host.name() != self.ticket.agent.as_str()
            || choice.device != self.from
            || !self.ticket.homes.contains(&Some(choice.dir.clone()))
        {
            return false;
        }
        choice.dir = self.home.to_owned();
        choice.device.clone_from(&self.to);
        choice.machine.clone_from(&self.ticket.target.name);
        true
    }

    async fn roles(&self, link: &Link) -> Result<(), String> {
        let owner = &self.ticket.owner;
        for role in [Role::Plan, Role::Goal] {
            let (version, current) = background::read::<Settings>(link, owner, SETTINGS, role.key()).await?;
            if let Some(mut current) = current
                && self.change(&mut current.runner)
            {
                let mut body = serde_json::to_value(&current).map_err(|e| e.to_string())?;
                if !current.on {
                    body["login_handoff"] = serde_json::to_value(self.offer).map_err(|e| e.to_string())?;
                }
                background::write(link, owner, SETTINGS, role.key(), version, &body).await?;
            }
        }
        Ok(())
    }

    async fn memory(&self, link: &Link) -> Result<(), String> {
        let owner = &self.ticket.owner;
        let (version, settings) = memories::settings(link, owner).await?;
        let Some(mut settings) = settings else { return Ok(()) };
        let (at, state) = memories::read::<dream::Schedule>(link, owner, dream::KEY).await?;
        let moved_default = self.change(&mut settings.runner);
        let mut changed = moved_default;
        for runner in settings.by_project.values_mut() {
            changed |= self.change(runner);
        }
        if let Some(mut state) = state {
            let moved = self.change(&mut state.runner);
            if (changed || moved) && state.active.is_some() {
                return Err("wait for Dream to finish or cancel the active run before receiving this login".into());
            }
            if moved {
                memories::write(link, owner, dream::KEY, at, &dream::Update::Relocate { runner: state.runner }).await?;
            }
        }
        if changed {
            let mut body = serde_json::to_value(&settings).map_err(|e| e.to_string())?;
            if !settings.on && moved_default {
                body["login_handoff"] = serde_json::to_value(self.offer).map_err(|e| e.to_string())?;
            }
            memories::write(link, owner, fastctx_types::memories::SETTINGS, version, &body).await?;
        }
        Ok(())
    }

    async fn collaboration(&self, link: &Link) -> Result<(), String> {
        let view = link.view();
        let owner = &self.ticket.owner;
        let mut settings = link.collab_read(owner)?.collab;
        let mut changed = false;
        for login in settings
            .callers
            .iter_mut()
            .chain(settings.callees.iter_mut().chain(settings.shelved.iter_mut().flatten()).map(|c| &mut c.login))
        {
            if login.agent == self.ticket.agent
                && self.ticket.homes.contains(&login.home)
                && view.same(&login.machine, &self.ticket.source.name)
            {
                login.machine.clone_from(&self.ticket.target.name);
                login.home = Some(self.home.to_owned());
                changed = true;
            }
        }
        if changed {
            link.collab_write(owner, settings).await?;
        }
        Ok(())
    }
}

pub(super) async fn rebind(link: &Link, ticket: &Ticket, offer: &Signed, home: &Path) -> Result<(), String> {
    let view = link.view();
    ticket.check(&view.hub, &view.directory)?;
    let moving = Move {
        ticket,
        offer,
        home,
        from: storage::id(view.member(&ticket.source.name).ok_or("no source")?),
        to: storage::id(view.member(&ticket.target.name).ok_or("no receiver")?),
    };
    if ticket.agent.as_str() == "codex" {
        moving.memory(link).await?;
        moving.roles(link).await?;
    }
    moving.collaboration(link).await
}
