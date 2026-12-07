//! Resolve a skill through the conversation's pinned working place.
use super::*;
use fastctx_types::{
    access::{HubAccount, Purpose},
    placement::{Location, Resource},
    remote::{RemoteCall, RemoteReply},
    skill_files::{Reply, Request},
};

pub(super) async fn locate(
    node: &Arc<Node>,
    caller: &Caller,
    link: &Arc<Link>,
    account: &AccountName,
    name: &str,
) -> Result<(Skill, Option<Location>), Failure> {
    let scope = HubAccount { hub: link.membership().id, account: account.clone() };
    let owner = match caller {
        Caller::Resident(owner) => Some(owner.clone()),
        Caller::User => None,
        _ => return Err(Failure::refused("skill folders are read by an account's conversation or user")),
    };
    let prepared = if let Some(owner) = &owner
        && node.is_me(&owner.machine)
    {
        let (about, _) =
            node.residents.about(&owner.resident).ok_or_else(|| Failure::new("the conversation is unavailable"))?;
        crate::placement::location::prepare(node, &owner.resident, &about.origin, &about.acting).await?
    } else {
        None
    };
    let asker = crate::admission::Asker {
        machine: node.machine(),
        hub: scope.hub.clone(),
        account: scope.account.clone(),
        hands: true,
        born: None,
    };
    let Some(owner) = owner else {
        return copies::prepare(node, &asker, None, name, None).await.map(|(skill, path)| (skill, Some(path)));
    };
    let (placement, machine) = if link.view().shared_records {
        if crate::placement::owned(crate::authorization::current_view(link)?.me(), account) {
            return copies::prepare(node, &asker, Some(&owner), name, None)
                .await
                .map(|(skill, path)| (skill, Some(path)));
        }
        let location =
            prepared.ok_or_else(|| Failure::not_run("there is no eligible computer for this account's skill files"))?;
        (0, location.machine)
    } else {
        let (placement, place) = crate::placement::location::read_place(link, &scope, &owner).await?;
        let placement =
            placement.ok_or_else(|| Failure::not_run("the conversation has no working-copy location yet"))?;
        let machine = place
            .and_then(|place| place.machine)
            .ok_or_else(|| Failure::not_run("there is no online working computer for this skill folder"))?;
        (placement, machine)
    };
    node.authorize_machine(&Acting::one(scope.hub.clone(), scope.account.clone()), &machine.clone().into())?;
    let (skill, version) =
        if link.view().skill_tree { tree(link, account, name).await? } else { record(link, account, name).await? };
    let resource = Resource::Skill { name: name.into(), version };
    let location = if node.is_me(&machine) {
        crate::placement::prepare_copy(node, &asker, owner, placement, resource).await?
    } else {
        let facts = link
            .call(&machine, account, Purpose::Look, RemoteCall::Facts)
            .await
            .map_err(|error| Failure::new(error.to_string()))??;
        if !matches!(facts,RemoteReply::Facts(facts) if facts.plan_copies) {
            return Err(Failure::not_run("update the working computer to use skill folders"));
        }
        match crate::record_changes::transport::linked(
            link,
            &machine,
            account,
            Purpose::Hands,
            RemoteCall::WorkingCopy { owner, placement, resource },
        )
        .await?
        {
            RemoteReply::WorkingCopy { location } => location,
            _ => return Err(Failure::new("the working computer did not return the skill path")),
        }
    };
    Ok((skill, Some(location)))
}

/// The skill `name` as a hub that keeps skills as trees has it: its newest
/// version, and its `SKILL.md` as it is written.
async fn tree(link: &Arc<Link>, account: &AccountName, name: &str) -> Result<(Skill, u64), Failure> {
    let failed = |error: String| Failure::new(error);
    let head = match link.skill_files(account, Request::Tree { name: name.into() }).await.map_err(failed)? {
        Reply::Tree { head: Some(head), .. } if !head.retired => head,
        Reply::Tree { .. } => return Err(Failure::not_run(skills::words::missing(name))),
        _ => return Err(Failure::new("the hub did not return the skill")),
    };
    let read = Request::ReadFile { name: name.into(), path: "SKILL.md".into() };
    let text = match link.skill_files(account, read).await.map_err(failed)? {
        Reply::File { file: Some(file), .. } => {
            String::from_utf8_lossy(&file.bytes().map_err(failed)?.unwrap_or_default()).into_owned()
        }
        _ => String::new(),
    };
    let skill = Skill { name: name.into(), description: head.description.clone(), instructions: text, files: None };
    Ok((skill, head.version))
}

/// The skill `name` as a hub that keeps each skill as one record has it.
async fn record(link: &Arc<Link>, account: &AccountName, name: &str) -> Result<(Skill, u64), Failure> {
    let snapshot = match link
        .skill_files(account, Request::Read { name: name.into() })
        .await
        .map_err(|error| Failure::new(error.to_string()))?
    {
        Reply::Read { snapshot } => snapshot,
        _ => return Err(Failure::new("the hub did not return the skill")),
    };
    let skill = snapshot.skill.ok_or_else(|| Failure::not_run(skills::words::missing(name)))?;
    let version = snapshot.metadata.ok_or_else(|| Failure::new("the skill has no version"))?.version;
    Ok((skill, version))
}
