//! The account's skills as its sessions have them (`fastctx_types::skills`,
//! `world-user-config.md`, 技能): the names and sentences of the skills of
//! the one account a conversation works for, in its "skills" context, brought
//! up to date as the user changes them; and a skill read whole, by whoever
//! works for that account and no one else.

mod following;

pub(crate) use following::follow;

use std::sync::Arc;

use fastctx_net::link::Link;
use fastctx_types::AccountName;
use fastctx_types::access::{Acting, HubAccount};
use fastctx_types::account_records::{Request, Response};
use fastctx_types::ipc::Failure;
use fastctx_types::skills::{self, Index, Skill};

pub(crate) mod cache;
pub(crate) mod copies;
pub(crate) mod folder;
mod location;
pub(crate) mod sources;
pub(crate) mod trees;
use crate::Node;
use crate::town::caller::Caller;
use location::locate;

/// The one account `acting` works for, with its hub's link: a conversation
/// of no account, or of several, has no skills.
fn account_of(node: &Node, acting: &Acting) -> Option<(Arc<Link>, AccountName)> {
    let Acting::Accounts { accounts } = acting else { return None };
    let [account] = accounts.as_slice() else { return None };
    node.link_of(&account.hub).map(|link| (link, account.account.clone()))
}

/// The index of `account`'s skills: its own, as its hub keeps them, and the
/// skills of the sources it uses (`sources::listed`), which are left out
/// where they cannot be read now.
async fn index(node: &Node, link: &Link, account: &AccountName) -> Result<(Index, String), String> {
    let (mut index, version) = own(link, account).await?;
    let taken: std::collections::BTreeSet<String> = index.skills.iter().map(|listed| listed.name.clone()).collect();
    match sources::listed(node, link, account, &taken).await {
        Ok((listed, said)) if !said.is_empty() => {
            index.skills.extend(listed);
            Ok((index, format!("{version}+{said}")))
        }
        Ok(_) => Ok((index, version)),
        Err(error) => {
            node.log.line(format_args!("reading the skill sources of {account}: {error}"));
            Ok((index, version))
        }
    }
}

/// The account's own skills, as its hub keeps them: every skill not taken
/// down where the hub keeps skills as trees, else the index record.
async fn own(link: &Link, account: &AccountName) -> Result<(Index, String), String> {
    if link.view().skill_tree {
        let request = fastctx_types::skill_files::Request::Trees;
        let fastctx_types::skill_files::Reply::Trees { heads } = link.skill_files(account, request).await? else {
            return Err("the hub did not list the skills".into());
        };
        let skills: Vec<skills::Listed> = heads
            .into_iter()
            .filter(|head| !head.retired)
            .map(|head| skills::Listed { name: head.name, description: head.description })
            .collect();
        let version = fastctx_types::skill_tree::digest_of(
            &serde_json::to_vec(&skills.iter().map(|listed| (&listed.name, &listed.description)).collect::<Vec<_>>())
                .map_err(|error| error.to_string())?,
        );
        return Ok((Index { skills }, version));
    }
    let read = Request::Read { kind: skills::INDEX_KIND.into(), key: skills::INDEX_KEY.into() };
    match link.account_records(account, read).await? {
        Response::Read { record: Some(record) } if !record.metadata.deleted => Ok((
            serde_json::from_value(record.body).map_err(|error| format!("reading the skills' index: {error}"))?,
            record.metadata.version.to_string(),
        )),
        Response::Read { .. } => Ok((Index::default(), String::new())),
        other => Err(format!("the hub answered reading the skills with {other:?}")),
    }
}

/// What a conversation working for `acting` is told of its skills, whether
/// that is the latest known still as it is written, and whose they are;
/// `None` when its hub cannot be asked now, and it keeps what it was told.
pub(crate) async fn context(
    node: &Node,
    acting: &Acting,
) -> Option<(Index, String, cache::Current, Option<HubAccount>)> {
    let none = || Some((Index::default(), String::new(), cache::Current::always(), None));
    let Some((link, account)) = account_of(node, acting) else { return none() };
    // An account its hub no longer has keeps no skills; its hub is not asked.
    if crate::authorization::current_view(&link).is_ok_and(|view| view.account(&account).is_none()) {
        return none();
    }
    let whose = HubAccount { hub: link.membership().id, account: account.clone() };
    match cache::get_current(node, &link, &account).await {
        Ok((held, current)) => Some((held.index, held.version, current, Some(whose))),
        Err(failed) => {
            if failed.news {
                node.log.line(format_args!("reading the skills of {account}: {}", failed.error));
            }
            None
        }
    }
}

/// The names and sentences of the skills of the one account `acting` works
/// for, as a conversation's slash menu lists them; none when its hub cannot
/// be asked now.
pub(crate) async fn listed(node: &Node, acting: &Acting) -> Vec<skills::Listed> {
    let Some((link, account)) = account_of(node, acting) else { return Vec::new() };
    if crate::authorization::current_view(&link).is_ok_and(|view| view.account(&account).is_none()) {
        return Vec::new();
    }
    cache::get(node, &link, &account).await.map(|held| held.index.skills).unwrap_or_default()
}

/// The skill `name` of the account `caller` works for, whole.
pub(crate) async fn read(
    node: &Arc<Node>,
    caller: &Caller,
    name: &str,
) -> Result<(Skill, Option<fastctx_types::placement::Location>), Failure> {
    let (link, account) = crate::profile::scope(node, caller, None, None)?;
    // A skill of a source in use, read where it is, as the index has it now:
    // made again first where what it rests on changed since, a source let
    // go of among it.
    let _ = cache::get(node, &link, &account).await;
    if let Some(usable) = sources::usable(node, &link, &account, name) {
        return sources::read(node, &usable, name)
            .map(|(skill, location)| (skill, Some(location)))
            .map_err(Failure::not_run);
    }
    if !fastctx_types::skill_tree::valid_name(name) {
        return Err(Failure::not_run(skills::words::missing(name)));
    }
    if link.view().skill_files {
        return locate(node, caller, &link, &account, name).await;
    }
    let read = Request::Read { kind: skills::KIND.into(), key: name.into() };
    match link.account_records(&account, read).await.map_err(Failure::new)? {
        Response::Read { record: Some(record) } if !record.metadata.deleted => serde_json::from_value(record.body)
            .map(|skill| (skill, None))
            .map_err(|error| Failure::new(format!("reading the skill {name}: {error}"))),
        Response::Read { .. } => Err(Failure::not_run(skills::words::missing(name))),
        other => Err(Failure::new(format!("the hub answered reading the skill {name} with {other:?}"))),
    }
}
