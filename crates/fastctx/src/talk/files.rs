//! Stream each named original through the same placement and upload
//! protocol as the interactive clients. Only submit a complete message.

use anyhow::Context as _;
use fastctx_client::{World, attachments};
use fastctx_types::{
    access::Written,
    agents::Choices,
    attachments::{Attachment, UploadTarget},
};
use std::path::PathBuf;

pub(super) async fn attach(
    world: &World,
    target: UploadTarget,
    node: Option<Written>,
    choices: &Choices,
    text: String,
    paths: &[PathBuf],
    operation: &str,
) -> anyhow::Result<(String, Vec<Attachment>)> {
    let destination = match &node {
        Some(to) => Some(to.clone()),
        None if matches!(target, UploadTarget::New { .. }) => {
            Some(fastctx_client::Client::connect(world.dir(), fastctx_client::command_peer()?).await?.machine.into())
        }
        None => None,
    };
    let one = |target: UploadTarget, index: usize| match destination.as_ref() {
        Some(machine) => UploadTarget::Sent {
            machine: machine.clone(),
            target: Box::new(target),
            operation: format!("{operation}-{index}"),
            account: choices.account.clone(),
            files_on: choices.files_on.clone(),
        },
        None => target,
    };
    for path in paths {
        anyhow::ensure!(path.is_file(), "{} is not a file", path.display());
    }
    let (text, mut files) = world.as_attachment(one(target.clone(), 0), node.clone(), text).await?;
    for (index, path) in paths.iter().enumerate() {
        let descriptor = attachments::describe(path).await.with_context(|| format!("reading {}", path.display()))?;
        let source = tokio::fs::File::open(path).await?;
        let next = match (&target, files.first()) {
            (UploadTarget::New { town, .. }, Some(first)) => {
                UploadTarget::Draft { resident: first.conversation().resident.clone(), town: town.clone() }
            }
            _ => target.clone(),
        };
        files.push(
            world
                .upload(one(next, index + 1), node.clone(), descriptor, source)
                .await
                .with_context(|| format!("uploading {}", path.display()))?,
        );
    }
    Ok((text, files))
}
