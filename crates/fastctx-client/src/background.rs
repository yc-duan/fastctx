//! Each feature decides whether to run and where. They share only the
//! choice of a private workbench login and the account record transport.

use crate::{Error, World};
use fastctx_types::{
    AccountName, Address, HubName,
    account_records::{Request, Response},
    background::{self, Action, Answer, Role, Settings, View, brief::Publication},
};
use jiff::Timestamp;

pub async fn request(world: &World, hub: &HubName, account: &AccountName, action: Action) -> Result<Answer, Error> {
    let networks = world.accounts().await?;
    let selected = networks
        .hubs
        .iter()
        .find(|h| h.name == *hub && h.logins.contains(account))
        .ok_or_else(|| Error::Other("sign in to the account to choose a computer".into()))?;
    if !selected.background_codex {
        return Err(Error::Other(background::UPGRADE.into()));
    }
    let target = Target { world, hub, account };
    let (role, expected, settings) = match action {
        Action::View { role } => return Ok(Answer::View { view: target.settings(role).await? }),
        Action::Logins => {
            return Ok(Answer::Logins { choices: crate::memories::choices(world, selected, account).await? });
        }
        Action::Brief { owner } => return Ok(Answer::Brief { result: target.brief(&owner).await? }),
        Action::Configure { role, expected, runner, illustrate } => {
            if role != Role::Plan && illustrate.is_some() {
                return Err(Error::Other("only a plan summary can have an illustration".into()));
            }
            runner.validate().map_err(Error::Other)?;
            (role, expected, Settings { runner, on: true, since: Timestamp::now(), illustrate })
        }
        Action::Enable { role, expected, on } => {
            let current = target.settings(role).await?;
            if current.version != Some(expected) {
                return Err(changed());
            }
            let mut settings = current.settings.ok_or_else(changed)?;
            settings.on = on;
            (role, Some(expected), settings)
        }
    };
    let body = serde_json::to_value(settings).map_err(|e| Error::Other(e.to_string()))?;
    let write = Request::Write { kind: background::SETTINGS.into(), key: role.key().into(), expected, body };
    match target.ask(write).await? {
        Response::Written { .. } => Ok(Answer::Saved),
        Response::Conflict { .. } => Err(changed()),
        _ => Err(Error::Unexpected("missing assignment receipt".into())),
    }
}

fn changed() -> Error {
    Error::Other("this assignment changed elsewhere; reload before saving".into())
}

struct Target<'a> {
    world: &'a World,
    hub: &'a HubName,
    account: &'a AccountName,
}

impl Target<'_> {
    async fn ask(&self, request: Request) -> Result<Response, Error> {
        self.world.account_records(Some(self.hub.clone()), Some(self.account.clone()), request).await
    }

    async fn settings(&self, role: Role) -> Result<View, Error> {
        let request = Request::ReadOnce { kind: background::SETTINGS.into(), key: role.key().into() };
        let Response::Read { record } = self.ask(request).await? else { return Err(changed()) };
        let version = record.as_ref().map(|r| r.metadata.version);
        let settings = record
            .filter(|r| !r.metadata.deleted)
            .map(|r| serde_json::from_value(r.body))
            .transpose()
            .map_err(|e| Error::Other(e.to_string()))?;
        Ok(View { version, settings })
    }

    async fn brief(&self, owner: &Address) -> Result<Option<Publication>, Error> {
        let request = Request::ReadOnce { kind: background::BRIEF.into(), key: owner.resident.to_string() };
        let Response::Read { record } = self.ask(request).await? else { return Err(changed()) };
        let Some(record) = record.filter(|r| !r.metadata.deleted) else { return Ok(None) };
        let card: Publication = serde_json::from_value(record.body).map_err(|e| Error::Other(e.to_string()))?;
        if card.owner.resident != owner.resident {
            return Ok(None);
        }
        if card.owner.machine != owner.machine {
            let world = self.world.accounts().await?;
            let matches = world
                .hubs
                .iter()
                .filter(|h| h.name == *self.hub && h.logins.contains(self.account))
                .flat_map(|h| &h.members)
                .any(|m| {
                    let same = |n| &m.name == n || m.was.contains(n);
                    same(&card.owner.machine) && same(&owner.machine)
                });
            if !matches {
                return Ok(None);
            }
        }
        if let Some(brief) = &card.brief {
            brief.validate().map_err(Error::Other)?;
        }
        Ok(Some(card))
    }
}

/// A single subscription receives changes to this card and its switch.
/// It never transfers the account's list of other conversations.
pub struct BriefWatch {
    world: World,
    hub: HubName,
    account: AccountName,
    owner: Address,
    watch: crate::account_records::RecordsWatch,
}

impl BriefWatch {
    pub async fn open(world: World, hub: HubName, account: AccountName, owner: Address) -> Result<Self, Error> {
        let watch = world
            .watch_records_for(
                Some(hub.clone()),
                Some(account.clone()),
                background::BRIEF.into(),
                Some(owner.resident.clone()),
            )
            .await?;
        Ok(Self { world, hub, account, owner, watch })
    }

    pub async fn next(&mut self) -> Result<Option<Publication>, Error> {
        self.watch.next().await?;
        let target = Target { world: &self.world, hub: &self.hub, account: &self.account };
        target.brief(&self.owner).await
    }
}
