//! Source identity follows existing presence, account ownership, and the
//! start of this stay. A wake never authorizes a later stay or another login.

use super::{Library, Node, batch};
use fastctx_net::{link::Link, memories};
use fastctx_types::{
    AccountName, Address, MachineName, ResidentId, TownName,
    access::{Acting, Purpose},
    ipc::Failure,
    memories::{
        PERSONAL, Position, Project,
        source::{Cursor, Request as Ask, Target, Told},
    },
    remote::{RemoteCall, RemoteReply},
    residents::{About, Now, Origin},
    session::Speaker,
};
use jiff::Timestamp;
use std::sync::Arc;

/// The live receipt and the historical reader must agree on what starts
/// a conversation turn. Reports and messages from unrelated agents do not.
pub(crate) fn authored_input(node: &Node, origin: &Origin, from: &Speaker) -> bool {
    match (origin, from) {
        (_, Speaker::User { .. }) => true,
        (Origin::Colleague { asked_by, .. }, Speaker::Resident { address }) => {
            address == asked_by || node.names().same_address(address, asked_by)
        }
        _ => false,
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Source {
    pub private_chat: bool,
    pub address: Address,
    pub project: Option<Project>,
    pub entered: Timestamp,
    pub input: Option<(fastctx_types::NoticeId, Timestamp)>,
    pub ended: Option<(String, Timestamp)>,
    pub running: Option<String>,
    pub title: Option<String>,
}

impl Source {
    pub fn key(&self) -> &str {
        self.project.as_ref().map_or(PERSONAL, |p| p.id.as_str())
    }

    fn from(
        library: &Library,
        machine: &MachineName,
        about: &About,
        town: Option<&TownName>,
        entered: Option<Timestamp>,
        now: Option<&Now>,
    ) -> Option<Self> {
        if !library.owns(machine, about) {
            return None;
        }
        let entered = entered?.max(about.born_at);
        let project = library.scope(town)?;
        let input = now.and_then(|n| n.latest_input.clone()).filter(|(_, at)| *at >= entered);
        let ended = now
            .and_then(|n| Some((n.last_turn.clone()?, n.last_end.as_ref().map_or(n.since, |end| end.at))))
            .filter(|(_, at)| at.as_second() >= entered.as_second());
        Some(Self {
            private_chat: about.private_chat,
            address: Address { machine: machine.clone(), resident: about.id.clone() },
            project,
            entered,
            input,
            ended,
            running: now.and_then(|n| n.turn.clone()),
            title: now
                .and_then(|n| n.title.as_ref())
                .or(match &about.origin {
                    Origin::Colleague { label, .. } => Some(label),
                    Origin::User => None,
                })
                .filter(|t| !super::evidence::private(t) && !super::evidence::opted_out(t))
                .map(|t| t.chars().take(180).collect()),
        })
    }

    pub fn target(&self, library: &Library, plan: Option<u64>) -> Target {
        Target {
            settings: library.revision,
            resident: self.address.resident.clone(),
            project: self.project.as_ref().map(|p| p.id.clone()),
            entered: self.entered,
            running: self.running.clone(),
            position: Position {
                input: self.input.as_ref().map(|v| v.0.clone()),
                ended: self.ended.as_ref().map(|v| v.0.clone()),
                plan,
            },
        }
    }

    pub fn here(node: &Node, library: &Library, id: &ResidentId) -> Option<Self> {
        let row = node.residents.on_record(id)?;
        if row.removed.is_some()
            || row.sealed.is_some()
            || row.stopped.is_some()
            || !crate::logins::workbench::drives(node, &row.about)
            || matches!(row.about.acting, Acting::Here) && node.links().len() != 1
        {
            return None;
        }
        Self::from(library, &library.link.view().me, &row.about, row.town.as_ref(), row.entered_at, row.now.as_ref())
    }

    pub fn remote(library: &Library, machine: &MachineName, row: &fastctx_types::town::ResidentNow) -> Option<Self> {
        if row.opened_by.is_some()
            || row.benched
            || row.removed.is_some()
            || row.sealed.is_some()
            || row.stopped.is_some()
            || row.moved.is_some()
            || !library.link.view().member(machine).is_some_and(|m| m.online)
        {
            return None;
        }
        Self::from(library, machine, &row.about, row.town.as_ref(), row.entered_at, row.now.as_ref())
    }

    /// Only wait for material that the next read actually needs.
    fn receipt(&self, after: &fastctx_types::memories::source::Cursor, since: Timestamp) -> Option<String> {
        // A follow-up turn can already be running before the last end
        // reaches the timeline. A new input takes precedence during that
        // turn. Otherwise wait for the same end that work::current needs.
        let input = self.input.as_ref().filter(|(id, at)| *at >= since && after.input.as_ref() != Some(id));
        if let Some((turn, at)) = &self.ended
            && (self.running.is_none() || input.is_none())
            && at.as_second() >= since.as_second()
            && after.ended.as_ref() != Some(turn)
        {
            return Some(fastctx_types::likeness::terminal_name(turn));
        }
        input.map(|(id, _)| fastctx_types::likeness::delivery_name(id))
    }

    pub fn current(&self, node: &Node, library: &Library) -> bool {
        self.observed(node, library).as_ref() == Some(self)
    }

    pub fn still_owned(&self, node: &Node, library: &Library) -> bool {
        self.observed(node, library).is_some_and(|new| new.entered == self.entered && new.project == self.project)
    }

    fn observed(&self, node: &Node, library: &Library) -> Option<Self> {
        if !library.current(node) {
            return None;
        }
        if library.link.view().is_me(&self.address.machine) {
            Self::here(node, library, &self.address.resident)
        } else {
            library.link.activity_of(&self.address).and_then(|r| Self::remote(library, &self.address.machine, &r))
        }
    }

    pub async fn ask(
        &self,
        node: &Arc<Node>,
        library: &Library,
        target: &Target,
        after: Cursor,
        since: Timestamp,
    ) -> Result<Told, String> {
        let link = &library.link;
        if self.private_chat || !self.current(node, library) || !library.runner() {
            return Err("the source has changed".into());
        }
        let ask = Ask::Read { target: target.clone(), after: Box::new(after), since };
        let account = &library.account().account;
        if link.view().is_me(&self.address.machine) {
            return served(node, link, account, &link.view().me, ask).await.map_err(|e| e.message);
        }
        let request = RemoteCall::MemorySource { request: Box::new(ask) };
        let response = link
            .call(&self.address.machine, account, Purpose::Agents, request)
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.message)?;
        if !self.current(node, library) {
            return Err("the conversation changed during reading".into());
        }
        match response {
            RemoteReply::MemorySource { answer } => Ok(*answer),
            _ => Err("the source cannot supply memory material".into()),
        }
    }
}

fn authorize(node: &Node, library: &Library, from: &MachineName, target: &Target) -> Result<Source, Failure> {
    let view = library.link.view();
    let stale = || Failure::refused("the conversation or memory assignment changed");
    if !library.current(node)
        || target.settings != library.revision
        || !library.settings.workers().any(|runner| {
            memories::runner(&view, &library.account().account, runner.worker()).is_some_and(|m| m.name == *from)
        })
    {
        return Err(stale());
    }
    let source = Source::here(node, library, &target.resident).ok_or_else(stale)?;
    if source.private_chat || source.target(library, target.position.plan) != *target {
        return Err(stale());
    }
    Ok(source)
}

pub(crate) async fn served(
    node: &Arc<Node>,
    link: &Arc<Link>,
    account: &AccountName,
    from: &MachineName,
    ask: Ask,
) -> Result<Told, Failure> {
    let acting = Acting::one(link.hub().clone(), account.clone());
    let library = node
        .memories
        .for_source(node, &acting, from)
        .filter(|library| Arc::ptr_eq(&library.link, link))
        .ok_or_else(|| Failure::refused("memory is off for this source"))?;
    match ask {
        Ask::Inspect { .. } => Err(Failure::not_run("memory articles no longer store conversation references")),
        Ask::Read { target, after, since } => {
            let source = authorize(node, &library, from, &target)?;
            let since = since.max(source.entered);
            if let Some(batch) = batch::receipt::first(node, &target, &after, since).await {
                authorize(node, &library, from, &target)?;
                return Ok(Told::Page { batch });
            }
            if let Some(name) = source.receipt(&after, since) {
                crate::timeline::reads::await_record(
                    node,
                    &target.resident,
                    &name,
                    std::time::Duration::from_millis(700),
                )
                .await?;
                authorize(node, &library, from, &target)?;
            }
            let (reader, request) = (node.clone(), target.clone());
            let batch = fastctx_platform::task::blocking(move || batch::read(&reader, &request, *after, since)).await?;
            authorize(node, &library, from, &target)?;
            Ok(Told::Page { batch })
        }
    }
}
