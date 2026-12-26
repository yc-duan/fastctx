//! Use the same inventory as interactive workbenches. A merged inventory
//! may contain logins visible to several accounts; authorize each one for
//! the account being configured and never join machines by name alone.
use super::{AccountName, Choice, Error, MachineLoginsHeard, Reader, Runner};
use fastctx_types::{
    accounts::{HubAccounts, Level, MemberSeen},
    agents::{Fact, Integration},
    logins::MachineLogins,
    memories::{Handoff, Host, Station},
    storage::{Device, View},
};
use jiff::Timestamp;
use std::collections::{BTreeMap, BTreeSet};

impl Reader<'_> {
    pub(super) async fn logins(&self) -> Result<Vec<Choice>, Error> {
        let storage = crate::storage::settings(self.world, Some(self.hub.name.clone()), Some(self.account.clone()));
        let (devices, logins) = tokio::try_join!(storage, self.world.agent_logins(None))?;
        if devices.network != self.hub.hub || &devices.account != self.account {
            return Err(Error::Other("the account changed while reading workbench logins".to_string()));
        }
        Ok(choices(self.hub, &devices, logins.machines))
    }
}

fn choices(hub: &HubAccounts, storage: &View, machines: Vec<MachineLoginsHeard>) -> Vec<Choice> {
    let account = &storage.account;
    let Some(reader) = hub.accounts.iter().find(|a| &a.name == account && !a.locked) else { return Vec::new() };
    let members = hub.members.iter().map(|m| (&m.name, m)).collect::<BTreeMap<_, _>>();
    let shared = hub.shares.iter().filter(|s| &s.account != account).map(|s| &s.machine).collect::<BTreeSet<_>>();
    let owned = storage.devices.iter().filter(|d| d.computer).map(|d| (&d.name, d)).collect::<BTreeMap<_, _>>();
    let mut current = Vec::new();
    let mut capable = BTreeSet::new();
    for answer in machines {
        let MachineLoginsHeard::Answered { logins, observation } = answer else { continue };
        let Some(&member) = members.get(&logins.machine) else { continue };
        if !member.online || member.managed || !member.kind.is_computer() || !logins.background_codex {
            continue;
        }
        let owned = owned.get(&member.name).copied();
        let device = match observation {
            Some(o)
                if o.source.hub == hub.hub
                    && o.source.written.name == member.name
                    && o.retained_at.is_none()
                    && o.unanswered.is_empty()
                    && o.source.key.starts_with(&member.key)
                    && o.source.key.len() == 43 =>
            {
                o.source.key
            }
            None if hub.me.as_ref() == Some(&member.name) => {
                let Some(key) = hub.here_key.as_ref().or_else(|| owned.map(|d| &d.id)) else { continue };
                if !key.starts_with(&member.key) || key.len() != 43 {
                    continue;
                }
                key.clone()
            }
            _ => continue,
        };
        if owned.is_some_and(|d| d.id != device || !d.online) {
            continue;
        }
        if logins.task_handoff {
            capable.insert(device.clone());
        }
        current.push((member, device, logins));
    }
    let eligible = |d: &&Device| d.computer && !shared.contains(&d.name) && d.online && capable.contains(&d.id);
    let keeper = storage
        .devices
        .iter()
        .filter(eligible)
        .min_by_key(|d| (storage.default_computer.as_ref() != Some(&d.id), !d.here, !d.direct, &d.name))
        .map(|d| Station { device: d.id.clone(), machine: d.name.clone() });
    let mut choices = Vec::new();
    for (member, device, logins) in current {
        let Some(owner) = member.home.as_ref() else { continue };
        let private = owned.contains_key(&member.name) && !shared.contains(&member.name);
        if !private && (!hub.task_handoff || !logins.task_handoff) {
            continue;
        }
        let hands = owner == account
            || hub.shares.iter().any(|s| s.account == *account && s.machine == member.name && s.pending.is_none())
            || reader.level == Level::Super
                && hub.accounts.iter().any(|a| &a.name == owner && a.level != Level::Visitor);
        let extended = hub.codex_providers && logins.codex_providers;
        for (host, login) in workbenches(hub, &logins) {
            let name = match login.identity.as_ref().map(|id| &id.who) {
                Some(Fact::Known { value }) if !value.logged_in => continue,
                Some(Fact::Known { value }) => value.email.clone(),
                _ => None,
            };
            let mut runner = Runner {
                host,
                device: device.clone(),
                machine: member.name.clone(),
                dir: login.dir.clone(),
                via: None,
                model: None,
                effort: None,
            };
            if !private {
                let grant = if hands {
                    None
                } else {
                    let Some(grant) = assistance(hub, account, member, &runner, login.default) else { continue };
                    Some(grant)
                };
                runner.via = Some(Box::new(Handoff {
                    owner: owner.clone(),
                    keeper: keeper.clone(),
                    grant,
                    default_login: login.default,
                }));
            }
            let mut models = Vec::new();
            let mut efforts = BTreeMap::new();
            for model in &login.models {
                if !fastctx_types::memories::model_id(&model.model)
                    || (!extended && !fastctx_types::memories::legacy_model(&model.model))
                {
                    continue;
                }
                let levels = model.reasoning_efforts.iter().map(|n| n.effort.clone()).collect();
                if efforts.insert(model.model.clone(), levels).is_none() {
                    models.push(model.model.clone());
                }
            }
            if models.is_empty() && !extended && !login.models.is_empty() {
                continue;
            }
            choices.push(Choice { runner, name, models, efforts });
        }
    }
    choices
}

fn workbenches<'a>(
    hub: &HubAccounts,
    machine: &'a MachineLogins,
) -> impl Iterator<Item = (Host, &'a fastctx_types::logins::Login)> + use<'a> {
    let gravity = machine.of("antigravity").filter(|_| hub.memory_dream && machine.memory_dream);
    machine
        .codex
        .listed
        .iter()
        .map(|l| (Host::Codex, l))
        .chain(gravity.into_iter().flat_map(|a| a.listed.iter()).map(|l| (Host::Antigravity, l)))
        .filter(|(_, l)| {
            l.workbench && l.integration == Integration::In && l.program_ready.unwrap_or(l.launcher.is_some())
        })
}

fn assistance(
    hub: &HubAccounts,
    account: &AccountName,
    member: &MemberSeen,
    runner: &Runner,
    default: bool,
) -> Option<fastctx_types::access::GrantId> {
    if !runner.host.codex() {
        return None;
    }
    let now = Timestamp::now();
    hub.assists
        .iter()
        .find(|a| {
            a.account == *account
                && a.machine == member.name
                && a.agent.as_str() == runner.host.name()
                && a.until.is_none_or(|until| until > now)
                && runner.matches(a.home.as_deref(), default)
        })?
        .grants
        .first()
        .cloned()
}
