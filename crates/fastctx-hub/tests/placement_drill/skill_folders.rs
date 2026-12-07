//! An account's skills as folders any program may change (`design-3`, 3.3,
//! 3.4): two real nodes of one account and a hub. The drill makes, changes
//! and removes skill folders as any program does, on one machine and on both
//! at once, and holds each against the other machine's folder and what the
//! hub keeps: a folder made is a skill on both, a file changed reaches the
//! other, lines changed on both are merged, the same line changed on both is
//! kept somewhere, a folder removed is taken down and comes back restored, a
//! renamed skill moves its folder, the whole folder of skills removed is
//! written again with none taken down, a folder made again under the name of
//! a skill taken down brings it back, and a skill kept as one record is written
//! out and becomes a tree once changed, which a release before trees still
//! reads and may no longer write. The account's prompts and subagents are
//! files there too (`~/.fastctx/prompts/`, `~/.fastctx/agents/`): a prompt a
//! program writes is the profile's on both, a subagent's file added is a
//! subagent without the fields one may not have, one removed is taken away,
//! the same line written on both is kept somewhere, and a prompt's file
//! removed gives that family none. Given the release before
//! (`FASTCTX_DRILL_EARLIER`), a node of it beside them lists and reads the
//! folders' skills through its own command. Nodes pass every two seconds
//! here.
use super::*;
use fastctx_types::skill_files::{File, Reply, Request};

const A: &str = "skills-a";
const B: &str = "skills-b";

/// How long a change is waited for.
const WITHIN: Duration = Duration::from_secs(90);

async fn until(mut done: impl AsyncFnMut() -> bool) -> bool {
    let began = std::time::Instant::now();
    while began.elapsed() < WITHIN {
        if done().await {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    false
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

fn write(path: &Path, text: &str) -> Result<()> {
    std::fs::create_dir_all(path.parent().context("a file has a folder")?)?;
    std::fs::write(path, text)?;
    Ok(())
}

/// Whether any file kept aside under `root`'s World holds `marker`.
fn kept_aside(root: &Path, marker: &str) -> bool {
    fn walk(path: &Path, marker: &str) -> bool {
        let Ok(entries) = std::fs::read_dir(path) else { return false };
        entries.flatten().any(|entry| {
            let path = entry.path();
            if path.is_dir() { walk(&path, marker) } else { read(&path).contains(marker) }
        })
    }
    walk(&WorldDir::under(root).path().join("unsaved"), marker)
}

/// Whether a folder named `name` was kept aside under `root`'s World.
fn kept_folder(root: &Path, name: &str) -> bool {
    fn walk(path: &Path, name: &str) -> bool {
        let Ok(entries) = std::fs::read_dir(path) else { return false };
        entries.flatten().any(|entry| {
            let path = entry.path();
            path.is_dir() && (entry.file_name() == name || walk(&path, name))
        })
    }
    walk(&WorldDir::under(root).path().join("unsaved"), name)
}

#[cfg(unix)]
fn runs(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::metadata(path).is_ok_and(|metadata| metadata.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn runs(_path: &Path) -> bool {
    true
}

/// What the command of the node at `root` says to `args`, its errors too.
fn said(root: &Path, args: &[&str]) -> String {
    command(root, &root.join("bin/fastctx"))
        .args(args)
        .output()
        .map(|out| format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)))
        .unwrap_or_else(|error| error.to_string())
}

/// The skill `name` as the hub keeps it: its newest head.
async fn head(world: &World, name: &str) -> Option<fastctx_types::skill_tree::Head> {
    match world.skill_files(None, Some(super::name("owner")), Request::Tree { name: name.into() }).await {
        Ok(Reply::Tree { head, .. }) => head,
        _ => None,
    }
}

pub(super) async fn run(base: &Path) -> Result<()> {
    let _ = TAKE_IN.set(2);
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    let listen = listener.local_addr()?;
    drop(listener);
    fastctx_hub::init(
        &base.join("hub"),
        fastctx_hub::New {
            name: "lab".parse()?,
            public: vec![listen],
            listen,
            admin: name("owner"),
            password: PASS.into(),
        },
    )?;
    let mut hub = serve(base)?;
    for _ in 0..100 {
        if tokio::net::TcpStream::connect(listen).await.is_ok() {
            break;
        }
        pause().await;
    }
    let (_device, world) = device(base, "skills-phone", "owner", listen).await?;
    let (a, mut a_node) = node(base, A, "owner", listen).await?;
    let (b, b_node) = node(base, B, "owner", listen).await?;
    let (skills_a, skills_b) = (a.join("skills"), b.join("skills"));

    // 1. A folder made on A, with a script and a document.
    let skill_md = "---\nname: Demo Skill\ndescription: Shows the folders working\n---\nDEMO_BODY\n";
    write(&skills_a.join("demo/docs/a.md"), "A1\nA2\nA3\n")?;
    write(&skills_a.join("demo/scripts/run.sh"), "#!/bin/sh\necho DEMO\n")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(skills_a.join("demo/scripts/run.sh"), std::fs::Permissions::from_mode(0o755))?;
    }
    write(&skills_a.join("demo/SKILL.md"), skill_md)?;
    record(
        "a folder made on one computer becomes a skill, and its files reach the other, a script still runnable",
        until(async || {
            read(&skills_b.join("demo/SKILL.md")) == skill_md
                && read(&skills_b.join("demo/docs/a.md")) == "A1\nA2\nA3\n"
                && runs(&skills_b.join("demo/scripts/run.sh"))
        })
        .await,
        json!({"b": read(&skills_b.join("demo/SKILL.md"))}),
    );
    let first = head(&world, "demo").await;
    record(
        "the hub keeps it as a tree: its description and name from SKILL.md, the folder's name to call it by",
        first.as_ref().is_some_and(|head| {
            head.description == "Shows the folders working" && head.title == "Demo Skill" && !head.skill.is_empty()
        }),
        json!(first),
    );

    // 2. One file changed on A.
    write(&skills_a.join("demo/docs/a.md"), "A1\nA2 changed\nA3\n")?;
    record(
        "one file a program changed becomes the skill's next version, and reaches the other",
        until(async || read(&skills_b.join("demo/docs/a.md")) == "A1\nA2 changed\nA3\n").await,
        json!({"b": read(&skills_b.join("demo/docs/a.md")), "head": head(&world, "demo").await}),
    );

    // 3. Different lines changed on both at once.
    write(&skills_a.join("demo/docs/a.md"), "A1 from A\nA2 changed\nA3\n")?;
    write(&skills_b.join("demo/docs/a.md"), "A1\nA2 changed\nA3 from B\n")?;
    let both = |text: &str| text.contains("A1 from A") && text.contains("A3 from B");
    record(
        "lines changed on both computers at once are merged, on both",
        until(async || both(&read(&skills_a.join("demo/docs/a.md"))) && both(&read(&skills_b.join("demo/docs/a.md"))))
            .await,
        json!({"a": read(&skills_a.join("demo/docs/a.md")), "b": read(&skills_b.join("demo/docs/a.md"))}),
    );

    // 4. The same line changed on both at once: one stands, the other is kept.
    let (on_a, on_b) = (read(&skills_a.join("demo/docs/a.md")), read(&skills_b.join("demo/docs/a.md")));
    write(&skills_a.join("demo/docs/a.md"), &on_a.replace("A2 changed", "A2 FROM_A"))?;
    write(&skills_b.join("demo/docs/a.md"), &on_b.replace("A2 changed", "A2 FROM_B"))?;
    let settled = until(async || {
        let (now_a, now_b) = (read(&skills_a.join("demo/docs/a.md")), read(&skills_b.join("demo/docs/a.md")));
        now_a == now_b && (now_a.contains("FROM_A") || now_a.contains("FROM_B"))
    })
    .await;
    let latest = read(&skills_a.join("demo/docs/a.md"));
    let found = |marker: &str| latest.contains(marker) || kept_aside(&a, marker) || kept_aside(&b, marker);
    record(
        "the same line changed on both at once: both folders come to one, and the other is kept aside",
        settled && found("FROM_A") && found("FROM_B"),
        json!({"latest": latest}),
    );

    // 5. A file added on A, and removed on B.
    write(&skills_a.join("demo/docs/b.md"), "B_ADDED\n")?;
    let added = until(async || read(&skills_b.join("demo/docs/b.md")) == "B_ADDED\n").await;
    std::fs::remove_file(skills_b.join("demo/docs/b.md"))?;
    record(
        "a file added on one computer reaches the other, and a file removed there leaves the first",
        added && until(async || !skills_a.join("demo/docs/b.md").exists()).await,
        json!(null),
    );

    // 6. The folder removed on B: the skill is taken down, and leaves A.
    std::fs::remove_dir_all(skills_b.join("demo"))?;
    record(
        "a skill's folder removed is taken down, and leaves the other computer",
        until(async || head(&world, "demo").await.is_some_and(|head| head.retired) && !skills_a.join("demo").exists())
            .await,
        json!(head(&world, "demo").await),
    );

    // 7. Restored: back on both.
    world.skill_files(None, Some(name("owner")), Request::Restore { name: "demo".into(), version: None }).await?;
    record(
        "a skill restored is written out again on both computers",
        until(async || skills_a.join("demo/SKILL.md").exists() && skills_b.join("demo/SKILL.md").exists()).await,
        json!(head(&world, "demo").await),
    );

    // 8. Renamed: the folders move.
    world
        .skill_files(None, Some(name("owner")), Request::Rename { name: "demo".into(), to: "demo-renamed".into() })
        .await?;
    record(
        "a skill renamed moves its folder on both computers",
        until(async || {
            skills_a.join("demo-renamed/SKILL.md").exists()
                && skills_b.join("demo-renamed/SKILL.md").exists()
                && !skills_a.join("demo").exists()
                && !skills_b.join("demo").exists()
        })
        .await,
        json!(null),
    );

    // 8b. The whole folder of skills removed on B: written again there,
    // none taken down (a folder left empty is every skill removed, a
    // folder gone is the folder lost).
    std::fs::remove_dir_all(&skills_b)?;
    record(
        "the whole folder of skills removed is written again, none taken down",
        until(async || skills_b.join("demo-renamed/SKILL.md").exists()).await
            && head(&world, "demo-renamed").await.is_some_and(|head| !head.retired)
            && skills_a.join("demo-renamed/SKILL.md").exists(),
        json!(head(&world, "demo-renamed").await),
    );

    // 8c. A folder made again under the name of a skill taken down, as it
    // was, brings the skill back rather than going with it.
    let kept = read(&skills_a.join("demo-renamed/SKILL.md"));
    std::fs::remove_dir_all(skills_a.join("demo-renamed"))?;
    let down = until(async || {
        head(&world, "demo-renamed").await.is_some_and(|head| head.retired) && !skills_b.join("demo-renamed").exists()
    })
    .await;
    write(&skills_b.join("demo-renamed/SKILL.md"), &kept)?;
    let mut vanished = false;
    let back = down
        && until(async || {
            vanished |= !skills_b.join("demo-renamed/SKILL.md").exists();
            head(&world, "demo-renamed").await.is_some_and(|head| !head.retired)
                && read(&skills_a.join("demo-renamed/SKILL.md")) == kept
                && read(&skills_b.join("demo-renamed/SKILL.md")) == kept
        })
        .await;
    record(
        "a folder made again under the name of a skill taken down brings it back on both computers",
        back,
        json!({"down": down, "head": head(&world, "demo-renamed").await}),
    );
    record(
        "the folder that brought it back stays where it was made, never taken away meanwhile",
        back && !vanished,
        json!({"vanished": vanished}),
    );
    // 8d. Made again with other words, the folder's words are the skill's,
    // not merged with those taken down.
    std::fs::remove_dir_all(skills_b.join("demo-renamed"))?;
    let down = until(async || {
        head(&world, "demo-renamed").await.is_some_and(|head| head.retired) && !skills_a.join("demo-renamed").exists()
    })
    .await;
    let renewed = format!("{kept}MADE_AGAIN_WITH_OTHER_WORDS\n");
    write(&skills_a.join("demo-renamed/SKILL.md"), &renewed)?;
    record(
        "made again with other words, the skill taken down comes back with the folder's words on both computers",
        down && until(async || {
            head(&world, "demo-renamed").await.is_some_and(|head| !head.retired)
                && read(&skills_a.join("demo-renamed/SKILL.md")) == renewed
                && read(&skills_b.join("demo-renamed/SKILL.md")) == renewed
        })
        .await,
        json!({"down": down, "head": head(&world, "demo-renamed").await, "b": read(&skills_b.join("demo-renamed/SKILL.md"))}),
    );
    // 8e. A file turned into a folder of the same name, and back: written
    // out on the other computer either way.
    let turned = skills_a.join("demo-renamed");
    write(&turned.join("notes"), "NOTES_AS_A_FILE\n")?;
    let filed = until(async || read(&skills_b.join("demo-renamed/notes")) == "NOTES_AS_A_FILE\n").await;
    std::fs::remove_file(turned.join("notes"))?;
    write(&turned.join("notes/inside.md"), "NOTES_IN_A_FOLDER\n")?;
    let foldered = until(async || read(&skills_b.join("demo-renamed/notes/inside.md")) == "NOTES_IN_A_FOLDER\n").await;
    // Changed where it was written out: it reached that version whole and
    // takes in again.
    write(&skills_b.join("demo-renamed/notes/inside.md"), "NOTES_IN_A_FOLDER_FROM_B\n")?;
    let back_in_folder = until(async || read(&turned.join("notes/inside.md")) == "NOTES_IN_A_FOLDER_FROM_B\n").await;
    std::fs::remove_dir_all(turned.join("notes"))?;
    write(&turned.join("notes"), "NOTES_A_FILE_AGAIN\n")?;
    let refiled = until(async || read(&skills_b.join("demo-renamed/notes")) == "NOTES_A_FILE_AGAIN\n").await;
    write(&skills_b.join("demo-renamed/notes"), "NOTES_A_FILE_FROM_B\n")?;
    let back_as_file = until(async || read(&turned.join("notes")) == "NOTES_A_FILE_FROM_B\n").await;
    record(
        "a file turned into a folder of the same name, and back, is written out on the other computer either way, and takes in there again",
        filed && foldered && back_in_folder && refiled && back_as_file,
        json!({"filed": filed, "foldered": foldered, "back_in_folder": back_in_folder, "refiled": refiled, "back_as_file": back_as_file}),
    );
    // 8g. A file made here in a folder, its node down, while the folder was
    // turned into a file elsewhere: the file elsewhere stands, and what was
    // made here is kept aside, never lost.
    write(&turned.join("box/one.md"), "BOX_ONE\n")?;
    let boxed = until(async || read(&skills_b.join("demo-renamed/box/one.md")) == "BOX_ONE\n").await;
    let before_box = head(&world, "demo-renamed").await.map(|head| head.version).unwrap_or_default();
    a_node.kill()?;
    a_node.wait()?;
    std::fs::remove_dir_all(skills_b.join("demo-renamed/box"))?;
    write(&skills_b.join("demo-renamed/box"), "BOX_AS_A_FILE\n")?;
    let filed_elsewhere =
        until(async || head(&world, "demo-renamed").await.is_some_and(|head| head.version > before_box)).await;
    write(&turned.join("box/draft.md"), "DRAFT_MADE_ON_A\n")?;
    a_node = start(&a)?;
    anyhow::ensure!(online(&a).await, "A did not come back");
    let settled =
        until(async || read(&turned.join("box")) == "BOX_AS_A_FILE\n" && kept_aside(&a, "DRAFT_MADE_ON_A")).await;
    record(
        "a file made in a folder turned into a file elsewhere meanwhile is kept aside, the file elsewhere standing on both",
        boxed && filed_elsewhere && settled && read(&skills_b.join("demo-renamed/box")) == "BOX_AS_A_FILE\n",
        json!({"boxed": boxed, "filed_elsewhere": filed_elsewhere, "settled": settled, "a": read(&turned.join("box"))}),
    );
    // 8h. The same with an empty folder made in it: an empty folder is
    // something of its own, kept aside too.
    write(&turned.join("crate/one.md"), "CRATE_ONE\n")?;
    let crated = until(async || read(&skills_b.join("demo-renamed/crate/one.md")) == "CRATE_ONE\n").await;
    let before_crate = head(&world, "demo-renamed").await.map(|head| head.version).unwrap_or_default();
    a_node.kill()?;
    a_node.wait()?;
    std::fs::remove_dir_all(skills_b.join("demo-renamed/crate"))?;
    write(&skills_b.join("demo-renamed/crate"), "CRATE_AS_A_FILE\n")?;
    let crate_filed =
        until(async || head(&world, "demo-renamed").await.is_some_and(|head| head.version > before_crate)).await;
    std::fs::create_dir_all(turned.join("crate/EMPTY_MADE_ON_A"))?;
    a_node = start(&a)?;
    anyhow::ensure!(online(&a).await, "A did not come back");
    let kept_empty =
        until(async || read(&turned.join("crate")) == "CRATE_AS_A_FILE\n" && kept_folder(&a, "EMPTY_MADE_ON_A")).await;
    record(
        "an empty folder made in a folder turned into a file elsewhere meanwhile is kept aside too",
        crated && crate_filed && kept_empty,
        json!({"crated": crated, "crate_filed": crate_filed, "kept_empty": kept_empty, "a": read(&turned.join("crate"))}),
    );
    // 8f. Changed here, its node down, while taken down elsewhere with that
    // change and more: it stays down, the change being in the version taken
    // down, and leaves this computer too.
    let downed = "---\nname: downed\ndescription: Taken down while changed\n---\nBASE\n";
    write(&skills_a.join("downed/SKILL.md"), downed)?;
    let made = until(async || read(&skills_b.join("downed/SKILL.md")) == downed).await;
    let before = head(&world, "downed").await.map(|head| head.version).unwrap_or_default();
    a_node.kill()?;
    a_node.wait()?;
    write(&skills_b.join("downed/SKILL.md"), &format!("{downed}COMMON\nEXTRA\n"))?;
    let changed =
        until(async || head(&world, "downed").await.is_some_and(|head| head.version > before && !head.retired)).await;
    std::fs::remove_dir_all(skills_b.join("downed"))?;
    let taken = until(async || head(&world, "downed").await.is_some_and(|head| head.retired)).await;
    write(&skills_a.join("downed/SKILL.md"), &format!("{downed}COMMON\n"))?;
    a_node = start(&a)?;
    anyhow::ensure!(online(&a).await, "A did not come back");
    let gone = until(async || !skills_a.join("downed").exists()).await;
    tokio::time::sleep(std::time::Duration::from_secs(5)).await;
    let still = head(&world, "downed").await;
    record(
        "changed here while taken down elsewhere with that change and more, a skill stays down and leaves both computers",
        made && changed
            && taken
            && gone
            && still.as_ref().is_some_and(|head| head.retired)
            && !skills_a.join("downed").exists()
            && !skills_b.join("downed").exists(),
        json!({"made": made, "changed": changed, "taken": taken, "gone": gone, "head": still}),
    );

    // 9. A skill kept as one record, as a release before trees writes it.
    let legacy = "---\nname: legacy\ndescription: Kept as one record\n---\nLEGACY_BODY\n";
    world
        .skill_files(
            None,
            Some(name("owner")),
            Request::Write { name: "legacy".into(), expected: None, files: vec![File::text("SKILL.md", legacy)] },
        )
        .await?;
    record(
        "a skill kept as one record is written out as a folder on both computers",
        until(async || {
            read(&skills_a.join("legacy/SKILL.md")) == legacy && read(&skills_b.join("legacy/SKILL.md")) == legacy
        })
        .await,
        json!({"a": read(&skills_a.join("legacy/SKILL.md"))}),
    );
    write(&skills_a.join("legacy/SKILL.md"), &format!("{legacy}EDITED_ON_A\n"))?;
    record(
        "changed in its folder, a skill kept as one record becomes a tree, and the change reaches the other",
        until(async || {
            head(&world, "legacy").await.is_some_and(|head| !head.skill.is_empty())
                && read(&skills_b.join("legacy/SKILL.md")).contains("EDITED_ON_A")
        })
        .await,
        json!(head(&world, "legacy").await),
    );
    let read_old = world.skill_files(None, Some(name("owner")), Request::Read { name: "legacy".into() }).await;
    record(
        "a release before trees reads it as the skill it knows",
        matches!(&read_old, Ok(Reply::Read { snapshot }) if snapshot.skill.as_ref().is_some_and(|skill| skill.instructions.contains("EDITED_ON_A"))),
        json!(format!("{read_old:?}")),
    );
    let written_old = world
        .skill_files(
            None,
            Some(name("owner")),
            Request::Write { name: "legacy".into(), expected: Some(1), files: vec![File::text("SKILL.md", legacy)] },
        )
        .await;
    record(
        "and may not write it, told in words it shows, not as a conflict",
        written_old.as_ref().is_err_and(|error| error.to_string().contains("newer Fastctx")),
        json!(format!("{written_old:?}")),
    );

    // 10. A name in any script; a description from the first paragraph.
    write(&skills_a.join("技能-演示/SKILL.md"), "# 标题\n\n第一段说明文字\n第二行\n\n后面的内容\n")?;
    record(
        "a folder named in any script is a skill, its description its first paragraph",
        until(async || {
            skills_b.join("技能-演示/SKILL.md").exists()
                && head(&world, "技能-演示").await.is_some_and(|head| head.description == "第一段说明文字 第二行")
        })
        .await,
        json!(head(&world, "技能-演示").await),
    );

    // 11. A folder without its SKILL.md is no skill.
    write(&skills_a.join("notyet/notes.md"), "NOT_A_SKILL\n")?;
    tokio::time::sleep(Duration::from_secs(10)).await;
    record(
        "a folder without SKILL.md is not taken in",
        head(&world, "notyet").await.is_none() && !skills_b.join("notyet").exists(),
        json!(head(&world, "notyet").await),
    );

    // 12. The prompts and subagents, written out on both as files.
    let (prompts_a, prompts_b) = (a.join("prompts"), b.join("prompts"));
    let (agents_a, agents_b) = (a.join("agents"), b.join("agents"));
    let profile = async || world.profile_read(None, Some(name("owner"))).await.ok().map(|view| view.profile);
    let agent_named = |profile: &fastctx_types::profile::Profile, wanted: &str| {
        profile
            .subagents
            .as_ref()
            .and_then(|subagents| subagents.agents.iter().find(|agent| agent["name"] == wanted).cloned())
    };
    record(
        "the account's prompts and subagents are files on both computers, its defaults among them",
        until(async || {
            [&prompts_a, &prompts_b]
                .iter()
                .all(|dir| dir.join("CLAUDE.md").is_file() && read(&dir.join("subagents.md")).contains("子代理"))
                && [&agents_a, &agents_b].iter().all(|dir| read(&dir.join("Explore.md")).contains("description:"))
        })
        .await,
        json!({"a": read(&agents_a.join("Explore.md"))}),
    );

    // 13. A family's prompt a program writes.
    write(&prompts_a.join("CLAUDE.md"), "PROMPT_FROM_A\n")?;
    record(
        "a family's prompt a program writes becomes the profile's, and reaches the other computer",
        until(async || {
            profile().await.is_some_and(|profile| profile.prompt_for("claude") == "PROMPT_FROM_A\n")
                && read(&prompts_b.join("CLAUDE.md")) == "PROMPT_FROM_A\n"
        })
        .await,
        json!({"b": read(&prompts_b.join("CLAUDE.md"))}),
    );

    // 14. A subagent's file a program adds, with a field one may not have.
    write(
        &agents_b.join("reviewer.md"),
        "---\nname: reviewer\ndescription: Reviews a change\ntools: [Read, Grep]\npermissionMode: plan\n---\n\nREVIEW_PROMPT\n",
    )?;
    record(
        "a subagent's file a program adds is a subagent on both computers, the field it may not have left out",
        until(async || {
            profile().await.is_some_and(|profile| {
                agent_named(&profile, "reviewer").is_some_and(|agent| {
                    agent["prompt"] == "REVIEW_PROMPT"
                        && agent.get("permissionMode").is_none()
                        && agent["tools"] == json!(["Read", "Grep"])
                })
            }) && read(&agents_a.join("reviewer.md")).contains("REVIEW_PROMPT")
                && !read(&agents_b.join("reviewer.md")).contains("permissionMode")
        })
        .await,
        json!({"a": read(&agents_a.join("reviewer.md")), "b": read(&agents_b.join("reviewer.md"))}),
    );

    // 15. A subagent's file removed.
    std::fs::remove_file(agents_a.join("Plan.md"))?;
    record(
        "a subagent's file removed takes the subagent away, and its file leaves the other computer",
        until(async || {
            profile().await.is_some_and(|profile| {
                agent_named(&profile, "Plan").is_none() && agent_named(&profile, "Explore").is_some()
            }) && !agents_b.join("Plan.md").exists()
        })
        .await,
        json!(profile().await.and_then(|profile| profile.subagents).map(|subagents| subagents.agents.len())),
    );

    // 16. The same line of a prompt written on both at once.
    write(&prompts_a.join("CLAUDE.md"), "PROMPT_LINE_A\n")?;
    write(&prompts_b.join("CLAUDE.md"), "PROMPT_LINE_B\n")?;
    let settled = until(async || {
        let (now_a, now_b) = (read(&prompts_a.join("CLAUDE.md")), read(&prompts_b.join("CLAUDE.md")));
        now_a == now_b && (now_a.contains("PROMPT_LINE_A") || now_a.contains("PROMPT_LINE_B"))
    })
    .await;
    let latest = read(&prompts_a.join("CLAUDE.md"));
    let found = |marker: &str| latest.contains(marker) || kept_aside(&a, marker) || kept_aside(&b, marker);
    record(
        "the same line of a prompt written on both at once: both files come to one, and the other is kept aside",
        settled && found("PROMPT_LINE_A") && found("PROMPT_LINE_B"),
        json!({"latest": latest}),
    );

    // 17. A prompt's file removed.
    std::fs::remove_file(prompts_b.join("CLAUDE.md"))?;
    record(
        "a prompt's file removed gives that family none, and is written again empty on both",
        until(async || {
            profile().await.is_some_and(|profile| {
                profile.prompts.as_ref().and_then(|prompts| prompts.claude.as_deref()) == Some("")
            }) && prompts_a.join("CLAUDE.md").is_file()
                && read(&prompts_a.join("CLAUDE.md")).is_empty()
                && prompts_b.join("CLAUDE.md").is_file()
        })
        .await,
        json!({"a": read(&prompts_a.join("CLAUDE.md"))}),
    );

    // 18. A folder named as a source on one computer: its skill is read
    // there, and said to be there on the other.
    let kit = base.join("kit");
    write(&kit.join("kit-skill/SKILL.md"), "---\nname: kit-skill\ndescription: From a named folder\n---\nKIT_BODY\n")?;
    let folder = |named: bool| {
        json!({"call": "skill_files", "hub": null, "account": null,
               "request": {"operation": "source_folder", "path": kit.to_string_lossy(), "named": named}})
    };
    let named = ask(&a, folder(true)).await;
    record(
        "a folder named as a source on one computer: its skill is read there through the command",
        named.is_ok() && until(async || said(&a, &["skill", "kit-skill"]).contains("KIT_BODY")).await,
        json!({"named": format!("{named:?}"), "a": said(&a, &["skill", "kit-skill"])}),
    );
    record(
        "and on the other computer it is said to be there, with how to read it",
        until(async || said(&b, &["skill", "kit-skill"]).contains(&format!("is on {A}"))).await,
        json!({"b": said(&b, &["skill", "kit-skill"]), "sources": said(&b, &["skill", "sources"])}),
    );

    // 19. No longer named: no longer a skill on either.
    ask(&a, folder(false)).await?;
    record(
        "a folder no longer named is no source, on either computer",
        until(async || {
            let (on_a, on_b) = (said(&a, &["skill", "kit-skill"]), said(&b, &["skill", "kit-skill"]));
            !on_a.contains("KIT_BODY") && !on_b.contains(&format!("is on {A}"))
        })
        .await,
        json!({"b": said(&b, &["skill", "kit-skill"])}),
    );

    // 20. A node of the release before, beside them: it lists the folders'
    // skills and reads one, as the skills it knows.
    let mut children = vec![a_node, b_node];
    if let Some(old) = std::env::var_os("FASTCTX_DRILL_EARLIER") {
        let (c, c_node) = node_with(base, "skills-earlier", "owner", listen, Some(Path::new(&old)), true).await?;
        children.push(c_node);
        let mut listed = String::new();
        let found = until(async || {
            listed = said(&c, &["skill", "--list"]);
            listed.contains("demo-renamed:") && listed.contains("legacy:")
        })
        .await;
        record("a node of the release before lists the folders' skills", found, json!(listed));
        // Listed before its files are there: a release that keeps skills as
        // folders says it is on its way until they are.
        let mut shown = String::new();
        let read = until(async || {
            shown = said(&c, &["skill", "demo-renamed"]);
            shown.contains("DEMO_BODY")
        })
        .await;
        record("and reads one through its own command, as the skill it knows", read, json!(shown));
    }

    for mut child in children {
        let _ = child.kill();
        let _ = child.wait();
    }
    let _ = hub.kill();
    let _ = hub.wait();
    anyhow::ensure!(FAILED.load(std::sync::atomic::Ordering::Relaxed) == 0, "a check failed");
    Ok(())
}
