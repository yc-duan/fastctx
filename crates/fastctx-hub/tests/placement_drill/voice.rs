//! A conversation asks the World what the user may (`design-2` §7, 同权),
//! with the command line as a conversation runs it: for the account it
//! works for and no other, even with another logged in on its machine; of
//! the machines that account holds; on the machine it lives on, a job of
//! it elsewhere being refused; colleagues have the same account scope; their words
//! to another conversation are its own, and a conversation it opens says
//! who opened it; what it sets for itself (`voice_own`). Each answer is held
//! against what the rule says it must be, and what a change changed is read
//! back where it lives.
use super::*;
use fastctx_client::Conversation;
use fastctx_types::Address;
use fastctx_types::collab::{AgentLogin, Callee, Collab};
use fastctx_types::session::{Happened, Speaker};

const A: &str = "voice-a";
const B: &str = "voice-b";
/// The owner's second machine.
const C: &str = "voice-c";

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
    let (_owner_device, owner) = device(base, "voice-phone", "owner", listen).await?;
    let (a, a_node) = node(base, A, "owner", listen).await?;
    // The network's super administrator opens an account from the command line.
    let (ok, text) = said(&a, None, &["account", "new", "bob"], Some(&format!("{PASS}\n"))).await;
    record(
        "the super administrator opens an account from the command line",
        ok && text.contains("bob is opened"),
        json!(text),
    );
    let (b, b_node) = node(base, B, "bob", listen).await?;
    let (c, c_node) = node(base, C, "owner", listen).await?;
    let (_bob_device, bob) = device(base, "voice-bob-phone", "bob", listen).await?;

    // Each machine runs the mock in a login of its own, as two computers would.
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
        let opened = world
            .change_agent_login(on.parse()?, agent.clone(), login.clone(), true, true, true, None, Some(true))
            .await
            .context("enabling the mock login")?;
        anyhow::ensure!(
            matches!(opened.end, Some(fastctx_types::logins::ChangeEnd::Done { .. })),
            "opening the workbench in {on}'s login failed: {opened:?}"
        );
    }
    let open = async |world: &World, on: &str, login: &Path, text: &str| -> Result<Address> {
        let choices = fastctx_types::agents::Choices { home: Some(login.to_path_buf()), ..Default::default() };
        let said = world
            .open_with(agent.clone(), None, Some(on.parse()?), text.to_string(), Default::default(), choices)
            .await
            .with_context(|| format!("opening {text}"))?;
        Ok(said.to)
    };
    let first = open(&owner, A, &home, "VOICE_FIRST").await?;
    let second = open(&owner, A, &home, "VOICE_SECOND").await?;
    let bobs = open(&bob, B, &bob_home, "VOICE_BOB").await?;
    let third = open(&owner, C, &c_home, "VOICE_THIRD").await?;
    for (root, address) in [(&a, &first), (&a, &second), (&b, &bobs), (&c, &third)] {
        anyhow::ensure!(idle_after(root, address.resident.as_str(), None).await, "{address:?} did not settle");
    }
    let second_tag = second.resident.to_string();

    // For the account it works for.
    let (ok, text) = said(&a, Some(&first), &["conversation", "rename", &second_tag, "voice-renamed"], None).await;
    record(
        "a conversation renames another of its account on its machine",
        ok && titled(&a, &second, "voice-renamed").await,
        json!(text),
    );
    let third_tag = format!("{}@{C}", third.resident);
    let (ok, text) = said(&a, Some(&first), &["conversation", "rename", &third_tag, "voice-far"], None).await;
    record(
        "and one of its account on another machine, asked there as its account",
        ok && titled(&c, &third, "voice-far").await,
        json!(text),
    );
    let (ok, text) = said(&a, Some(&first), &["talk", &second_tag, "VOICE_HELLO_FROM_FIRST"], None).await;
    record("its words go to another conversation of its account", ok && text.starts_with("told "), json!(text));
    let heard = heard_from(&owner, &second, &first, "VOICE_HELLO_FROM_FIRST").await;
    record("and are heard there as its own, not the user's", heard, json!(null));
    let home_text = home.to_string_lossy().into_owned();
    let (ok, text) =
        said(&a, Some(&first), &["talk", "--open", "codex", "--home", &home_text, "VOICE_OPENED_BY_FIRST"], None).await;
    let opened = text
        .strip_prefix("opened ")
        .and_then(|rest| rest.split(':').next())
        .and_then(|tag| tag.split_once('@'))
        .and_then(|(resident, machine)| {
            Some(Address { resident: resident.parse().ok()?, machine: machine.parse().ok()? })
        });
    record("it opens a conversation for its account", ok && opened.is_some(), json!(text));
    if let Some(opened) = &opened {
        let first_words = first_heard(&owner, opened).await.unwrap_or_default();
        record(
            "whose first words say which conversation opened it",
            first_words.starts_with(&format!("These words are from the conversation {} on {A}", first.resident))
                && first_words.contains("VOICE_OPENED_BY_FIRST"),
            json!(first_words),
        );
    }
    let (ok, text) = said(&a, Some(&first), &["goal", "--of", &second_tag], None).await;
    record("it reads another conversation's goal", ok, json!(text));
    let (ok, text) = said(&a, Some(&first), &["conversation", "export", &second_tag], None).await;
    record(
        "it exports another conversation as Markdown, its words in it as its own",
        ok && text.contains("VOICE_HELLO_FROM_FIRST") && text.contains(&format!("## {} ({A})", first.resident)),
        json!(text.chars().take(600).collect::<String>()),
    );
    let (ok, text) = said(&a, Some(&first), &["machine", "room", A], None).await;
    record(
        "it reads the memory kept free on a machine its account holds",
        ok && text.contains("MB is kept free"),
        json!(text),
    );
    let (ok, text) = said(&a, Some(&first), &["hub", "registration", "on"], None).await;
    record("it changes what its account, the network's super administrator, may change", ok, json!(text));
    super::voice_own::goal(&a, &owner, &first).await?;
    super::voice_own::consent(base, &a, &first, C, B).await;
    let (ok, text) = said(&a, Some(&first), &["help"], None).await;
    record(
        "its help lists every command by group, without those that need a terminal",
        ok && text.contains("Conversations:") && text.contains("  conversation ") && !text.contains("\n  ui "),
        json!(text.chars().take(400).collect::<String>()),
    );

    // For no other account, nor its machines and conversations.
    let (ok, text) = said(&a, Some(&first), &["profile", "notes", "--as", "bob"], None).await;
    record(
        "it is refused acting for another account",
        !ok && text.contains("acts only for the account it works for"),
        json!(text),
    );
    let bobs_tag = format!("{}@{B}", bobs.resident);
    let (ok, text) = said(&a, Some(&first), &["conversation", "rename", &bobs_tag, "taken"], None).await;
    record(
        "it is refused renaming a conversation of another account, judged where that one lives",
        !ok && text.contains("does not work for the account")
            && now(&b, bobs.resident.as_str())["title"].as_str() != Some("taken"),
        json!(text),
    );
    let (ok, text) = said(&a, Some(&first), &["machine", "room", B, "512"], None).await;
    record("it is refused changing a machine its account does not hold", !ok && text.contains("holds it"), json!(text));
    let first_tag = format!("{}@{A}", first.resident);
    let (ok, text) = said(&b, Some(&bobs), &["conversation", "rename", &first_tag, "taken"], None).await;
    record(
        "the other account's conversation is refused the same way",
        !ok && (text.contains("may not use") || text.contains("does not work for the account")),
        json!(text),
    );
    // With the other account logged in on its machine too, what it asks
    // elsewhere is still asked as its own account, which may not.
    let (ok, text) = said(&a, None, &["login", &listen.to_string(), "bob"], Some(&format!("{PASS}\n"))).await;
    anyhow::ensure!(ok, "bob could not log in on {A}: {text}");
    let (ok, text) = said(&a, Some(&first), &["conversation", "rename", &bobs_tag, "borrowed"], None).await;
    let untouched = now(&b, bobs.resident.as_str())["title"].as_str() != Some("borrowed");
    record(
        "with another account logged in on its machine, it is still refused that account's conversation elsewhere",
        !ok && untouched && text.contains("does not work for the account"),
        json!(text),
    );
    // A job of it on another machine is refused there; the machine it
    // lives on asks for it.
    let out = base.join("voice-remote.txt");
    let before = now(&a, first.resident.as_str())["last_turn"].as_str().map(str::to_string);
    owner
        .talk(
            first.resident.clone(),
            Some(A.parse()?),
            format!("VOICE_REMOTE [[run: on {C} <<'ASK'\nfastctx machine room > '{}' 2>&1\nASK]]", out.display()),
        )
        .await?;
    anyhow::ensure!(idle_after(&a, first.resident.as_str(), before).await, "the remote job's turn did not settle");
    let remote = std::fs::read_to_string(&out).unwrap_or_default();
    record(
        "a conversation's job on another machine is refused what it asks on the machine it lives on",
        remote.contains("on the machine it lives on"),
        json!(remote),
    );

    // Run the same account and goal checks from a delegated conversation.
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
                    use_when: "voice drill".into(),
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
            ask(&a, json!({"call":"machines","resident":first.resident,"login":null,"thread":null,"scratch":false}))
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
        json!({"call":"ask","resident":first.resident,"label":"voice colleague","prompt":"VOICE_COLLEAGUE","callee":"helper","login":null}),
    )
    .await?;
    let colleague: Address = serde_json::from_value(reply["colleague"].clone()).context("the colleague's address")?;
    anyhow::ensure!(idle_after(&a, colleague.resident.as_str(), None).await, "the colleague did not settle");
    let (ok, text) = said(&a, Some(&colleague), &["machine", "room", A], None).await;
    record("a colleague reads its account's machine", ok && text.contains("MB is kept free"), json!(text));
    let (ok, text) = said(&a, Some(&colleague), &["conversation", "rename", &second_tag, "by-colleague"], None).await;
    record(
        "a colleague acts on another conversation of its account",
        ok && titled(&a, &second, "by-colleague").await,
        json!(text),
    );
    let (ok, text) = said(&a, Some(&colleague), &["profile", "notes", "--as", "bob"], None).await;
    record("a colleague cannot borrow a second login", !ok && text.contains("acts only for"), json!(text));
    let colleague_tag = colleague.resident.to_string();
    let (ok, text) = said(&a, Some(&colleague), &["conversation", "rename", &colleague_tag, "itself"], None).await;
    record("a colleague renames itself", ok, json!(text));
    super::voice_own::goal(&a, &owner, &colleague).await?;
    super::voice_own::consent(base, &a, &colleague, C, B).await;
    let nested = ask(
        &a,
        json!({"call":"ask","resident":colleague.resident,"label":"nested","prompt":"NESTED","callee":"helper","login":null}),
    )
    .await;
    let reason = nested.err().map(|e| e.to_string()).unwrap_or_default();
    record("delegation stops at one level", reason.contains("do not ask for colleagues"), json!(reason));

    // The person at the computer.
    let (ok, text) = said(&a, None, &["hub", "log"], None).await;
    record(
        "the person reads the network's management log",
        ok && text.contains("\"reply\""),
        json!(text.chars().take(300).collect::<String>()),
    );

    drop((a_node, b_node, c_node));
    let _ = hub.kill();
    Ok(())
}

/// What the command line of the node at `root` says to `args`, run as the
/// conversation at `address` where one is given, with `input` on its
/// standard input; whether it succeeded, and its output and errors.
pub(super) async fn said(root: &Path, address: Option<&Address>, args: &[&str], input: Option<&str>) -> (bool, String) {
    let mut command = tokio::process::Command::from(command(root, &root.join("bin/fastctx")));
    if let Some(address) = address {
        command.env("FASTCTX_RESIDENT", address.tag());
    }
    command.args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
    if input.is_some() {
        command.stdin(Stdio::piped());
    }
    let Ok(mut child) = command.spawn() else { return (false, "the command did not start".into()) };
    if let (Some(text), Some(mut stdin)) = (input, child.stdin.take()) {
        use tokio::io::AsyncWriteExt as _;
        let _ = stdin.write_all(text.as_bytes()).await;
    }
    match tokio::time::timeout(Duration::from_secs(120), child.wait_with_output()).await {
        Ok(Ok(out)) => (
            out.status.success(),
            format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)),
        ),
        Ok(Err(error)) => (false, error.to_string()),
        Err(_) => (false, "the command did not end within two minutes".into()),
    }
}

/// Whether the conversation `at` on `root` is named `name`, as its host gave
/// it, within thirty seconds.
pub(super) async fn titled(root: &Path, at: &Address, name: &str) -> bool {
    for _ in 0..120 {
        if now(root, at.resident.as_str())["title"].as_str() == Some(name) {
            return true;
        }
        pause().await;
    }
    false
}

/// Whether `to` heard `text` from `from`, as its history says, within a minute.
async fn heard_from(world: &World, to: &Address, from: &Address, text: &str) -> bool {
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

/// The first words `at` heard, as its history says, within a minute.
async fn first_heard(world: &World, at: &Address) -> Option<String> {
    for _ in 0..60 {
        if let Ok((_, history)) = Conversation::watch(world, at.resident.clone(), Some(at.machine.clone().into())).await
            && let Some(text) = history.iter().find_map(|event| match &event.happened {
                Happened::Heard { text, .. } => Some(text.clone()),
                _ => None,
            })
        {
            return Some(text);
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    None
}
