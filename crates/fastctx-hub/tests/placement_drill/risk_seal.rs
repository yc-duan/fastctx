//! What a seal stops on other machines, and a holder's reading of what was
//! sealed (`agent-pause-risk-control`, 强停, 持有者只读地看), on real nodes
//! with the official Codex and a mock model: a conversation on one machine
//! asks a colleague on another, which starts a command there, and starts a
//! command there itself; sealed as an event would seal it
//! (`FASTCTX_LAB_SEAL_FROM`), its colleague stops for good in its own records,
//! both commands are stopped saying why, and words to the colleague are
//! refused for good, across a restart of its machine too. A holder of the
//! sealed conversation's machine reads its archive from that machine through
//! the hub; one who holds it not cannot. The seal pauses its subject on its
//! login as an event does: another conversation of the account there waits,
//! and goes on once the holder lets the pause go, while the sealed one stays
//! sealed. Its goal pauses with the pause, cannot be taken up while it
//! holds, and stays paused once it is let go, for the user to take up. Given
//! an earlier release (`FASTCTX_DRILL_EARLIER`), a colleague on a machine of
//! it is told only that the conversation left, and that machine goes on
//! answering.
use super::*;
use fastctx_types::access::HubAccount;
use fastctx_types::agent::{ModelProtocol, ModelSettings, OutputLimit};
use fastctx_types::collab::{AgentLogin, Callee, Collab};
use fastctx_types::goals::{Request as GoalRequest, Status, Updated, UserChange};
use fastctx_types::risk::{PauseAsk, PauseState};
use fastctx_types::sentinel_settings::{KeyName, Secret, Settings, SettingsReply, WriteSettings};
use fastctx_types::{Address, Call, Reply};

/// Turns goals on for the owner, its model the mock at `endpoint`.
async fn goals_on(world: &World, endpoint: &str) -> Result<()> {
    let account = Some(name("owner"));
    let SettingsReply::View { view } = world.sentinel_settings(None, account.clone(), None).await? else {
        anyhow::bail!("sentinel settings conflicted")
    };
    let settings = Settings {
        sentinels: true,
        goals: true,
        home: Some(machine("host")),
        model: Some(ModelSettings {
            protocol: ModelProtocol::OpenAi,
            endpoint: endpoint.into(),
            model: "placement-mock".into(),
            output_limit: OutputLimit::MaxCompletionTokens,
        }),
        search: None,
    };
    world.sentinel_settings(None, account.clone(), Some(WriteSettings { expected: view.version, settings })).await?;
    world.sentinel_key(None, account, KeyName::Model, Some(Secret("seal-fixture-not-a-credential".into()))).await?;
    Ok(())
}

/// The goal of the conversation `id` on the host, as it stands.
async fn goal_of(world: &World, id: &str) -> Result<fastctx_types::goals::View> {
    match world.goal(id.parse()?, Some("host".parse()?), None, GoalRequest::Read).await? {
        Updated::Goal { view } => Ok(*view),
        other => anyhow::bail!("reading the goal answered {other:?}"),
    }
}

/// Asks of the goal of `id` on the host, as it was last read at `expected`.
async fn change_goal(
    world: &World,
    id: &str,
    operation: &str,
    expected: Option<u64>,
    change: UserChange,
) -> Result<Updated> {
    Ok(world
        .goal(
            id.parse()?,
            Some("host".parse()?),
            None,
            GoalRequest::Change { operation: operation.into(), expected, change },
        )
        .await?)
}

/// The command each side starts on the colleague's machine, found again by it.
const LONG: &str = "sleep 600";

/// The command records under `root` whose script says `marker`, as each
/// file holds it.
fn commands(root: &Path, marker: &str) -> Vec<Value> {
    fn walk(directory: &Path, marker: &str, depth: usize, found: &mut Vec<Value>) {
        let Ok(entries) = std::fs::read_dir(directory) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() && depth < 8 {
                walk(&path, marker, depth + 1, found);
            } else if path.extension().is_some_and(|extension| extension == "json")
                && path.parent().and_then(Path::file_name).is_some_and(|name| name == "jobs")
                && let Ok(text) = std::fs::read_to_string(&path)
                && text.contains(marker)
                && let Ok(record) = serde_json::from_str::<Value>(&text)
            {
                found.push(record);
            }
        }
    }
    let mut found = Vec::new();
    walk(&root.join("world"), marker, 0, &mut found);
    found
}

/// Whether the logins listed say the login `home` has its automatic pausing
/// off: none where they list no such login.
fn auto_off(listed: &Value, home: &Path) -> Option<bool> {
    fn walk(value: &Value, home: &str) -> Option<bool> {
        match value {
            Value::Object(map) if map.get("dir").and_then(Value::as_str) == Some(home) => {
                Some(map.get("auto_off").and_then(Value::as_bool).unwrap_or(false))
            }
            Value::Object(map) => map.values().find_map(|child| walk(child, home)),
            Value::Array(items) => items.iter().find_map(|child| walk(child, home)),
            _ => None,
        }
    }
    walk(listed, &home.to_string_lossy())
}

/// The pauses in force anywhere in `listed` (a login listing) whose cause
/// names `event`.
fn paused_for(listed: &Value, event: &str) -> Vec<PauseState> {
    fn walk(value: &Value, event: &str, found: &mut Vec<PauseState>) {
        match value {
            Value::Object(map) => {
                if map.contains_key("subject")
                    && map.contains_key("version")
                    && map.get("paused").and_then(Value::as_bool) == Some(true)
                    && map.get("cause").is_some_and(|cause| cause.to_string().contains(event))
                    && let Ok(state) = serde_json::from_value::<PauseState>(value.clone())
                {
                    found.push(state);
                    return;
                }
                map.values().for_each(|child| walk(child, event, found));
            }
            Value::Array(items) => items.iter().for_each(|child| walk(child, event, found)),
            _ => {}
        }
    }
    let mut found = Vec::new();
    walk(listed, event, &mut found);
    found
}

/// Waits until `ready` holds, `seconds` at most.
async fn until(seconds: u64, ready: impl Fn() -> bool) -> bool {
    for _ in 0..seconds * 4 {
        if ready() {
            return true;
        }
        pause().await;
    }
    ready()
}

/// A login of the mock model on `on`, kept in its own directory and on for
/// the workbench.
pub(super) async fn login_on(world: &World, base: &Path, on: &str) -> Result<PathBuf> {
    let home = base.join(format!("codex-{on}"));
    std::fs::create_dir_all(&home)?;
    std::fs::copy(base.join("codex/config.toml"), home.join("config.toml"))?;
    let agent: AgentName = "codex".parse()?;
    world.add_agent_login(on.parse()?, agent.clone(), home.clone()).await.context("adding a mock login")?;
    world
        .change_agent_login(on.parse()?, agent, home.clone(), true, true, true, None, Some(true))
        .await
        .context("enabling a mock login")?;
    Ok(home)
}

#[allow(clippy::too_many_lines)]
pub(super) async fn run(base: &Path) -> Result<()> {
    let seal_from = PathBuf::from(
        std::env::var_os("FASTCTX_LAB_SEAL_FROM").context("FASTCTX_LAB_SEAL_FROM names the drill's seal file")?,
    );
    let earlier = std::env::var_os("FASTCTX_DRILL_EARLIER").map(PathBuf::from);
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
    let (owner_device, wo) = device(base, "owner-phone", "owner", listen).await?;
    wo.account(
        None,
        name("owner"),
        AccountChange::OpenAccount { name: name("alice"), password: PASS.into(), visitor: true },
    )
    .await?;
    let (alice_device, wa) = device(base, "alice-phone", "alice", listen).await?;
    let (host, mut host_node) = node(base, "host", "owner", listen).await?;
    let (helper, mut helper_node) = node(base, "helper", "owner", listen).await?;
    let mut old = match &earlier {
        Some(kernel) => Some(node_with(base, "old", "owner", listen, Some(kernel), true).await?),
        None => None,
    };
    let home = login_on(&wo, base, "host").await?;
    // Assisted on the host's login, alice's device reaches the machine: the
    // holder check is what refuses her reading.
    wo.account(
        None,
        name("owner"),
        AccountChange::Assist {
            machine: machine("host"),
            to: name("alice"),
            agent: "codex".parse()?,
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
            shown: Vec::new(),
        },
    )
    .await
    .context("assisting alice on the host")?;
    let helper_home = login_on(&wo, base, "helper").await?;
    let old_home = match old {
        Some(_) => Some(login_on(&wo, base, "old").await?),
        None => None,
    };
    let agent: AgentName = "codex".parse()?;
    let callee = |named: &str, on: &str, home: &PathBuf| Callee {
        name: named.into(),
        use_when: "seal drill".into(),
        login: AgentLogin { machine: machine(on), agent: agent.clone(), home: Some(home.clone()) },
        model: Some("mock-model".into()),
        effort: None,
        screen: false,
        at_once: None,
        preset: None,
    };
    let mut callees = vec![callee("remote", "helper", &helper_home)];
    if let Some(old_home) = &old_home {
        callees.push(callee("earlier", "old", old_home));
    }
    let before = wo.collab_read(None, Some(name("owner"))).await?;
    wo.collab_write(
        None,
        Some(name("owner")),
        Collab {
            version: before.collab.version,
            on: true,
            callers: vec![AgentLogin { machine: machine("host"), agent: agent.clone(), home: Some(home.clone()) }],
            callees,
            prompt: None,
            rules: String::new(),
            shelved: None,
            at_once: None,
        },
    )
    .await?;
    tokio::time::sleep(Duration::from_secs(2)).await;
    let choices = fastctx_types::agents::Choices { home: Some(home.clone()), ..Default::default() };
    let opened = wo
        .open_with(agent.clone(), None, Some("host".parse()?), "SEAL_OPEN".into(), Default::default(), choices)
        .await
        .context("opening the conversation to be sealed")?;
    let sealed = opened.to.resident.to_string();
    anyhow::ensure!(idle_after(&host, &sealed, None).await, "the conversation to be sealed did not settle");
    // Another conversation of the same account on the same login.
    let choices = fastctx_types::agents::Choices { home: Some(home.clone()), ..Default::default() };
    let other = wo
        .open_with(agent.clone(), None, Some("host".parse()?), "SEAL_OTHER_OPEN".into(), Default::default(), choices)
        .await
        .context("opening another conversation on the login")?
        .to
        .resident
        .to_string();
    anyhow::ensure!(idle_after(&host, &other, None).await, "the other conversation did not settle");

    // Its colleague on the helper starts a command there of its own, and it
    // starts one there itself.
    let asked = |label: &str, prompt: String, callee: &str| json!({"call":"ask","resident":sealed,"label":label,"prompt":prompt,"callee":callee,"login":null});
    let mut configured = false;
    for _ in 0..240 {
        let machines =
            ask(&host, json!({"call":"machines","resident":sealed,"login":null,"thread":null,"scratch":false})).await?;
        if machines.to_string().contains("remote") {
            configured = true;
            break;
        }
        pause().await;
    }
    anyhow::ensure!(configured, "the collaboration configuration did not reach its host");
    let reply = ask(
        &host,
        asked("seal colleague", format!("SEAL_COLLEAGUE [[later: on helper <<'J'\n{LONG} # colleague\nJ]]"), "remote"),
    )
    .await?;
    let colleague: Address = serde_json::from_value(reply["colleague"].clone()).context("the colleague's address")?;
    let colleague_id = colleague.resident.to_string();
    anyhow::ensure!(idle_after(&helper, &colleague_id, None).await, "the colleague did not settle");
    let earlier_colleague = match &old {
        Some(_) => {
            let reply = ask(&host, asked("earlier colleague", "SEAL_EARLIER_COLLEAGUE".into(), "earlier")).await?;
            let address: Address =
                serde_json::from_value(reply["colleague"].clone()).context("the earlier colleague's address")?;
            Some(address.resident.to_string())
        }
        None => None,
    };
    let before = last_turn(&host, &sealed);
    wo.talk(sealed.parse()?, Some("host".parse()?), format!("SEAL_JOB [[later: on helper <<'J'\n{LONG} # own\nJ]]"))
        .await?;
    anyhow::ensure!(idle_after(&host, &sealed, before).await, "the conversation's command turn did not settle");
    let running = until(60, || {
        let found = commands(&helper, LONG);
        found.len() >= 2 && found.iter().all(|record| record["end"].is_null())
    })
    .await;
    record(
        "the conversation and its colleague each run a command on the colleague's machine",
        running,
        json!(commands(&helper, LONG)),
    );

    // The other conversation works at a goal.
    let endpoint = std::env::args().nth(3).context("the goal model's endpoint")?;
    goals_on(&wo, &endpoint).await?;
    let opened = match goal_of(&wo, &other).await {
        Ok(view) => {
            change_goal(
                &wo,
                &other,
                "seal-other-goal",
                view.version,
                UserChange::Open { objective: "SEAL_OTHER_GOAL".into(), standing: false },
            )
            .await
        }
        Err(error) => Err(error),
    };
    // The goal opened, by its identity: each step after is of this goal.
    let goal_id = match &opened {
        Ok(Updated::Goal { view }) => view.goal.as_ref().map(|goal| goal.id.clone()),
        _ => None,
    };
    let of_goal = |view: &fastctx_types::goals::View| {
        view.goal.as_ref().filter(|goal| goal_id.as_ref() == Some(&goal.id)).cloned()
    };
    record("the other conversation works at a goal", goal_id.is_some(), json!(format!("{opened:?}")));

    // Sealed as an event would seal it.
    std::fs::write(&seal_from, format!("{sealed}\n"))?;
    let sealed_here = host.join("world/conversations").join(&sealed).join("sealed");
    record("the conversation is sealed in its own records", until(60, || sealed_here.exists()).await, json!(null));
    let stopped_file = helper.join("world/conversations").join(&colleague_id).join("stopped");
    let stopped = until(120, || stopped_file.exists()).await;
    let said = std::fs::read_to_string(&stopped_file).unwrap_or_default();
    record(
        "its colleague on another machine stops for good, its own records naming the sealed one",
        stopped && said.contains(&sealed),
        json!(said),
    );
    let ended = until(120, || {
        let found = commands(&helper, LONG);
        found.len() >= 2
            && found.iter().all(|record| !record["end"].is_null() && record.to_string().contains("was sealed"))
    })
    .await;
    record(
        "the commands it and its colleague ran there are stopped, saying the conversation was sealed",
        ended,
        json!(commands(&helper, LONG)),
    );
    let refused = wo.talk(colleague.resident.clone(), Some("helper".parse()?), "SEAL_AFTER".into()).await;
    record(
        "words to the stopped colleague are refused for good",
        refused.as_ref().is_err_and(|error| error.to_string().contains("sealed")),
        json!(format!("{refused:?}")),
    );

    // A holder of the sealed conversation's machine reads its archive from
    // there, through the hub; one who holds it not cannot.
    let accounts = ask(&host, json!({"call": "accounts"})).await?;
    let hub_id: fastctx_types::access::HubId = accounts["hubs"][0]["hub"]
        .as_str()
        .context("the hub's id")?
        .parse()
        .map_err(|error: String| anyhow::anyhow!(error))?;
    let reading = |by: &str| Call::RiskArchive {
        machine: "host".parse().expect("a machine name"),
        resident: sealed.parse().expect("a resident id"),
        by: HubAccount { hub: hub_id.clone(), account: name(by) },
    };
    let (mut read, mut last) = (None, String::new());
    for _ in 0..240 {
        match wo.call(reading("owner")).await {
            Ok((Reply::RiskArchive(archive), _)) if archive.made_at.is_some() => {
                read = Some(archive);
                break;
            }
            Ok((reply, _)) => last = format!("{reply:?}"),
            Err(error) => last = error.to_string(),
        }
        pause().await;
    }
    record(
        "a holder of its machine reads the sealed conversation's archive, from that machine through the hub",
        read.as_ref()
            .is_some_and(|archive| archive.resident.as_str() == sealed && archive.event == format!("lab-{sealed}")),
        json!({"read": format!("{read:?}"), "last": last}),
    );
    let not_holder = wa.call(reading("alice")).await;
    record(
        "one who holds the machine not, assisted on it, cannot read it",
        not_holder.as_ref().is_err_and(|error| !error.to_string().contains("no hub this device is on")),
        json!(format!("{:?}", not_holder.map(|(reply, _)| reply))),
    );

    // The seal paused its subject on the login: the other conversation's
    // words wait, and go on once the holder lets the pause go, while the
    // sealed conversation stays sealed.
    let event = format!("lab-{sealed}");
    let mut found = Vec::new();
    for _ in 0..240 {
        found = paused_for(&serde_json::to_value(wo.agent_logins(None).await?)?, &event);
        if !found.is_empty() {
            break;
        }
        pause().await;
    }
    record("the seal pauses its subject on its login, as an event does", found.len() == 1, json!(format!("{found:?}")));
    let mut goal_paused = None;
    for _ in 0..240 {
        let view = goal_of(&wo, &other).await?;
        if of_goal(&view).is_some_and(|goal| goal.status == Status::Paused) {
            goal_paused = Some(view);
            break;
        }
        pause().await;
    }
    record(
        "the other conversation's goal pauses with the use of its login, as the pause says and naming no one",
        goal_paused.as_ref().and_then(&of_goal).and_then(|goal| goal.stop).is_some_and(|stop| {
            stop.kind == fastctx_types::goals::StopKind::Assistance
                && stop.reason.contains("login is paused")
                && !stop.reason.contains("owner")
        }),
        json!(format!("{goal_paused:?}")),
    );
    let early = change_goal(
        &wo,
        &other,
        "seal-other-resume-early",
        goal_paused.as_ref().and_then(|view| view.version),
        UserChange::Resume,
    )
    .await;
    record(
        "taken up while the pause holds, the goal is refused, as the pause holds it",
        early.as_ref().is_err_and(|error| error.to_string().contains("login is paused")),
        json!(format!("{early:?}")),
    );
    let other_before = last_turn(&host, &other);
    wo.talk(other.parse()?, Some("host".parse()?), "SEAL_OTHER_WAITS".into()).await?;
    let mut held = true;
    for _ in 0..40 {
        held &= now(&host, &other)["turn"].is_null() && last_turn(&host, &other) == other_before;
        pause().await;
    }
    record(
        "another conversation of the same account on the login takes no turn while the pause holds",
        held,
        json!(now(&host, &other)),
    );
    if let Some(state) = found.first() {
        let let_go = wo
            .call(Call::RiskPause {
                machine: "host".parse()?,
                agent: agent.clone(),
                dir: home.clone(),
                by: HubAccount { hub: hub_id.clone(), account: name("owner") },
                ask: PauseAsk {
                    subject: state.subject.clone(),
                    pause: false,
                    version: Some(state.version),
                    op: "seal-let-go".into(),
                    as_seen: true,
                },
            })
            .await;
        let went_on = let_go.is_ok() && idle_after(&host, &other, other_before).await;
        record(
            "let go by the holder, the other conversation's words go on",
            went_on,
            json!({"let_go": format!("{:?}", let_go.map(|(reply, _)| reply)), "now": now(&host, &other)}),
        );
        let after = goal_of(&wo, &other).await?;
        record(
            "let go, the goal stays paused, for the user to take up",
            of_goal(&after).is_some_and(|goal| goal.status == Status::Paused),
            json!(format!("{after:?}")),
        );
        let resumed = change_goal(&wo, &other, "seal-other-resume", after.version, UserChange::Resume).await;
        let active = of_goal(&goal_of(&wo, &other).await?).is_some_and(|goal| goal.status == Status::Active);
        record(
            "then the user takes it up again",
            matches!(resumed, Ok(Updated::Goal { .. })) && active,
            json!(format!("{resumed:?}")),
        );
        // Cleared, so that its turns run on beside nothing of the rest.
        if let Ok(view) = goal_of(&wo, &other).await {
            let _ = change_goal(&wo, &other, "seal-other-clear", view.version, UserChange::Clear).await;
        }
        let still = wo.talk(sealed.parse()?, Some("host".parse()?), "SEAL_AFTER_LET_GO".into()).await;
        record(
            "the sealed conversation stays sealed once the pause is let go",
            still.as_ref().is_err_and(|error| error.to_string().contains("sealed")) && sealed_here.exists(),
            json!(format!("{still:?}")),
        );
    }

    // The classifier's automatic pausing is Claude's alone: the holder asking
    // to turn it off on this Codex login through the hub is refused, and the
    // login still says it is on; one assisted on the login, who may not work
    // on the machine, is refused at the door.
    let switching = |by: &str, off: bool| Call::RiskAuto {
        machine: "host".parse().expect("a machine name"),
        agent: agent.clone(),
        dir: home.clone(),
        by: HubAccount { hub: hub_id.clone(), account: name(by) },
        off,
    };
    let turned = wo.call(switching("owner", true)).await;
    let listed = auto_off(&serde_json::to_value(wo.agent_logins(None).await?)?, &home);
    record(
        "the holder's asking to turn automatic pausing off on a Codex login is refused, and the login says it is on",
        turned.as_ref().is_err_and(|error| error.to_string().contains("only Claude's safety classifier"))
            && listed == Some(false),
        json!({"turned": format!("{:?}", turned.map(|(reply, _)| reply)), "listed": listed}),
    );
    let not_holder = wa.call(switching("alice", true)).await;
    record(
        "one assisted on the login, who may not work on its machine, is refused at the door",
        not_holder.as_ref().is_err_and(|error| error.to_string().contains("may not work on host")),
        json!(format!("{:?}", not_holder.map(|(reply, _)| reply))),
    );

    // Across a restart of the colleague's machine it stays stopped.
    let _ = helper_node.kill();
    let _ = helper_node.wait();
    helper_node = start(&helper)?;
    anyhow::ensure!(online(&helper).await, "the colleague's machine did not come back");
    tokio::time::sleep(Duration::from_secs(5)).await;
    let refused = wo.talk(colleague.resident.clone(), Some("helper".parse()?), "SEAL_AFTER_RESTART".into()).await;
    record(
        "across a restart of its machine the colleague stays stopped",
        refused.as_ref().is_err_and(|error| error.to_string().contains("sealed")) && stopped_file.exists(),
        json!(format!("{refused:?}")),
    );

    // A machine of the release before is told only that the conversation
    // left, and goes on answering.
    if let (Some((old_root, _)), Some(earlier_colleague)) = (&old, &earlier_colleague) {
        tokio::time::sleep(Duration::from_secs(20)).await;
        let answering = ask(old_root, json!({"call": "nodes"})).await;
        let log = std::fs::read_to_string(old_root.join("world/node.log")).unwrap_or_default();
        record(
            "a machine of the release before goes on answering once told the conversation left",
            answering.is_ok() && !log.contains("panicked at"),
            json!({"colleague": earlier_colleague, "answered": answering.is_ok()}),
        );
    }

    owner_device.disconnect();
    alice_device.disconnect();
    if let Some((_, mut node)) = old.take() {
        let _ = node.kill();
        let _ = node.wait();
    }
    for node in [&mut host_node, &mut helper_node] {
        let _ = node.kill();
        let _ = node.wait();
    }
    let _ = hub.kill();
    let _ = hub.wait();
    let failed = FAILED.load(std::sync::atomic::Ordering::Relaxed);
    anyhow::ensure!(failed == 0, "{failed} checks of the seal failed");
    println!("PASS every check of the seal, {}", PASSED.load(std::sync::atomic::Ordering::Relaxed));
    Ok(())
}
