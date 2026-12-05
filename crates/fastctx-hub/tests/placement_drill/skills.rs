//! The account's skill as a folder on its own computer (`design-3`, 技能):
//! what the app changes lands in that folder in place, a conversation may
//! not change the records, and deleting the skill takes the folder away.
use super::*;
use fastctx_types::{
    Address, Call, ResidentId,
    skill_files::{Change, File, Reply, Request},
};

pub(super) async fn exercise(world: &World, computer: &Path, id: &ResidentId) -> Result<()> {
    let folder = computer.join("skills/kit");
    record(
        "the account's skill is a folder on its own computer",
        file_is(&folder.join("references/note.txt"), "ALICE_REFERENCE").await
            && std::fs::read_to_string(folder.join("SKILL.md"))
                .is_ok_and(|text| text.contains("ALICE_SKILL_DESCRIPTION")),
        json!(folder),
    );
    let read = world.skill_files(None, None, Request::Read { name: "kit".into() }).await?;
    let Reply::Read { snapshot } = read else { anyhow::bail!("missing skill snapshot") };
    let expected = snapshot.metadata.context("skill metadata")?.version;
    let edited = world
        .skill_files(
            None,
            None,
            Request::Edit {
                name: "kit".into(),
                expected,
                changes: vec![Change::Put { file: File::text("references/note.txt", "ALICE_UPDATED_REFERENCE") }],
            },
        )
        .await?;
    let Reply::Written { metadata } = edited else { anyhow::bail!("skill update conflicted") };
    record(
        "an edit from the app lands in the same folder without another read",
        file_is(&folder.join("references/note.txt"), "ALICE_UPDATED_REFERENCE").await,
        json!(null),
    );
    let mut client = fastctx_client::Client::connect(
        &WorldDir::under(computer),
        Peer::Command { resident: Some(Address { machine: machine("host"), resident: id.clone() }), session: None },
    )
    .await?;
    let unauthorized = client
        .call(Call::SkillFiles {
            hub: None,
            account: None,
            request: Request::Delete { name: "kit".into(), expected: metadata.version },
        })
        .await;
    record("a conversation cannot edit or delete the user's skill records", unauthorized.is_err(), json!(null));
    world.skill_files(None, None, Request::Delete { name: "kit".into(), expected: metadata.version }).await?;
    for _ in 0..240 {
        if !folder.exists() {
            break;
        }
        pause().await;
    }
    record("deleting the skill takes its folder away", !folder.exists(), json!(null));
    Ok(())
}
