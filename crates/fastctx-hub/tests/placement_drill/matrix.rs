//! The command line's rights as a table: who runs a command (the person at
//! a computer, a conversation for an account, a colleague, a conversation
//! another account was assisted to, a conversation's job on another
//! machine), on what (an account's own settings and another's, machines the
//! account holds and others, conversations of its own and others', the
//! network's administration, goals, Claude Code's consent), before and after
//! a machine is shared, with an assisted conversation, and with a second
//! account logged in. What each must come to was written from the rules by
//! someone who did not read the code that judges it; each cell is held
//! against it, a change read back where it lands, a refusal shown to have
//! changed nothing.
use super::voice::{said, titled};
use super::*;
use fastctx_client::Conversation;
use fastctx_types::Address;
use fastctx_types::collab::{AgentLogin, Callee, Collab};
use fastctx_types::history::{HistoryCall, Scope};

const A: &str = "matrix-a";
const B: &str = "matrix-b";
const C: &str = "matrix-c";

/// Who runs a command: the person at the computer `root`, or the
/// conversation `at` on it.
#[derive(Clone, Copy)]
enum Who<'a> {
    Person(&'a Path, &'static str),
    Talk(&'a Path, &'a Address, &'static str),
}

/// Runs one cell and records whether it came to what the rule says; a
/// refusal is a refusal only when the command was understood.
async fn cell(id: &str, who: Who<'_>, args: &[&str], allow: bool, input: Option<&str>) -> (bool, String) {
    let (root, at, label) = match who {
        Who::Person(root, label) => (root, None, label),
        Who::Talk(root, at, label) => (root, Some(at), label),
    };
    let (ok, text) = said(root, at, args, input).await;
    let understood = !text.contains("Usage:") && !text.contains("unexpected argument");
    let came = if allow { ok } else { !ok && understood };
    let rule = if allow { "let through" } else { "refused" };
    record(&format!("{id}: {label} `fastctx {}` is {rule}", args.join(" ")), came, json!(text));
    (ok, text)
}

/// The days a `machine retention` read says the owner's own idle
/// conversations are kept, from its rule; none where it read no rule.
fn own_days(read: &str) -> Option<u64> {
    serde_json::from_str::<Value>(read).ok()?.get("rule")?.get("own_days")?.as_u64()
}

/// Waits for the conversation to stay idle for five seconds: a turn its goal
/// began meanwhile has ended.
async fn settled(host: &Path, resident: &str) -> bool {
    let mut quiet = 0;
    for _ in 0..480 {
        let now = now(host, resident);
        quiet = if now["activity"] == "idle" && now["turn"].is_null() { quiet + 1 } else { 0 };
        if quiet >= 20 {
            return true;
        }
        pause().await;
    }
    false
}

pub(super) async fn run(base: &Path) -> Result<()> {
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
    let (_owner_device, owner) = device(base, "matrix-phone", "owner", listen).await?;
    let (a, a_node) = node(base, A, "owner", listen).await?;
    let (ok, text) = said(&a, None, &["account", "new", "bob"], Some(&format!("{PASS}\n"))).await;
    anyhow::ensure!(ok, "bob could not be opened: {text}");
    let (b, b_node) = node(base, B, "bob", listen).await?;
    let (c, c_node) = node(base, C, "owner", listen).await?;
    let (_bob_device, bob) = device(base, "matrix-bob-phone", "bob", listen).await?;

    let home = base.join("codex");
    let bob_home = base.join("codex-bob");
    let c_home = base.join("codex-c");
    for other in [&bob_home, &c_home] {
        std::fs::create_dir_all(other)?;
        std::fs::copy(home.join("config.toml"), other.join("config.toml"))?;
    }
    let agent: AgentName = "codex".parse()?;
    for (world, on, login) in [(&owner, A, &home), (&bob, B, &bob_home), (&owner, C, &c_home)] {
        registration::add_login(world, on, &agent, login).await?;
        world
            .change_agent_login(on.parse()?, agent.clone(), login.clone(), true, true, true, None, Some(true))
            .await
            .context("enabling the mock login")?;
    }
    let open = async |world: &World, on: &str, login: &Path, text: &str| -> Result<Address> {
        let choices = fastctx_types::agents::Choices { home: Some(login.to_path_buf()), ..Default::default() };
        let said = world
            .open_with(agent.clone(), None, Some(on.parse()?), text.to_string(), Default::default(), choices)
            .await
            .with_context(|| format!("opening {text}"))?;
        Ok(said.to)
    };
    let ca = open(&owner, A, &home, "MATRIX_CA").await?;
    let a2 = open(&owner, A, &home, "MATRIX_A2").await?;
    let cc = open(&owner, C, &c_home, "MATRIX_CC").await?;
    let cb = open(&bob, B, &bob_home, "MATRIX_CB").await?;
    let b_old = open(&bob, B, &bob_home, "MATRIX_BOLD").await?;
    for (root, at) in [(&a, &ca), (&a, &a2), (&c, &cc), (&b, &cb), (&b, &b_old)] {
        anyhow::ensure!(idle_after(root, at.resident.as_str(), None).await, "{at:?} did not settle");
    }
    let tag = |at: &Address| format!("{}@{}", at.resident, at.machine);
    let (p_owner, p_bob) = (Who::Person(&a, "P-owner"), Who::Person(&b, "P-bob"));
    let (w_ca, w_cc, w_cb) = (Who::Talk(&a, &ca, "C-a"), Who::Talk(&c, &cc, "C-c"), Who::Talk(&b, &cb, "C-b"));

    // What the accounts keep, each its own: notes switched on for bob,
    // projects, a note of two versions in bob's, a skill and an MCP server
    // of the same name for each.
    for (root, account) in [(&a, "owner"), (&b, "bob")] {
        let (ok, text) = said(root, None, &["profile", "notes", "on"], None).await;
        anyhow::ensure!(ok, "{account}'s notes did not switch on: {text}");
    }
    for (root, project, title) in
        [(&a, "pr-owner", "Owner project"), (&a, "pr-team", "Team project"), (&b, "pr-bob", "Bob project")]
    {
        let (ok, text) =
            said(root, None, &["project", "new", project, "--name", title, "--what", "MATRIX_USER_WORDS"], None).await;
        anyhow::ensure!(ok, "{project} was not opened: {text}");
    }
    let (ok, text) = said(&a, None, &["project", "share", "pr-team", "bob"], None).await;
    anyhow::ensure!(ok, "pr-team was not shared with bob: {text}");
    // Saved once bob's device has heard of the project bob opened.
    for (version, words) in [(None, "MATRIX_NOTE_ONE"), (Some(1), "MATRIX_NOTE_TWO")] {
        let mut tries = 0;
        loop {
            let saved = bob
                .history(HistoryCall::Save {
                    scope: Scope::Project { project: "pr-bob".parse()? },
                    name: "marker".into(),
                    text: format!("---\nname: marker\ndescription: Matrix fixture\n---\n2026-12-05: {words}\n"),
                    expected: version,
                })
                .await;
            match saved {
                Ok(_) => break,
                Err(error) if tries < 240 && error.to_string().contains("no signed-in account has the project") => {
                    tries += 1;
                    pause().await;
                }
                Err(error) => return Err(error).with_context(|| format!("saving {words}")),
            }
        }
    }
    for (root, words) in [(&a, "MATRIX_SKILL_OWNER"), (&b, "MATRIX_SKILL_BOB")] {
        let folder = root.join("skills/demo");
        std::fs::create_dir_all(&folder)?;
        std::fs::write(folder.join("SKILL.md"), format!("---\nname: demo\ndescription: {words}\n---\n\n{words}\n"))?;
    }
    for (root, words) in [(&a, "MATRIX_SKILL_OWNER"), (&b, "MATRIX_SKILL_BOB")] {
        let mut seen = false;
        for _ in 0..240 {
            if said(root, None, &["skill", "--list"], None).await.1.contains(words) {
                seen = true;
                break;
            }
            pause().await;
        }
        anyhow::ensure!(seen, "the skill {words} was not taken in");
    }
    for (root, on) in [(&a, A), (&b, B)] {
        let (ok, text) = said(root, None, &["mcp", "add", "demo", "--on", on, "--", "/bin/true"], None).await;
        anyhow::ensure!(ok, "the MCP fixture was not added: {text}");
    }

    // The colleague C-a asks.
    let login = AgentLogin { machine: machine(A), agent: agent.clone(), home: None };
    let before = owner.collab_read(None, Some(name("owner"))).await?;
    owner
        .collab_write(
            None,
            Some(name("owner")),
            Collab {
                version: before.collab.version,
                on: true,
                callers: vec![login.clone()],
                callees: vec![Callee {
                    name: "helper".into(),
                    use_when: "matrix drill".into(),
                    login,
                    model: Some("mock-model".into()),
                    effort: None,
                    screen: false,
                    at_once: None,
                    preset: None,
                }],
                prompt: None,
                rules: String::new(),
                shelved: None,
                at_once: None,
            },
        )
        .await?;
    let mut offered = false;
    for _ in 0..240 {
        let machines =
            ask(&a, json!({"call":"machines","resident":ca.resident,"login":null,"thread":null,"scratch":false}))
                .await?;
        if machines.to_string().contains("helper") {
            offered = true;
            break;
        }
        pause().await;
    }
    anyhow::ensure!(offered, "the collaboration did not reach the conversation's machine");
    let reply = ask(
        &a,
        json!({"call":"ask","resident":ca.resident,"label":"matrix colleague","prompt":"MATRIX_COLLEAGUE","callee":"helper","login":null}),
    )
    .await?;
    let col: Address = serde_json::from_value(reply["colleague"].clone()).context("the colleague's address")?;
    anyhow::ensure!(idle_after(&a, col.resident.as_str(), None).await, "the colleague did not settle");
    let w_col = Who::Talk(&a, &col, "COL");

    // The account's own settings, for the account a conversation works for.
    cell("A01", p_owner, &["profile", "notes"], true, None).await;
    cell("A02", w_ca, &["profile", "notes"], true, None).await;
    let (ok, _) = cell("A03", w_ca, &["profile", "notes", "off"], true, None).await;
    let read = said(&a, None, &["profile", "notes"], None).await.1;
    record("A03 read back: the owner's switch is off", ok && read.contains("off"), json!(read));
    said(&a, None, &["profile", "notes", "on"], None).await;
    cell("A12", w_cb, &["profile"], true, None).await;
    let (ok, _) =
        cell("A13", w_ca, &["profile", "--agent", "claude", "--prompt", "MATRIX_OWNER_PROMPT"], true, None).await;
    let read = said(&a, None, &["profile"], None).await.1;
    record("A13 read back: the owner's Claude instructions", ok && read.contains("MATRIX_OWNER_PROMPT"), json!(read));
    let (ok, text) = cell("A14", w_cb, &["skill", "demo"], true, None).await;
    record(
        "A14 it reads its own account's skill, not the other's",
        ok && text.contains("MATRIX_SKILL_BOB") && !text.contains("MATRIX_SKILL_OWNER"),
        json!(text),
    );
    let (ok, _) = cell("A15", w_cc, &["skill", "rename", "demo", "demo-owner"], true, None).await;
    let owners = said(&a, None, &["skill", "--list"], None).await.1;
    let bobs = said(&b, None, &["skill", "--list"], None).await.1;
    record(
        "A15 read back: the owner's skill is renamed, bob's of that name is not",
        ok && owners.contains("demo-owner") && bobs.lines().any(|line| line.starts_with("demo:")),
        json!({"owner": owners, "bob": bobs}),
    );
    let (ok, text) = cell("A16", w_ca, &["mcp", "list"], true, None).await;
    record("A16 it lists the owner's servers", ok && text.contains("demo"), json!(text));
    cell("A17", p_owner, &["mcp", "list", "--as", "bob"], false, None).await;
    let (ok, _) = cell("A18", w_cb, &["mcp", "remove", "demo"], true, None).await;
    let owners = said(&a, None, &["mcp", "list"], None).await.1;
    record("A18 read back: the owner's server of that name stays", ok && owners.contains("demo"), json!(owners));
    cell("A22", w_ca, &["profile", "subagents", "list"], true, None).await;
    cell("A23", w_cb, &["profile", "subagents", "instructions", "--text", "MATRIX_BOB_SUBAGENTS"], true, None).await;
    let (ok, text) = cell("A24", w_cc, &["profile", "collab"], true, None).await;
    if ok && let Some(at) = text.find('{') {
        let shown: Value = serde_json::from_str(&text[at..]).unwrap_or(Value::Null);
        let file = base.join("matrix-collab.json");
        std::fs::write(&file, serde_json::to_vec(&shown["collab"])?)?;
        let file = file.to_string_lossy().into_owned();
        cell("A25", w_ca, &["profile", "collab", "--set", &file], true, None).await;
    }
    // Each writer must start from its own current revision.
    let (ok, text) = cell("A26", w_col, &["profile", "collab"], true, None).await;
    if ok {
        let at = text.find('{').context("the collaboration settings")?;
        let shown: Value = serde_json::from_str(&text[at..])?;
        let file = base.join("colleague-collab.json");
        std::fs::write(&file, serde_json::to_vec(&shown["collab"])?)?;
        cell("A27", w_col, &["profile", "collab", "--set", &file.to_string_lossy()], true, None).await;
    }
    cell("A28", w_cc, &["project", "show", "pr-owner"], true, None).await;
    let (ok, _) =
        cell("A29", w_ca, &["project", "edit", "pr-owner", "--name", "Owner project renamed"], true, None).await;
    let read = said(&a, None, &["project", "show", "pr-owner"], None).await.1;
    record("A29 read back: the project's name", ok && read.contains("Owner project renamed"), json!(read));
    let (_, _) =
        cell("A33", w_ca, &["project", "edit", "pr-owner", "--what", "MATRIX_NOT_THE_USERS"], false, None).await;
    let read = said(&a, None, &["project", "show", "pr-owner"], None).await.1;
    record(
        "A33 the user's instructions for the project are unchanged",
        !read.contains("MATRIX_NOT_THE_USERS"),
        json!(read),
    );
    cell("A34", w_cb, &["project", "move", "pr-team", "--to", "bob", "--as", "bob"], false, None).await;
    let (ok, text) = cell("A09", w_cb, &["history", "read", "marker", "--project", "pr-bob"], true, None).await;
    record("A09 it reads its account's note", ok && text.contains("MATRIX_NOTE_TWO"), json!(text));
    let (ok, _) =
        cell("A10", w_cb, &["history", "restore", "marker", "--version", "1", "--project", "pr-bob"], true, None).await;
    let read = said(&b, None, &["history", "read", "marker", "--project", "pr-bob"], None).await.1;
    record("A10 read back: the first version is the newest again", ok && read.contains("MATRIX_NOTE_ONE"), json!(read));
    let (ok, text) =
        cell("A32", w_cb, &["project", "edit", "pr-team", "--name", "Team project by bob"], true, None).await;
    let owner_copy = said(&a, None, &["project", "show", "pr-team"], None).await.1;
    record(
        "A32 an edit preserves machines only the project owner can see",
        ok && !text.contains(A) && owner_copy.contains("Team project by bob") && owner_copy.contains(A),
        json!({"editor":text, "owner":owner_copy}),
    );

    let team: fastctx_types::TownName = "pr-team".parse()?;
    let updated = bob
        .edit_town(
            Some(team.clone()),
            fastctx_types::project::RecordFields {
                name: Some("Team project from phone".into()),
                machines: Some(Vec::new()),
                places: Some(Vec::new()),
                ..Default::default()
            },
        )
        .await?;
    let owner_copy = said(&a, None, &["project", "show", "pr-team"], None).await.1;
    record(
        "A32 the device sends an empty projection and the original machine remains",
        updated.record.machines.is_empty() && owner_copy.contains("Team project from phone") && owner_copy.contains(A),
        json!({"editor": updated.record.machines, "owner": owner_copy}),
    );
    // Machines, before bob shares his.
    cell("M01", w_ca, &["machine", "stats", A], true, None).await;
    // How a machine is doing is told to those who may work on it, as the
    // network's super administrator may on its members' machines: the
    // person and the conversation alike.
    cell("M02", w_ca, &["machine", "stats", B], true, None).await;
    cell("M02p", p_owner, &["machine", "stats", B], true, None).await;
    cell("M04", w_ca, &["machine", "room", C], true, None).await;
    let (ok, _) = cell("M05", w_ca, &["machine", "retention", C, "--own", "60"], true, None).await;
    let read = said(&c, None, &["machine", "retention", C], None).await.1;
    record(
        "M05 read back: the other machine keeps idle conversations 60 days",
        ok && own_days(&read) == Some(60),
        json!(read),
    );
    let (_, text) = cell("M06", w_ca, &["machine", "retention", B, "--own", "90"], false, None).await;
    let read = said(&b, None, &["machine", "retention", B], None).await.1;
    record(
        "M06 bob's machine keeps its rule, refused for who asks rather than what",
        serde_json::from_str::<Value>(&read).is_ok_and(|value| value.get("rule").is_some())
            && own_days(&read) != Some(90)
            && !text.contains("one of ["),
        json!({"refused": text, "read": read}),
    );
    cell("F01", p_owner, &["agent", "consent", A], true, None).await;
    cell("F04", w_cc, &["agent", "consent", A, "--withdraw"], true, None).await;
    cell("F05", w_ca, &["agent", "consent", B], false, None).await;

    // Conversations.
    let (ca_tag, a2_tag, cc_tag, cb_tag, b_old_tag) = (tag(&ca), tag(&a2), tag(&cc), tag(&cb), tag(&b_old));
    cell("C01", p_owner, &["conversation", "export", &ca_tag], true, None).await;
    cell("C02", w_ca, &["conversation", "export", &ca_tag], true, None).await;
    let (ok, _) = cell("C03", w_ca, &["conversation", "rename", &ca_tag, "matrix-self"], true, None).await;
    record("C03 read back", ok && titled(&a, &ca, "matrix-self").await, json!(null));
    let (ok, _) = cell("C04", w_ca, &["conversation", "rename", &a2_tag, "matrix-sibling"], true, None).await;
    record("C04 read back", ok && titled(&a, &a2, "matrix-sibling").await, json!(null));
    cell("C05", w_ca, &["conversation", "export", &cc_tag], true, None).await;
    let (ok, _) = cell("C06", w_ca, &["conversation", "rename", &cc_tag, "matrix-far"], true, None).await;
    record("C06 read back", ok && titled(&c, &cc, "matrix-far").await, json!(null));
    cell("C07", w_cc, &["stop", &a2_tag], true, None).await;
    cell("C08", p_bob, &["conversation", "export", &cb_tag], true, None).await;
    cell("C09", w_ca, &["conversation", "export", &cb_tag], false, None).await;
    cell("C10", w_ca, &["conversation", "rename", &cb_tag, "matrix-taken"], false, None).await;
    record(
        "C10 bob's conversation keeps its name",
        now(&b, cb.resident.as_str())["title"].as_str() != Some("matrix-taken"),
        json!(null),
    );
    let col_tag = tag(&col);
    cell("C20", w_col, &["conversation", "export", &col_tag], true, None).await;
    cell("C21", w_col, &["conversation", "export", &ca_tag], true, None).await;
    let (ok, _) = cell("C22", w_col, &["conversation", "rename", &ca_tag, "matrix-peer"], true, None).await;
    record("C22 read back", ok && titled(&a, &ca, "matrix-peer").await, json!(null));
    let (ok, _) = cell("C23", w_col, &["conversation", "rename", &col_tag, "matrix-colleague"], true, None).await;
    record("C23 read back", ok && titled(&a, &col, "matrix-colleague").await, json!(null));
    let (ok, _) = cell("C24", w_ca, &["talk", &a2_tag, "MATRIX_FROM_CA"], true, None).await;
    record(
        "C24 heard as the conversation's own words",
        ok && heard_from(&owner, &a2, &ca, "MATRIX_FROM_CA").await,
        json!(null),
    );

    // The network's administration.
    cell("H01", p_owner, &["account", "new", "lab-owner"], true, Some(&format!("{PASS}\n"))).await;
    cell("H02", w_ca, &["account", "new", "lab-ca"], true, Some(&format!("{PASS}\n"))).await;
    cell("H03", w_cb, &["account", "new", "lab-cb"], false, Some(&format!("{PASS}\n"))).await;
    cell("H04", w_ca, &["hub", "registration", "on"], true, None).await;
    cell("H05", p_bob, &["hub", "registration", "off"], false, None).await;
    cell("H06", p_owner, &["hub", "pace"], true, None).await;
    cell("H07", w_cc, &["hub", "pace", "1"], true, None).await;
    cell("H08", w_cb, &["hub", "pace", "2"], false, None).await;
    said(&a, None, &["hub", "pace", "none"], None).await;
    let (ok, text) = cell("H09", w_ca, &["hub", "log"], true, None).await;
    record(
        "H09 the management log tells of the registration and the pace",
        ok && text.contains("registration") || text.contains("pace"),
        json!(text.chars().take(400).collect::<String>()),
    );
    let (ok, text) = said(&b, Some(&cb), &["hub", "log"], None).await;
    // Network settings are told to every account; the records of a project
    // or a conversation only to their accounts.
    let leaked = ["pr-owner", ca.resident.as_str(), a2.resident.as_str()].iter().any(|word| text.contains(word));
    record(
        "H10: C-b reads none of the owner's own project and conversation records in the management log",
        ok && !leaked,
        json!(text.chars().take(600).collect::<String>()),
    );

    // Goals.
    cell("G01", w_ca, &["goal"], true, None).await;
    cell("G02", w_cc, &["goal", "--of", &ca_tag], true, None).await;
    cell("G03", w_cb, &["goal", "--of", &ca_tag, "--past"], false, None).await;
    cell("G04", w_col, &["goal", "--of", &ca_tag], true, None).await;
    cell("G12", w_ca, &["goal", "--of", &cc_tag, "set", "MATRIX_NOT_YOURS"], false, None).await;

    // A job of C-a's on another machine asks there and is refused: the
    // machine the conversation lives on asks for it.
    let out = base.join("matrix-remote");
    std::fs::create_dir_all(&out)?;
    let before = last_turn(&a, ca.resident.as_str());
    let o = out.display();
    owner
        .talk(
            ca.resident.clone(),
            Some(A.parse()?),
            format!(
                "MATRIX_REMOTE [[run: on {C} <<'ASK'\nfastctx profile notes > '{o}/m10' 2>&1\nfastctx machine room {C} 512 > '{o}/m11' 2>&1\nfastctx agent consent {C} > '{o}/f09' 2>&1\nfastctx goal set MATRIX_REMOTE_GOAL > '{o}/g13' 2>&1\nASK]]"
            ),
        )
        .await?;
    anyhow::ensure!(idle_after(&a, ca.resident.as_str(), before).await, "the remote job's turn did not settle");
    for id in ["m10", "m11", "f09"] {
        let said = std::fs::read_to_string(out.join(id)).unwrap_or_default();
        record(
            &format!("{}: J-a, C-a's job on {C}, is refused what it asks there", id.to_uppercase()),
            said.contains("on the machine it lives on"),
            json!(said),
        );
    }
    // Its own goal, unlike those, is asked of the machine it lives on for it,
    // as marking one is: a hub or node that cannot take it would refuse.
    let answered = std::fs::read_to_string(out.join("g13")).unwrap_or_default();
    let objective = super::voice_own::current(&owner, &ca).await.map(|goal| goal.objective);
    record(
        &format!("G13: J-a, C-a's job on {C}, sets C-a a goal while it has none"),
        objective.as_deref() == Some("MATRIX_REMOTE_GOAL"),
        json!({"said": answered, "objective": objective}),
    );
    if objective.is_some() {
        super::voice_own::change(&owner, &ca, fastctx_types::goals::UserChange::Clear, "matrix-remote-clear").await?;
        anyhow::ensure!(settled(&a, ca.resident.as_str()).await, "C-a did not settle after its goal was cleared");
    }

    // Bob shares his machine with the owner.
    let (ok, _) = cell("M17", w_cb, &["share", B, "owner", "--as", "bob"], true, None).await;
    anyhow::ensure!(ok, "the share did not go");
    share_in_force(&b, B, "owner").await?;
    let b_new = open(&bob, B, &bob_home, "MATRIX_BNEW").await?;
    anyhow::ensure!(idle_after(&b, b_new.resident.as_str(), None).await, "the shared birth did not settle");
    let b_new_tag = tag(&b_new);
    cell("M02+", w_ca, &["machine", "stats", B], true, None).await;
    // A machine's rule of keeping is its owner's and the accounts it
    // assists, not those it is shared with: the person alike.
    cell("M07", w_ca, &["machine", "retention", B], false, None).await;
    cell("M07p", p_owner, &["machine", "retention", B], false, None).await;
    cell("F06", w_ca, &["agent", "consent", B], true, None).await;
    cell("C11", w_ca, &["conversation", "export", &b_new_tag], true, None).await;
    let (ok, _) = cell("C12", w_ca, &["conversation", "rename", &b_new_tag, "matrix-shared"], true, None).await;
    record("C12 read back", ok && titled(&b, &b_new, "matrix-shared").await, json!(null));
    let (ok, text) = said(&a, Some(&ca), &["conversation", "export", &b_old_tag], None).await;
    record(
        "C13 (either reading): a conversation born private before the share",
        true,
        json!({"ok": ok, "text": text.chars().take(200).collect::<String>()}),
    );
    // A project the user opened on a machine has that machine's holders for
    // its co-owners (`projects`): shared whole, bob's machine gives the
    // owner bob's project opened there, the person and the conversation
    // alike.
    cell("A11", w_ca, &["history", "read", "marker", "--project", "pr-bob"], true, None).await;
    cell("A11p", p_owner, &["history", "read", "marker", "--project", "pr-bob"], true, None).await;
    let (ok, _) =
        cell("A31", w_ca, &["project", "edit", "pr-bob", "--name", "Bob project as co-owner"], true, None).await;
    let read = said(&b, None, &["project", "show", "pr-bob"], None).await.1;
    record(
        "A31 read back: bob's machine reads the name the co-owner gave",
        ok && read.contains("Bob project as co-owner"),
        json!(read),
    );

    // The owner assists bob with the login on its first machine.
    owner
        .account(
            None,
            name("owner"),
            AccountChange::Assist {
                machine: machine(A),
                to: name("bob"),
                agent: agent.clone(),
                home: Some(home.clone()),
                assisting: true,
                until: None,
                weekly: None,
                daily: None,
                five_hour: None,
                turns: None,
                share: None,
                manages: None,
                direct: None,
                purge: false,
                all_assists: false,
                shown: Vec::new(),
            },
        )
        .await
        .context("granting assistance")?;
    tokio::time::sleep(Duration::from_secs(2)).await;
    let ba = open(&bob, A, &home, "MATRIX_BA").await?;
    anyhow::ensure!(idle_after(&a, ba.resident.as_str(), None).await, "the assisted conversation did not settle");
    let ba_tag = tag(&ba);
    let w_ba = Who::Talk(&a, &ba, "C-b-assisted");
    cell("A08 setup", p_owner, &["profile", "notes", "off"], true, None).await;
    let (ok, text) = cell("A08", w_ba, &["profile", "notes"], true, None).await;
    record("A08 reads bob's setting, not the host's", ok && text.contains("notes are on"), json!(text));
    cell("A08 other", w_ba, &["profile", "notes", "--as", "owner"], false, None).await;
    cell("A08 collab", w_ba, &["profile", "collab"], true, None).await;
    cell("A08 restore", p_owner, &["profile", "notes", "on"], true, None).await;
    cell("A19", w_ba, &["mcp", "list", "--as", "owner"], false, None).await;
    cell("A30", w_ba, &["project", "show", "pr-owner"], false, None).await;
    cell("M03", w_ba, &["machine", "stats", A], false, None).await;
    cell("M14", w_ba, &["data", "clear-cache"], false, None).await;
    let p_bob_a = Who::Person(&b, "P-bob");
    cell("M15", p_bob_a, &["machine", "retention", A, "--mine", "3", "--as", "bob"], true, None).await;
    cell("M16", p_bob_a, &["machine", "retention", A, "--own", "30", "--as", "bob"], false, None).await;
    cell("C14", w_ca, &["conversation", "export", &ba_tag], false, None).await;
    cell("C15", p_owner, &["conversation", "rename", &ba_tag, "matrix-taken"], false, None).await;
    cell("C16", w_ba, &["conversation", "export", &ba_tag], true, None).await;
    let (ok, _) = cell("C17", w_ba, &["conversation", "rename", &cb_tag, "matrix-by-assisted"], true, None).await;
    record("C17 read back", ok && titled(&b, &cb, "matrix-by-assisted").await, json!(null));
    cell("C18", w_ba, &["conversation", "rename", &ca_tag, "matrix-taken"], false, None).await;
    cell("F07", w_ba, &["agent", "consent", A], false, None).await;
    cell("H11", w_ba, &["hub", "log", "--as", "owner"], false, None).await;
    let home_text = home.to_string_lossy().into_owned();
    cell("R08", w_ca, &["agent", "risk", A, "--agent", "codex", "--home", &home_text, "--as", "owner"], true, None)
        .await;
    cell(
        "R09",
        w_ca,
        &["pause", A, "--agent", "codex", "--home", &home_text, "--account", "bob", "--by", "owner"],
        true,
        None,
    )
    .await;

    // With bob logged in on the owner's first machine too.
    let (ok, text) = said(&a, None, &["login", &listen.to_string(), "bob"], Some(&format!("{PASS}\n"))).await;
    anyhow::ensure!(ok, "bob could not log in on {A}: {text}");
    cell("A04", w_ca, &["profile", "notes", "--as", "bob"], false, None).await;
    cell("A05", w_ca, &["profile", "notes", "off", "--as", "bob"], false, None).await;
    let read = said(&b, None, &["profile", "notes"], None).await.1;
    record("A05 bob's switch stays on", read.contains("on"), json!(read));
    cell("A06", p_owner, &["profile", "notes", "--as", "bob"], true, None).await;
    cell("A07", p_bob, &["profile", "notes", "off"], true, None).await;

    drop((a_node, b_node, c_node));
    let _ = hub.kill();
    Ok(())
}

/// Whether `to` heard `text` from `from`, as its history says, within a minute.
async fn heard_from(world: &World, to: &Address, from: &Address, text: &str) -> bool {
    use fastctx_types::session::{Happened, Speaker};
    for _ in 0..60 {
        if let Ok((_, history)) = Conversation::watch(world, to.resident.clone(), Some(to.machine.clone().into())).await
            && history.iter().any(|event| {
                matches!(&event.happened, Happened::Heard { from: Some(Speaker::Resident { address }), text: said, .. }
                    if address.resident == from.resident && said.contains(text))
            })
        {
            return true;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    false
}
