//! The conversation, its file storage and its commands can live on three different computers.
use super::*;
use fastctx_types::{
    ResidentId,
    attachments::{UploadFile, UploadTarget},
    data::{DataCall, DataReply},
    file_read::{FileRange, ReadFileRequest},
    storage::{Answer, Request, View},
};
use sha2::{Digest, Sha256};
async fn bytes(mut reading: fastctx_client::file_read::Reading) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    while let Some(part) = reading.next().await? {
        match part {
            fastctx_client::file_read::Read::Opened(_) => bytes.clear(),
            fastctx_client::file_read::Read::Bytes(part) => bytes.extend(part),
        }
    }
    anyhow::ensure!(reading.complete().is_some(), "file stream ended without verified completion");
    Ok(bytes)
}
async fn storage(world: &World, request: Request) -> Result<View> {
    match world.data(DataCall::Storage { hub: None, account: None, request: Box::new(request) }).await? {
        DataReply::Storage { answer } => match *answer {
            Answer::Settings { view } => Ok(*view),
            _ => anyhow::bail!("expected storage settings"),
        },
        _ => anyhow::bail!("expected a storage reply"),
    }
}

pub(super) async fn exercise(world: &World, host: &Path, store: &Path, plan: &Path, id: &ResidentId) -> Result<()> {
    let settings = storage(world, Request::Settings).await?;
    let mut policy = settings.policy;
    policy.computer = Some(
        settings.devices.iter().find(|d| d.name == machine("alice-pc")).context("the storage computer")?.id.clone(),
    );
    storage(world, Request::Save { expected: settings.version, policy }).await?;

    let data = b"ASSISTED_ATTACHMENT_CANARY\n";
    let receipt = world
        .upload(
            UploadTarget::Resident { resident: id.clone() },
            Some("host".parse()?),
            UploadFile {
                name: "sample.txt".into(),
                media_type: "text/plain".into(),
                size: data.len() as u64,
                sha256: format!("{:x}", Sha256::digest(data)),
            },
            data.as_slice(),
        )
        .await?;
    record(
        "a phone uploads to the storage computer independently of the conversation and the working computer",
        receipt.original.is_some()
            && receipt.owner.machine == machine("alice-pc")
            && Path::new(&receipt.path).starts_with(store.join("world/assets/originals"))
            && std::fs::read(&receipt.path)? == data,
        json!(receipt.path),
    );
    record(
        "the phone can read the verified original",
        bytes(world.read_attachment(receipt.clone())).await? == data,
        json!(null),
    );
    let original_plan = std::fs::read_to_string(plan)?;
    let changed_plan = format!("{original_plan}ATTACH_CONTEXT\n");
    let page = world.plan_read(None, None, id.clone(), Some(machine("host"))).await?;
    world.plan_write(None, None, id.clone(), page.version(), changed_plan.clone(), Some(machine("host"))).await?;
    anyhow::ensure!(plan_is(world, id, &changed_plan).await, "attachment context did not sync");
    let relative = fastctx_types::session::attachments::place(&receipt);
    let command = "ALICE_ATTACHMENT [[run: on alice-two pwd]]".to_string();
    let before = last_turn(host, id.as_str());
    world
        .talk_with_attachments(
            id.clone(),
            Some("host".parse()?),
            command,
            vec![receipt.clone()],
            Some("alice-two".parse()?),
            Some("placement-attachment".into()),
        )
        .await?;
    anyhow::ensure!(idle_after(host, id.as_str(), before).await, "attachment turn did not finish");
    let shown = super::controls::shown(world, id).await?;
    record(
        "a changed context block does not hide or corrupt attachment history",
        shown.iter().any(|event| {
            matches!(&event.happened,
            fastctx_types::session::Happened::Heard { text, message: Some(message), .. }
                if text.starts_with("ALICE_ATTACHMENT") && message.attachments.len() == 1)
        }),
        json!(null),
    );
    let page = world.plan_read(None, None, id.clone(), Some(machine("host"))).await?;
    world.plan_write(None, None, id.clone(), page.version(), original_plan.clone(), Some(machine("host"))).await?;
    anyhow::ensure!(plan_is(world, id, &original_plan).await, "the attachment fixture did not restore its plan");
    let copy = plan.parent().unwrap().join("scratch").join(relative);
    record("ordinary commands do not download attachments", !copy.exists(), json!(copy));
    let before = last_turn(host, id.as_str());
    world
        .talk(
            id.clone(),
            Some("host".parse()?),
            format!("ALICE_READ [[run: on alice-two fastctx view --attachment {}]]", receipt.id),
        )
        .await?;
    anyhow::ensure!(idle_after(host, id.as_str(), before).await, "reading a supplied file did not finish");
    let read = world.read_file(
        Some("alice-two".parse()?),
        ReadFileRequest { path: copy.to_string_lossy().into_owned(), range: FileRange::All },
    );
    record("the command received its attachment in the working scratch", bytes(read).await? == data, json!(copy));
    record(
        "the assisting host has no attachment original or scratch copy",
        !host.join("world/conversations").join(id.as_str()).join("scratch/attachments").exists(),
        json!(null),
    );
    Ok(())
}
