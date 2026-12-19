//! The same permission checks, filters and optimistic writes on every client.

#[cfg(feature = "replica")]
mod copies;
mod dialogue;
mod lookup;
mod pages;
#[cfg(feature = "replica")]
pub use copies::{fill_local, records};
pub use lookup::lookup;
pub use pages::Pages;

use crate::{Error, World};
use fastctx_types::{
    AccountName, HubName,
    account_records::{Request, Response},
    accounts::HubAccounts,
    agents::Fact,
    logins::MachineLoginsHeard,
    memories::{
        Action, Answer, Book, Choice, Collection, KIND, Manual, Overview, PERSONAL, Project, Runner, SETTINGS, STATUS,
        Settings, Status, Summary, UPGRADE,
    },
};
use jiff::Timestamp;
use serde::{Serialize, de::DeserializeOwned};

const CHANGED: &str = "memories changed elsewhere; reload before saving";

struct Reader<'a> {
    world: &'a World,
    hub: &'a HubAccounts,
    account: &'a AccountName,
}

pub async fn request(world: &World, hub: &HubName, account: &AccountName, action: Action) -> Result<Answer, Error> {
    let networks = world.accounts().await?;
    let hub = networks
        .hubs
        .iter()
        .find(|h| h.name == *hub && h.logins.contains(account))
        .ok_or_else(|| Error::Other("sign in to this network to manage memories".into()))?;
    if !hub.automatic_memory {
        return Err(Error::Other(UPGRADE.into()));
    }
    let reader = Reader { world, hub, account };
    if matches!(action, Action::Directory { .. } | Action::Page { .. })
        && reader.read::<Settings>(SETTINGS).await?.1.is_some_and(|s| s.import.is_some())
    {
        return Err(Error::Other("finish migrating classic notes before reading memories".into()));
    }
    match action {
        Action::Overview => Ok(Answer::Overview { view: Box::new(reader.overview().await?) }),
        Action::Logins => Ok(Answer::Logins { choices: reader.logins().await? }),
        Action::Directory { key } => reader.collection(&key).await,
        Action::Dialogue { key } => reader.dialogue(key).await,
        Action::Tell { key, expected, id, text } => reader.tell(key, expected, id, text).await,
        Action::Page { key, ids, version } => reader.page(&key, ids, version).await,
        Action::Configure { expected, runner } => {
            let settings = Settings {
                on: true,
                runner,
                legacy_allowance: fastctx_types::memories::compat_daily(),
                since: Timestamp::now(),
                requested: None,
                import: None,
            };
            settings.validate().map_err(Error::Other)?;
            reader.write(SETTINGS, expected, &settings).await
        }
        Action::Migrate { runner } => {
            let now = Timestamp::now();
            let settings = Settings {
                on: true,
                runner,
                legacy_allowance: fastctx_types::memories::compat_daily(),
                since: now,
                requested: None,
                import: Some(now),
            };
            settings.validate().map_err(Error::Other)?;
            reader.write(SETTINGS, None, &settings).await
        }
        Action::Enable { expected, on } => reader.switch(expected, Some(on)).await,
        Action::Run { expected } => reader.switch(expected, None).await,
        Action::Save { key, expected, id, title, text } => reader.save(&key, expected, id, title, text).await,
        Action::Delete { key, expected, id } => reader.write(&key, Some(expected), &Manual::Delete { id }).await,
        Action::Clear { key, expected } => reader.write(&key, Some(expected), &Manual::Clear).await,
    }
}

pub(crate) async fn choices(world: &World, hub: &HubAccounts, account: &AccountName) -> Result<Vec<Choice>, Error> {
    Reader { world, hub, account }.logins().await
}

impl Reader<'_> {
    async fn ask(&self, request: Request) -> Result<Response, Error> {
        self.world.account_records(Some(self.hub.name.clone()), Some(self.account.clone()), request).await
    }

    async fn read<T: DeserializeOwned>(&self, key: &str) -> Result<(Option<u64>, Option<T>), Error> {
        let request = Request::Read { kind: KIND.into(), key: key.into() };
        let Response::Read { record } = self.ask(request).await? else {
            return Err(Error::Unexpected("expected a memory record".into()));
        };
        let version = record.as_ref().map(|r| r.metadata.version);
        let body = record
            .filter(|r| !r.metadata.deleted)
            .map(|r| serde_json::from_value(r.body))
            .transpose()
            .map_err(|e| Error::Other(e.to_string()))?;
        Ok((version, body))
    }

    async fn write(&self, key: &str, expected: Option<u64>, value: &impl Serialize) -> Result<Answer, Error> {
        let body = serde_json::to_value(value).map_err(|e| Error::Other(e.to_string()))?;
        let request = Request::Write { kind: KIND.into(), key: key.into(), expected, body };
        match self.ask(request).await? {
            Response::Written { .. } => Ok(Answer::Saved),
            Response::Conflict { .. } => Err(Error::Other(CHANGED.into())),
            _ => Err(Error::Unexpected("expected a memory write receipt".into())),
        }
    }

    fn projects(&self) -> impl Iterator<Item = Project> {
        self.hub
            .projects
            .iter()
            .filter(|p| {
                p.owner == *self.account
                    || p.granted.contains(self.account)
                    || p.frozen.contains(self.account)
                    || p.shared_on.as_ref().is_some_and(|m| {
                        self.hub
                            .shares
                            .iter()
                            .any(|s| &s.machine == m && s.account == *self.account && s.pending.is_none())
                            || self.hub.members.iter().any(|s| &s.name == m && s.home.as_ref() == Some(self.account))
                    })
            })
            .filter_map(|p| Some(Project { id: p.id.clone()?, name: p.name.clone() }))
    }

    fn project(&self, key: &str) -> Result<Option<Project>, Error> {
        if key == PERSONAL {
            return Ok(None);
        }
        let project = self
            .projects()
            .find(|p| p.id.as_str() == key)
            .ok_or_else(|| Error::Other("this memory project is no longer available".into()))?;
        Ok(Some(project))
    }

    /// An open article is always read against the version shown in its
    /// listing. The hub may return a prefix to bound a page of long text.
    async fn page(&self, key: &str, ids: Vec<u64>, version: u64) -> Result<Answer, Error> {
        let project = self.project(key)?;
        let request = Request::MemoryPage { key: key.into(), version, ids: ids.clone(), known: Vec::new() };
        let Response::Read { record: Some(record) } = self.ask(request).await? else {
            return Err(Error::Other(CHANGED.into()));
        };
        if record.metadata.key != key
            || record.metadata.version != version
            || record.metadata.kind != KIND
            || record.metadata.deleted
        {
            return Err(Error::Other(CHANGED.into()));
        }
        let entries: Vec<fastctx_types::memories::Entry> =
            serde_json::from_value(record.body).map_err(|e| Error::Other(e.to_string()))?;
        if entries.is_empty()
            || entries.len() > ids.len()
            || entries.iter().zip(&ids).any(|(entry, id)| entry.id != *id || entry.reference.is_some())
        {
            return Err(Error::Unexpected("invalid memory page".into()));
        }
        Ok(Answer::Collection { collection: Collection { key: key.into(), version: Some(version), project, entries } })
    }

    async fn book(&self, key: &str) -> Result<(Option<u64>, Book), Error> {
        let project = self.project(key)?;
        let (version, book) = self.read::<Book>(key).await?;
        let mut book = book.unwrap_or_else(|| Book { project: project.clone(), ..Default::default() });
        if book.key() != key {
            return Err(Error::Unexpected("memory collection does not match this project".into()));
        }
        book.project = project;
        Ok((version, book))
    }

    /// Human corrections apply to a stable entry id, even if the organizer
    /// advanced the collection meanwhile. Never retry an uncertain write.
    async fn save(
        &self,
        key: &str,
        expected: Option<u64>,
        id: Option<u64>,
        title: String,
        text: String,
    ) -> Result<Answer, Error> {
        let edit = Manual::Save { id, title, text };
        let mut revision = expected;
        for _ in 0..3 {
            match self.write(key, revision, &edit).await {
                Err(Error::Other(reason)) if reason == CHANGED && id.is_none() => {
                    let (latest, _) = self.book(key).await?;
                    if latest < revision {
                        return Err(Error::Other(CHANGED.into()));
                    }
                    revision = latest;
                }
                result => return result,
            }
        }
        Err(Error::Other(CHANGED.into()))
    }

    async fn collection(&self, key: &str) -> Result<Answer, Error> {
        let (version, mut book) = self.book(key).await?;
        book.entries.sort_by_key(|e| std::cmp::Reverse((e.pinned, e.changed, e.id)));
        Ok(Answer::Collection {
            collection: Collection { key: key.into(), version, project: book.project, entries: book.entries },
        })
    }

    async fn switch(&self, expected: u64, on: Option<bool>) -> Result<Answer, Error> {
        let (version, settings) = self.read::<Settings>(SETTINGS).await?;
        if version != Some(expected) {
            return Err(Error::Other(CHANGED.into()));
        }
        let mut settings = settings.ok_or_else(|| Error::Other("choose a Codex login first".into()))?;
        if let Some(enabled) = on {
            settings.on = enabled;
            settings.requested = None;
        } else {
            if !settings.on {
                return Err(Error::Other("automatic memory is off".into()));
            }
            settings.requested = Some(Timestamp::now());
        }
        self.write(SETTINGS, version, &settings).await
    }

    async fn overview(&self) -> Result<Overview, Error> {
        let listing = self.ask(Request::List { kind: KIND.into() });
        let (control, state, listed) =
            tokio::try_join!(self.read::<Settings>(SETTINGS), self.read::<Status>(STATUS), listing)?;
        let Response::Listed { entries } = listed else {
            return Err(Error::Unexpected("expected the memory index".into()));
        };
        let dialogues = entries
            .iter()
            .filter_map(|e| {
                let key = fastctx_types::memories::dialogue::scope(&e.key)?;
                self.project(key).ok()?;
                Some(Summary { key: key.into(), version: e.version, at: e.at })
            })
            .collect();
        let collections = entries
            .into_iter()
            .filter(|e| fastctx_types::memories::scope_key(&e.key))
            .map(|e| Summary { key: e.key, version: e.version, at: e.at })
            .collect();
        let (version, settings) = control;
        let intake = if version.is_none() {
            let Response::MemoryIntake { intake } = self.ask(Request::MemoryIntake { notes_after: None }).await? else {
                return Err(Error::Unexpected("expected the classic note inventory".into()));
            };
            Some(intake)
        } else {
            None
        };
        Ok(Overview {
            version,
            settings,
            status: state.1,
            collections,
            dialogues,
            projects: self.projects().collect(),
            intake,
        })
    }

    async fn logins(&self) -> Result<Vec<Choice>, Error> {
        let storage = crate::storage::settings(self.world, Some(self.hub.name.clone()), Some(self.account.clone()));
        let (devices, logins) = tokio::try_join!(storage, self.world.agent_logins(None))?;
        let mut choices = Vec::new();
        for answer in logins.machines {
            let MachineLoginsHeard::Answered { logins, .. } = answer else { continue };
            if !logins.background_codex {
                continue;
            }
            let Some(device) = devices.devices.iter().find(|d| d.computer && d.online && d.name == logins.machine)
            else {
                continue;
            };
            if self.hub.shares.iter().any(|s| s.machine == device.name && s.account != *self.account) {
                continue;
            }
            for login in logins.codex.listed.into_iter().filter(|l| l.workbench) {
                let name = match login.identity.map(|id| id.who) {
                    Some(Fact::Known { value }) if !value.logged_in => continue,
                    Some(Fact::Known { value }) => value.email,
                    _ => None,
                };
                let runner = Runner {
                    device: device.id.clone(),
                    machine: device.name.clone(),
                    dir: login.dir,
                    model: None,
                    effort: None,
                };
                let efforts = login
                    .models
                    .iter()
                    .filter(|m| fastctx_types::memories::gpt(&m.model))
                    .map(|m| (m.model.clone(), m.reasoning_efforts.iter().map(|n| n.effort.clone()).collect()))
                    .collect();
                let models =
                    login.models.into_iter().map(|m| m.model).filter(|m| fastctx_types::memories::gpt(m)).collect();
                choices.push(Choice { runner, name, models, efforts });
            }
        }
        Ok(choices)
    }
}
