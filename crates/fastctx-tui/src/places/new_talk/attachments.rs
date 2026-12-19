//! All attachments in the first sentence use one draft reservation,
//! whether a file is new or already stored on the account.

use crate::places::stored;
use fastctx_client::World;
use fastctx_types::{
    AgentName, TownName,
    access::Written,
    agents::Choices,
    attachments::{Attachment, UploadTarget},
};
use std::path::PathBuf;

pub(super) async fn prepare(
    world: &World,
    agent: &AgentName,
    town: &Option<TownName>,
    machine: &Written,
    choices: &Choices,
    paths: &[PathBuf],
    stored: &[stored::Original],
) -> Result<Vec<Attachment>, String> {
    let mut all: Vec<Attachment> = Vec::new();
    let target = |first: Option<&Attachment>| match first {
        None => UploadTarget::New { agent: agent.clone(), town: town.clone() },
        Some(file) => UploadTarget::Draft { resident: file.conversation().resident.clone(), town: town.clone() },
    };
    for path in paths {
        let file = fastctx_client::attachments::describe(path).await.map_err(|e| e.to_string())?;
        let source = tokio::fs::File::open(path).await.map_err(|e| e.to_string())?;
        let upload = UploadTarget::Sent {
            machine: machine.clone(),
            target: Box::new(target(all.first())),
            operation: fastctx_client::attachments::words_id(),
            account: choices.account.clone(),
            files_on: None,
        };
        all.push(world.upload(upload, Some(machine.clone()), file, source).await.map_err(|e| e.to_string())?);
    }
    for file in stored {
        let kept = fastctx_client::storage::attach(
            world,
            &file.view,
            &file.entry,
            machine.name.clone(),
            target(all.first()),
            None,
        )
        .await
        .map_err(|e| e.to_string())?;
        all.push(kept);
    }
    Ok(all)
}
