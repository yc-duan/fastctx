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
//! removed gives that family none. A folder named as a source is listed to a
//! phone, which keeps no node, as its computer lists it, and which of its
//! skills the phone turns off is so on both computers. Of a source the
//! account does not use whole the phone picks one skill, which alone is a
//! skill on both; two who switch different skills of it at once both stand;
//! and through a run of switches from the phone and a computer the skills a
//! computer reads are those the account's word has on. Given the release before
//! (`FASTCTX_DRILL_EARLIER`), a node of it beside them lists and reads the
//! folders' skills through its own command. Nodes pass every two seconds
//! here.
use super::*;
use fastctx_types::skill_files::{File, Reply, Request};
use fastctx_types::skill_sources::{Listed, Picks, Settings};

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

/// The account's sources and which it uses, as `world` is told them after
/// `request`, in the order of their numbers.
async fn sources_of(
    world: &World,
    account: Option<AccountName>,
    request: Request,
) -> Result<(Vec<Listed>, Settings), String> {
    match world.skill_files(None, account, request).await {
        Ok(Reply::Sources { mut sources, settings, .. }) => {
            sources.sort_by(|one, other| one.source.id.cmp(&other.source.id));
            Ok((sources, settings))
        }
        Ok(other) => Err(format!("{other:?}")),
        Err(error) => Err(error.to_string()),
    }
}

/// The account's whole word on its sources, as `world` is told it after
/// `request`: the sources, which it uses, and the skills it picked one by
/// one.
async fn word_of(
    world: &World,
    account: Option<AccountName>,
    request: Request,
) -> Result<(Vec<Listed>, Settings, Picks), String> {
    match world.skill_files(None, account, request).await {
        Ok(Reply::Sources { sources, settings, picks, .. }) => {
            Ok((sources, settings, Picks { on: picks.unwrap_or_default() }))
        }
        Ok(other) => Err(format!("{other:?}")),
        Err(error) => Err(error.to_string()),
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

    // 18b. A second skill in the folder, and a phone: it keeps no node, reads
    // the account's sources over its own link, and what it says of them is
    // the account's word on every computer.
    write(
        &kit.join("kit-other/SKILL.md"),
        "---\nname: kit-other\ndescription: The folder's second skill\n---\nOTHER_BODY\n",
    )?;
    let there = format!("is on {A}");
    record(
        "a skill added to the named folder is read there once its sources are asked for, and said to be there on the other",
        until(async || {
            // A source is looked at again as it is asked for, as the skills
            // page asks on opening, and otherwise every ten minutes.
            let _ = said(&a, &["skill", "sources"]);
            said(&a, &["skill", "kit-other"]).contains("OTHER_BODY")
                && said(&b, &["skill", "kit-other"]).contains(&there)
        })
        .await,
        json!({"a": said(&a, &["skill", "kit-other"]), "b": said(&b, &["skill", "kit-other"])}),
    );
    let owner = || Some(name("owner"));
    let at_a = World::new(WorldDir::under(&a), Peer::Command { resident: None, session: None });
    let kit_of = |sources: &[Listed]| {
        sources
            .iter()
            .find(|listed| {
                listed.source.kind == "folder"
                    && ["kit-skill", "kit-other"]
                        .iter()
                        .all(|name| listed.source.items.iter().any(|item| item.name == *name))
            })
            .cloned()
    };
    let mut seen = (None, None);
    let same = until(async || {
        seen = (
            sources_of(&world, owner(), Request::Sources).await.ok(),
            sources_of(&at_a, None, Request::Sources).await.ok(),
        );
        matches!(&seen, (Some(phone), Some(computer))
            if phone == computer && kit_of(&phone.0).is_some_and(|kit| kit.enabled && kit.source.machine == machine(A)))
    })
    .await;
    record(
        "a phone, which keeps no node, lists the account's sources as the computer they are on does",
        same,
        json!({"phone": seen.0, "computer": seen.1}),
    );
    let kit_id = seen.0.as_ref().and_then(|(sources, _)| kit_of(sources)).map(|kit| kit.source.id).unwrap_or_default();
    let off_key = format!("{kit_id}/kit-other");

    // One change from the phone: the source in use, one of its skills off.
    let set = sources_of(
        &world,
        owner(),
        Request::UseSource { source: kit_id.clone(), enabled: true, off: Some(vec!["kit-other".into()]) },
    )
    .await;
    record(
        "the phone sets a source whole in one change: in use, one of its skills turned off",
        set.as_ref().is_ok_and(|(_, settings)| settings.enabled.contains(&kit_id) && settings.off == [off_key.clone()]),
        json!({"set": format!("{set:?}")}),
    );
    record(
        "the skill the phone turned off is no skill on either computer, and the folder's other skill still is",
        until(async || {
            said(&a, &["skill", "kit-skill"]).contains("KIT_BODY")
                && !said(&a, &["skill", "kit-other"]).contains("OTHER_BODY")
                && said(&b, &["skill", "kit-skill"]).contains(&there)
                && !said(&b, &["skill", "kit-other"]).contains(&there)
        })
        .await,
        json!({"a": said(&a, &["skill", "kit-other"]), "b": said(&b, &["skill", "kit-other"])}),
    );

    // One skill turned on again from the phone.
    let on =
        sources_of(&world, owner(), Request::SourceSkill { name: "kit-other".into(), on: true, source: None }).await;
    record(
        "a skill the phone turns on again is a skill on both computers again",
        on.as_ref().is_ok_and(|(_, settings)| settings.off.is_empty())
            && until(async || {
                said(&a, &["skill", "kit-other"]).contains("OTHER_BODY")
                    && said(&b, &["skill", "kit-other"]).contains(&there)
            })
            .await,
        json!({"on": format!("{on:?}"), "a": said(&a, &["skill", "kit-other"])}),
    );

    // A phone has no folders to name.
    let refused =
        sources_of(&world, owner(), Request::SourceFolder { path: kit.to_string_lossy().into_owned(), named: true })
            .await;
    record(
        "a phone is told a folder is named on the computer it is on",
        refused.as_ref().is_err_and(|error| error.contains("on the computer it is on")),
        json!({"refused": format!("{refused:?}")}),
    );

    // Said not in use from the phone: as it was before, the folder in use
    // still for being named, and both tell the same.
    let unset = sources_of(
        &world,
        owner(),
        Request::UseSource { source: kit_id.clone(), enabled: false, off: Some(Vec::new()) },
    )
    .await;
    let mut seen = (None, None);
    let same = until(async || {
        seen = (
            sources_of(&world, owner(), Request::Sources).await.ok(),
            sources_of(&at_a, None, Request::Sources).await.ok(),
        );
        matches!(&seen, (Some(phone), Some(computer))
            if phone == computer
                && !phone.1.enabled.contains(&kit_id)
                && phone.1.off.is_empty()
                && kit_of(&phone.0).is_some_and(|kit| kit.enabled))
    })
    .await;
    record(
        "after the phone's changes the phone and the computer tell the same, the named folder in use still",
        unset.is_ok() && same,
        json!({"unset": format!("{unset:?}"), "phone": seen.0.map(|(_, settings)| settings)}),
    );

    // 18c. Skills where a host keeps its own, in a source the account does
    // not use whole.
    let hosts = base.join("user/.agents/skills");
    for (name, body) in [("host-one", "HOST_ONE_BODY"), ("host-two", "HOST_TWO_BODY")] {
        write(
            &hosts.join(name).join("SKILL.md"),
            &format!("---\nname: {name}\ndescription: Kept by a host\n---\n{body}\n"),
        )?;
    }
    let host_of = |sources: &[Listed]| {
        sources
            .iter()
            .find(|listed| {
                listed.source.kind == "codex"
                    && listed.source.machine == machine(A)
                    && ["host-one", "host-two"]
                        .iter()
                        .all(|name| listed.source.items.iter().any(|item| item.name == *name))
            })
            .cloned()
    };
    let mut host = None;
    let listed = until(async || {
        let _ = said(&a, &["skill", "sources"]);
        host = word_of(&world, owner(), Request::Sources).await.ok().and_then(|(sources, ..)| host_of(&sources));
        host.as_ref().is_some_and(|host| !host.enabled)
    })
    .await;
    record(
        "skills where a host keeps its own are listed to the phone, their source not in use",
        listed,
        json!({"host": host}),
    );
    let host_id = host.map(|host| host.source.id).unwrap_or_default();
    let key = |name: &str| format!("{host_id}/{name}");
    let switch = |name: &str, on: bool| Request::SourceSkill { name: name.into(), on, source: Some(host_id.clone()) };
    let reads = |root: &Path, name: &str, body: &str| said(root, &["skill", name]).contains(body);

    // One picked from the phone: it alone is a skill, its source not in use.
    let picked = word_of(&world, owner(), switch("host-one", true)).await;
    record(
        "a skill the phone picks of a source not in use is picked alone, the source still not in use",
        picked.as_ref().is_ok_and(|(sources, settings, picks)| {
            picks.on == [key("host-one")]
                && !settings.enabled.contains(&host_id)
                && host_of(sources).is_some_and(|host| !host.enabled)
        }),
        json!({"picked": format!("{picked:?}")}),
    );
    record(
        "the skill picked is a skill on both computers, and the source's other skill on neither",
        until(async || {
            reads(&a, "host-one", "HOST_ONE_BODY")
                && said(&b, &["skill", "host-one"]).contains(&there)
                && !reads(&a, "host-two", "HOST_TWO_BODY")
                && !said(&b, &["skill", "host-two"]).contains(&there)
        })
        .await,
        json!({"a": said(&a, &["skill", "host-one"]), "b": said(&b, &["skill", "host-one"]), "other": said(&a, &["skill", "host-two"])}),
    );

    // Two at once, the phone and the computer, each a different skill.
    let unpicked = word_of(&world, owner(), switch("host-one", false)).await;
    let (first, second) = tokio::join!(
        word_of(&world, owner(), switch("host-one", true)),
        word_of(&at_a, None, switch("host-two", true)),
    );
    let both = word_of(&world, owner(), Request::Sources).await;
    record(
        "two who each pick a different skill of one source at once both stand",
        unpicked.as_ref().is_ok_and(|(_, _, picks)| picks.on.is_empty())
            && first.is_ok()
            && second.is_ok()
            && both.as_ref().is_ok_and(|(_, _, picks)| {
                let mut on = picks.on.clone();
                on.sort();
                on == [key("host-one"), key("host-two")]
            }),
        json!({"first": format!("{first:?}"), "second": format!("{second:?}"), "both": both.map(|(_, _, picks)| picks.on).ok()}),
    );

    // Used whole, then its skills turned off one by one.
    let whole =
        word_of(&world, owner(), Request::UseSource { source: host_id.clone(), enabled: true, off: Some(Vec::new()) })
            .await;
    record(
        "a source used whole leaves none of its skills picked apart",
        whole.as_ref().is_ok_and(|(_, settings, picks)| settings.enabled.contains(&host_id) && picks.on.is_empty()),
        json!({"whole": format!("{whole:?}")}),
    );
    let one_off = word_of(&world, owner(), switch("host-one", false)).await;
    let none_left = word_of(&at_a, None, switch("host-two", false)).await;
    record(
        "the last skill of a source used whole turned off leaves it used no longer, nothing of it turned off",
        one_off
            .as_ref()
            .is_ok_and(|(_, settings, _)| settings.enabled.contains(&host_id) && settings.off == [key("host-one")])
            && none_left.as_ref().is_ok_and(|(_, settings, picks)| {
                !settings.enabled.contains(&host_id) && settings.off.is_empty() && picks.on.is_empty()
            }),
        json!({"one_off": format!("{one_off:?}"), "none_left": format!("{none_left:?}")}),
    );

    // A run of switches, from the phone and the computer by turns: after
    // each, what the computer reads is what the account's word has on.
    const STEPS: u32 = 12;
    let mut seed = 0x2545_f491_u32;
    let mut next = |below: u32| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed % below
    };
    let mut apart = Vec::new();
    for step in 0..STEPS {
        let request = match next(4) {
            0 => Request::UseSource { source: host_id.clone(), enabled: next(2) == 0, off: Some(Vec::new()) },
            _ => switch(if next(2) == 0 { "host-one" } else { "host-two" }, next(2) == 0),
        };
        let told = if step % 2 == 0 {
            word_of(&world, owner(), request.clone()).await
        } else {
            word_of(&at_a, None, request.clone()).await
        };
        let wanted = told.as_ref().ok().and_then(|(sources, settings, picks)| {
            let host = host_of(sources)?;
            let on = |name: &str| fastctx_net::link::skill_sources::on(settings, picks, &host.source, name);
            Some((on("host-one"), on("host-two")))
        });
        let Some(wanted) = wanted else {
            apart.push(json!({"step": step, "request": format!("{request:?}"), "told": format!("{told:?}")}));
            break;
        };
        let agreed =
            until(async || (reads(&a, "host-one", "HOST_ONE_BODY"), reads(&a, "host-two", "HOST_TWO_BODY")) == wanted)
                .await;
        if !agreed {
            apart.push(json!({"step": step, "request": format!("{request:?}"), "wanted": wanted,
                "one": said(&a, &["skill", "host-one"]), "two": said(&a, &["skill", "host-two"])}));
        }
    }
    record(
        "through a run of switches from a phone and a computer, the skills the computer reads are those the account's word has on",
        apart.is_empty(),
        json!({"steps": STEPS, "apart": apart}),
    );
    let _ =
        word_of(&world, owner(), Request::UseSource { source: host_id.clone(), enabled: false, off: Some(Vec::new()) })
            .await;
    std::fs::remove_dir_all(&hosts)?;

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
