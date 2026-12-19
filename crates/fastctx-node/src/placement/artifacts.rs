//! Immutable evidence folders use the same account, location and Hands gate as
//! mutable working copies. Their bodies travel from memory to the working node.
use crate::{Node, admission::Asker};
use fastctx_types::{
    Address, ResidentId,
    access::{Acting, HubAccount, Purpose},
    ipc::Failure,
    placement::{Location, Resource},
    remote::{RemoteCall, RemoteReply},
    residents::Origin,
    skill_files::File,
};
use std::sync::Arc;

pub(crate) struct Lease {
    pub location: Location,
    scope: HubAccount,
    owner: Address,
    version: u64,
}
fn failure(error: impl std::fmt::Display) -> Failure {
    Failure::new(error.to_string())
}
pub(crate) async fn lease(
    node: &Arc<Node>,
    id: &ResidentId,
    origin: &Origin,
    acting: &Acting,
    scope: HubAccount,
) -> Result<Lease, Failure> {
    let link = node.link_of(&scope.hub).ok_or_else(|| failure("the evidence hub is unavailable"))?;
    let owner = Address { machine: node.machine(), resident: id.clone() };
    if link.view().shared_records {
        let location = crate::replicas::location::prepare(node, id, &Origin::User, acting, &scope, Resource::Directory)
            .await?
            .ok_or_else(|| Failure::not_run("there is no eligible computer for the evidence files"))?;
        return Ok(Lease { location, scope, owner, version: 0 });
    }
    // A legacy hub keeps the working directory in the plan's record.
    // Preparing it writes the conversation's local receipt as well.
    let location = {
        let _gate = node.places.using(id.as_str()).await;
        node.residents.active(id)?;
        let _through = fastctx_platform::doing::held_through("goal-legacy-placement");
        super::location::prepare(node, id, origin, acting)
            .await?
            .ok_or_else(|| Failure::not_run("there is no online working computer for the evidence files"))?
    };
    let (version, place) = super::location::read_place(&link, &scope, &owner).await?;
    if place.is_none_or(|place| place.machine.as_ref() != Some(&location.machine)) {
        return Err(Failure::not_run("the working location changed before evidence preparation"));
    }
    Ok(Lease {
        location,
        scope,
        owner,
        version: version.ok_or_else(|| failure("the working location has no version"))?,
    })
}
impl Lease {
    pub(crate) fn file(&self, key: &str, name: &str) -> Result<String, Failure> {
        validate_key(key)?;
        fastctx_types::skill_files::validate_path(name).map_err(failure)?;
        Ok(format!("{}/artifacts/{key}/{name}", self.location.path.trim_end_matches('/')))
    }
    pub(crate) async fn publish(&self, node: &Arc<Node>, key: String, files: Vec<File>) -> Result<Location, Failure> {
        let resource = Resource::Files { key, files };
        if node.is_me(&self.location.machine) {
            let asker = Asker {
                machine: node.machine(),
                hub: self.scope.hub.clone(),
                account: self.scope.account.clone(),
                hands: true,
                born: None,
            };
            return super::prepare_copy(node, &asker, self.owner.clone(), self.version, resource).await;
        }
        let link = node.link_of(&self.scope.hub).ok_or_else(|| failure("the evidence hub is unavailable"))?;
        match crate::record_changes::transport::linked(
            &link,
            &self.location.machine,
            &self.scope.account,
            Purpose::Hands,
            RemoteCall::WorkingCopy { owner: self.owner.clone(), placement: self.version, resource },
        )
        .await?
        {
            RemoteReply::WorkingCopy { location } => Ok(location),
            _ => Err(failure("the working computer did not acknowledge the evidence folder")),
        }
    }
}
pub(crate) fn validate_key(key: &str) -> Result<(), Failure> {
    if key.is_empty() || key.len() > 128 || !key.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-') {
        return Err(failure("invalid artifact folder key"));
    }
    Ok(())
}
pub(crate) async fn put(
    node: &Arc<Node>,
    directory: std::path::PathBuf,
    owner: &Address,
    account: &HubAccount,
    key: String,
    files: Vec<File>,
) -> Result<Location, Failure> {
    validate_key(&key)?;
    let size = fastctx_types::skill_files::validate_files(&files).map_err(failure)?;
    // The room left on its disk, and the path as the World writes it, are asked of the disk.
    let (available, written) = {
        let (measuring, target) = (directory.clone(), directory.join("artifacts").join(&key));
        fastctx_platform::task::blocking(move || {
            (fastctx_platform::space::available(&measuring), crate::world::native(&target))
        })
        .await
    };
    let maximum = (fastctx_platform::memory::physical().map_err(failure)? / 128).min(available.map_err(failure)? / 128);
    if size > maximum {
        return Err(failure(format!("the evidence folder exceeds this computer's {maximum}-byte allowance")));
    }
    let target = directory.join("artifacts").join(&key);
    // The deletion gate belongs to the conversation or guest room. A
    // separate gate named after a file would not keep that room alive.
    let room = crate::data::places::of_path(node, &directory).ok_or_else(|| failure("invalid evidence directory"))?;
    let gate = node.places.using(&room).await;
    if node.is_me(&owner.machine) {
        node.residents.active(&owner.resident)?;
    }
    super::ownership::verify(node, &directory, account, owner)?;
    let location = Location { machine: node.machine(), path: written };
    fastctx_platform::task::spawn_blocking(move || {
        let _gate = gate;
        if fastctx_platform::disk::is_there(&target) {
            if super::files::complete(&target, &files).map_err(failure)? {
                return Ok(());
            }
            return Err(failure("an immutable evidence folder already holds different content"));
        }
        let stage = target.with_file_name(format!(".{key}.arriving"));
        super::files::erase(&stage).map_err(failure)?;
        super::files::unpack(&stage, &files).map_err(failure)?;
        fastctx_platform::disk::rename(stage, target).map_err(failure)
    })
    .await
    .map_err(failure)??;
    Ok(location)
}
