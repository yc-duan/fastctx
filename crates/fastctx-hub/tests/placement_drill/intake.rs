//! Nothing written is lost (`design-3`, 9): two real nodes of one account and
//! a hub, a project both keep and a conversation on the first; the drill
//! writes the documents' files as any program does (whole, appended, through
//! a rename, with CRLF and a byte order mark, while a node is down, on both
//! machines at once) and holds each text written against where it ended:
//! in a version of its document, or kept aside under a node's `unsaved/`.
//! Both machines' files come to hold the latest version. Nodes look for what
//! was written every two seconds here (`FASTCTX_LAB_TAKE_IN_SECONDS`).
use super::*;
use fastctx_types::history::{HistoryCall, HistoryReply, Scope};
use fastctx_types::project::RecordFields;
use fastctx_types::{ResidentId, TownName};

const A: &str = "intake-a";
const B: &str = "intake-b";

/// How long a change is waited for.
const WITHIN: Duration = Duration::from_secs(60);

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

/// The note's current text, and the text of every version of it.
async fn note(world: &World, scope: &Scope, name: &str) -> Result<(String, Vec<String>, bool)> {
    let HistoryReply::Document { document } =
        world.history(HistoryCall::Read { scope: scope.clone(), name: name.into(), version: None }).await?
    else {
        anyhow::bail!("no document {name}")
    };
    let mut texts = Vec::new();
    for revision in &document.versions {
        if let Ok(HistoryReply::Document { document }) = world
            .history(HistoryCall::Read { scope: scope.clone(), name: name.into(), version: Some(revision.version) })
            .await
        {
            texts.push(document.text);
        }
    }
    Ok((document.text, texts, document.revision.retired))
}

/// The plan of `resident` as the hub has it.
async fn plan(world: &World, resident: &ResidentId) -> String {
    world
        .plan_read(None, None, resident.clone(), Some(machine(A)))
        .await
        .ok()
        .and_then(|page| page.body.map(|body| body.markdown))
        .unwrap_or_default()
}

/// The plan file of `resident` under `root`: where its working place says,
/// or the first `plan.md` in a folder named after it.
fn plan_at(root: &Path, resident: &ResidentId) -> Option<PathBuf> {
    if let Ok(path) = plan_file(root, resident.as_str()) {
        return Some(path);
    }
    fn walk(path: &Path, resident: &str) -> Option<PathBuf> {
        for entry in std::fs::read_dir(path).ok()?.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if let Some(found) = walk(&path, resident) {
                    return Some(found);
                }
            } else if path.file_name().is_some_and(|name| name == "plan.md")
                && path.to_string_lossy().contains(resident)
            {
                return Some(path);
            }
        }
        None
    }
    walk(WorldDir::under(root).path(), resident.as_str())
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
    let (_device, world) = device(base, "intake-phone", "owner", listen).await?;
    world.history_switch_write(None, Some(name("owner")), true).await.context("turning notes on")?;
    let (a, mut a_node) = node(base, A, "owner", listen).await?;
    let (b, b_node) = node(base, B, "owner", listen).await?;
    let home = base.join("codex");
    let agent: AgentName = "codex".parse()?;
    world.add_agent_login(A.parse()?, agent.clone(), home.clone()).await?;
    world.change_agent_login(A.parse()?, agent.clone(), home.clone(), true, true, true, None, Some(true)).await?;
    let accounts = ask(&a, json!({"call": "accounts"})).await?;
    let hub_id = accounts["hubs"][0]["hub"].as_str().context("the hub's id")?.to_string();
    let set = json!({"do": "set", "hub": hub_id, "account": "owner", "on": true});
    ask(&b, json!({"call": "machine_copies", "machine": B, "ask": set})).await?;

    // A project both machines keep, with a note, and a conversation on A.
    let town: TownName = "intake-project".parse()?;
    world
        .open_town(
            town.clone(),
            RecordFields {
                name: Some("Intake".into()),
                what: Some("What programs write is taken in".into()),
                machines: Some(vec![machine(A), machine(B)]),
                ..Default::default()
            },
            Some(name("owner")),
            None,
        )
        .await?;
    let scope = Scope::Project { project: town.clone() };
    let base_note =
        "---\nname: intake-note\ndescription: Notes the intake drill writes\n---\nLINE_ONE\nLINE_TWO\nLINE_THREE\n";
    world
        .history(HistoryCall::Save {
            scope: scope.clone(),
            name: "intake-note".into(),
            text: base_note.into(),
            expected: None,
        })
        .await?;
    let note_a = WorldDir::under(&a).town(&town).path().join("history/intake-note.md");
    let note_b = WorldDir::under(&b).town(&town).path().join("history/intake-note.md");
    record(
        "the note reaches both machines",
        until(async || read(&note_a) == base_note && read(&note_b) == base_note).await,
        json!({"a": read(&note_a), "b": read(&note_b)}),
    );
    let choices = fastctx_types::agents::Choices { home: Some(home.clone()), ..Default::default() };
    let said = world
        .open_with(agent.clone(), None, Some(A.parse()?), "INTAKE_OPEN".into(), Default::default(), choices)
        .await?;
    let resident = said.to.resident.clone();
    anyhow::ensure!(idle_after(&a, resident.as_str(), None).await, "the conversation did not settle");
    world.plan_write(None, None, resident.clone(), None, "# Plan\nPLAN_BASE\n".into(), Some(A.parse()?)).await?;
    let plan_a = plan_at(&a, &resident).context("no plan file on A")?;
    record("the plan reaches A", until(async || read(&plan_a).contains("PLAN_BASE")).await, json!(read(&plan_a)));
    let plan_b = until(async || plan_at(&b, &resident).is_some_and(|path| read(&path).contains("PLAN_BASE"))).await;
    let plan_b = plan_b.then(|| plan_at(&b, &resident)).flatten();

    // 1. A program on A appends to the plan.
    std::fs::write(&plan_a, format!("{}PLAN_APPENDED\n", read(&plan_a)))?;
    record(
        "a line a program appended to the plan becomes its next version",
        until(async || plan(&world, &resident).await.contains("PLAN_APPENDED")).await,
        json!(plan(&world, &resident).await),
    );
    if let Some(plan_b) = &plan_b {
        record(
            "the other machine's plan file comes to hold it",
            until(async || read(plan_b).contains("PLAN_APPENDED")).await,
            json!(read(plan_b)),
        );
        // 2. Both machines' programs write different lines at once.
        let (on_a, on_b) = (read(&plan_a), read(plan_b));
        std::fs::write(&plan_a, format!("PLAN_FROM_A\n{on_a}"))?;
        std::fs::write(plan_b, format!("{on_b}PLAN_FROM_B\n"))?;
        let both = |text: &str| text.contains("PLAN_FROM_A") && text.contains("PLAN_FROM_B");
        record(
            "lines written on both machines at once both reach the plan, merged",
            until(async || both(&plan(&world, &resident).await) && both(&read(&plan_a)) && both(&read(plan_b))).await,
            json!({"hub": plan(&world, &resident).await, "a": read(&plan_a), "b": read(plan_b)}),
        );
    }
    // 3. Written with CRLF and a byte order mark: kept LF, without it.
    let crlf = format!("\u{feff}{}PLAN_CRLF\r\n", read(&plan_a).replace('\n', "\r\n"));
    std::fs::write(&plan_a, crlf)?;
    record(
        "a plan written with CRLF and a byte order mark is kept LF-ended, without the mark",
        until(async || {
            let kept = plan(&world, &resident).await;
            kept.contains("PLAN_CRLF") && !kept.contains('\r') && !kept.starts_with('\u{feff}')
        })
        .await,
        json!(plan(&world, &resident).await),
    );
    // 3b. What was taken in so is written again LF-ended, and a version from
    // the other machine then goes over it with nothing kept aside, as a
    // version always did over a file whose bytes were not the text noted.
    record(
        "a plan file taken in with CRLF and a byte order mark is written again LF-ended, without the mark",
        until(async || {
            let held = read(&plan_a);
            held.contains("PLAN_CRLF") && !held.contains('\r') && !held.starts_with('\u{feff}')
        })
        .await,
        json!(read(&plan_a)),
    );
    if let Some(plan_b) = &plan_b {
        let reached = until(async || read(plan_b).contains("PLAN_CRLF")).await;
        std::fs::write(plan_b, format!("{}PLAN_AFTER_CRLF\n", read(plan_b)))?;
        record(
            "a version from the other machine goes over a file taken in with CRLF, nothing of it kept aside",
            reached && until(async || read(&plan_a).contains("PLAN_AFTER_CRLF")).await && !kept_aside(&a, "PLAN_CRLF"),
            json!({"a": read(&plan_a), "kept aside": kept_aside(&a, "PLAN_CRLF")}),
        );
    }
    // 4. An editor's save: a new file renamed over the old.
    let temporary = plan_a.with_extension("md.swp");
    std::fs::write(&temporary, format!("{}PLAN_RENAMED\n", read(&plan_a)))?;
    std::fs::rename(&temporary, &plan_a)?;
    record(
        "a plan saved by renaming a new file over it is taken in",
        until(async || plan(&world, &resident).await.contains("PLAN_RENAMED")).await,
        json!(plan(&world, &resident).await),
    );
    // 5. Written while A's node is down: taken in once it is up.
    a_node.kill()?;
    a_node.wait()?;
    std::fs::write(&plan_a, format!("{}PLAN_WHILE_DOWN\n", read(&plan_a)))?;
    a_node = start(&a)?;
    anyhow::ensure!(online(&a).await, "A did not come back");
    record(
        "what was written while the node was down is taken in once it is up",
        until(async || plan(&world, &resident).await.contains("PLAN_WHILE_DOWN")).await,
        json!(plan(&world, &resident).await),
    );

    // 6. A new note written on A.
    let new_a = note_a.with_file_name("intake-new.md");
    let new_text = "---\nname: intake-new\ndescription: A note a program wrote\n---\nNEW_NOTE\n";
    std::fs::write(&new_a, new_text)?;
    record(
        "a new note file becomes a note, on both machines",
        until(async || {
            note(&world, &scope, "intake-new").await.is_ok_and(|(text, _, _)| text == new_text)
                && read(&note_b.with_file_name("intake-new.md")) == new_text
        })
        .await,
        json!(note(&world, &scope, "intake-new").await.ok().map(|(text, _, _)| text)),
    );
    // 7. A note without its header: kept aside, the file taken away.
    let bad = note_a.with_file_name("intake-bad.md");
    std::fs::write(&bad, "BAD_NOTE without a header\n")?;
    record(
        "a note without its header is kept aside and its file taken away",
        until(async || !bad.exists() && kept_aside(&a, "BAD_NOTE")).await,
        json!({"exists": bad.exists()}),
    );
    // 8. Both machines change the same line at once, no one waiting: one is
    // the latest version, the other an earlier version or kept aside.
    let (on_a, on_b) = (read(&note_a), read(&note_b));
    std::fs::write(&note_a, on_a.replace("LINE_TWO", "LINE_TWO_FROM_A"))?;
    std::fs::write(&note_b, on_b.replace("LINE_TWO", "LINE_TWO_FROM_B"))?;
    let settled = until(async || {
        let (now_a, now_b) = (read(&note_a), read(&note_b));
        now_a == now_b && note(&world, &scope, "intake-note").await.is_ok_and(|(text, _, _)| text == now_a)
    })
    .await;
    let (latest, versions, _) = note(&world, &scope, "intake-note").await?;
    let found = |marker: &str| {
        latest.contains(marker)
            || versions.iter().any(|text| text.contains(marker))
            || kept_aside(&a, marker)
            || kept_aside(&b, marker)
    };
    record(
        "the same line changed on both machines at once: both texts are kept, and both files come to the latest",
        settled && found("LINE_TWO_FROM_A") && found("LINE_TWO_FROM_B"),
        json!({"latest": latest, "versions": versions.len(), "a": read(&note_a), "b": read(&note_b)}),
    );
    // 9. A note removed on A is retired, and leaves B.
    std::fs::remove_file(&new_a)?;
    record(
        "a note whose file is removed is retired, and its file leaves the other machine",
        until(async || {
            note(&world, &scope, "intake-new").await.is_ok_and(|(_, _, retired)| retired)
                && !note_b.with_file_name("intake-new.md").exists()
        })
        .await,
        json!(note(&world, &scope, "intake-new").await.ok().map(|(_, _, retired)| retired)),
    );
    // 10. The project's description written by a program on A.
    let described_a = WorldDir::under(&a).town(&town).path().join(fastctx_types::project::DESCRIPTION_FILE);
    let described_b = WorldDir::under(&b).town(&town).path().join(fastctx_types::project::DESCRIPTION_FILE);
    let ready = until(async || described_a.exists()).await;
    std::fs::write(&described_a, format!("{}DESCRIBED_BY_A\n", read(&described_a)))?;
    record(
        "a project's description a program wrote becomes the record's next version, on both machines",
        ready
            && until(async || {
                world
                    .town(Some(town.clone()))
                    .await
                    .is_ok_and(|town| town.record.description.contains("DESCRIBED_BY_A"))
                    && read(&described_b).contains("DESCRIBED_BY_A")
            })
            .await,
        json!({"a": read(&described_a), "b": read(&described_b)}),
    );
    for mut child in [a_node, b_node] {
        let _ = child.kill();
        let _ = child.wait();
    }
    let _ = hub.kill();
    let _ = hub.wait();
    anyhow::ensure!(FAILED.load(std::sync::atomic::Ordering::Relaxed) == 0, "a check failed");
    Ok(())
}
