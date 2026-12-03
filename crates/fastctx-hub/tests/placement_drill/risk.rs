//! A holder of a machine pauses an account's use of one of its agents'
//! logins and lets it go (`agent-pause-risk-control`), on real nodes with the
//! official Codex and a mock model: the paused account's words wait and its
//! conversation starts no turn, while the owner's goes on and the same
//! account's on another login too; a turn of it under way is stopped; the
//! pause holds across a restart of the node, its sidecar there or gone; one
//! that does not hold the machine cannot let it go; asked again, an asking is
//! done once; paused again while paused, its version counts up and a letting
//! go of the one before is refused; let go, what waited goes on. What the
//! model was asked is the word on all of it: the drill writes
//! `risk-expectations.json`, when the account was paused and what it said
//! meanwhile, and `placement.py --risk` holds the mock model's requests
//! against it.
use super::*;
use fastctx_types::access::HubAccount;
use fastctx_types::risk::{PauseAsk, PauseState, Subject};
use fastctx_types::{Call, Reply};

/// How a subject's use stands, of those a pausing or letting go answered.
fn of<'a>(pauses: &'a [PauseState], account: &str) -> Option<&'a PauseState> {
    pauses
        .iter()
        .find(|state| matches!(&state.subject, Subject::Account { account: named, .. } if named.as_str() == account))
}

/// Seconds since the epoch, as the mock model stamps what it is asked.
fn wall() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |since| since.as_secs_f64())
}

/// How long after a pausing is answered a request already on its way may
/// still reach the model.
const ON_ITS_WAY: f64 = 5.0;

/// Whether the node's sidecar holds `account`'s use paused.
fn sidecar_pauses(host: &Path, account: &str) -> bool {
    let read = std::fs::read(host.join("world/risk-view.json")).ok();
    let view: Value = read.and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or(Value::Null);
    view["pauses"].as_object().is_some_and(|pauses| {
        pauses.values().any(|pause| pause["state"]["paused"] == true && pause["state"]["subject"]["account"] == account)
    })
}

#[allow(clippy::too_many_lines)]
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
    let (owner_device, wo) = device(base, "owner-phone", "owner", listen).await?;
    wo.account(
        None,
        name("owner"),
        AccountChange::OpenAccount { name: name("alice"), password: PASS.into(), visitor: true },
    )
    .await?;
    let (alice_device, wa) = device(base, "alice-phone", "alice", listen).await?;
    let (host, mut host_node) = node(base, "host", "owner", listen).await?;
    // Two logins of the mock model: alice is assisted in both, and paused in
    // the first alone.
    let home = base.join("codex");
    let other = base.join("codex-other");
    std::fs::create_dir_all(&other)?;
    std::fs::copy(home.join("config.toml"), other.join("config.toml"))?;
    let agent: AgentName = "codex".parse()?;
    for login in [&home, &other] {
        wo.add_agent_login("host".parse()?, agent.clone(), login.clone()).await.context("adding a mock login")?;
        wo.change_agent_login("host".parse()?, agent.clone(), login.clone(), true, true, true, None, Some(true))
            .await
            .context("enabling a mock login")?;
        wo.account(
            None,
            name("owner"),
            AccountChange::Assist {
                machine: machine("host"),
                to: name("alice"),
                agent: agent.clone(),
                home: Some(login.clone()),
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
        .context("assisting alice")?;
    }
    tokio::time::sleep(Duration::from_secs(2)).await;
    let opened = |world: &World, login: &PathBuf, first: &'static str| {
        let (world, choices) =
            (world.clone(), fastctx_types::agents::Choices { home: Some(login.clone()), ..Default::default() });
        let agent = agent.clone();
        async move {
            let said = world
                .open_with(agent, None, Some("host".parse()?), first.into(), Default::default(), choices)
                .await
                .with_context(|| format!("opening the conversation of {first}"))?;
            Ok::<_, anyhow::Error>(said.to.resident.to_string())
        }
    };
    let owners = opened(&wo, &home, "PAUSE_OWNER_OPEN").await?;
    let alices = opened(&wa, &home, "PAUSE_ALICE_OPEN").await?;
    let alices_other = opened(&wa, &other, "PAUSE_ALICE_OTHER_OPEN").await?;
    for resident in [&owners, &alices, &alices_other] {
        anyhow::ensure!(idle_after(&host, resident, None).await, "{resident} did not settle");
    }
    let accounts = ask(&host, json!({"call": "accounts"})).await?;
    let hub_id: fastctx_types::access::HubId = accounts["hubs"][0]["hub"]
        .as_str()
        .context("the hub's id")?
        .parse()
        .map_err(|error: String| anyhow::anyhow!(error))?;
    let as_owner = HubAccount { hub: hub_id.clone(), account: name("owner") };
    let alice = Subject::Account { hub: hub_id.clone(), account: name("alice"), opened: None };
    let asking = |by: &HubAccount, pause: bool, version: Option<u64>, op: &str| Call::RiskPause {
        machine: "host".parse().expect("a machine name"),
        agent: agent.clone(),
        dir: home.clone(),
        by: by.clone(),
        ask: PauseAsk { subject: alice.clone(), pause, version, op: op.into(), as_seen: false },
    };
    let pauses = |reply: (Reply, MachineName)| match reply.0 {
        Reply::RiskPauses { pauses } => Ok(pauses),
        other => Err(anyhow::anyhow!("answered {other:?}")),
    };
    // When alice's use of the first login was paused, by the model's clock.
    let mut windows: Vec<(f64, f64)> = Vec::new();

    // A turn of alice's under way, a long command in it, is stopped as her
    // use is paused; the pause is let go again for what follows.
    let long_before = last_turn(&host, &alices);
    wa.talk(alices.parse()?, Some("host".parse()?), "PAUSE_LONG_TURN [[run: on host <<'LONG'\nsleep 45\nLONG]]".into())
        .await?;
    anyhow::ensure!(working(&host, &alices).await, "alice's long turn did not start");
    tokio::time::sleep(Duration::from_secs(2)).await;
    let asked_at = std::time::Instant::now();
    let paused = pauses(wo.call(asking(&as_owner, true, None, "pause-running")).await?)?;
    let paused_at = wall();
    let version = of(&paused, "alice").map_or(0, |state| state.version);
    let stopped = idle_after(&host, &alices, long_before).await;
    record(
        "a turn of the paused account under way is stopped",
        stopped && asked_at.elapsed() < Duration::from_secs(30),
        json!({"seconds": asked_at.elapsed().as_secs_f64(), "now": now(&host, &alices)}),
    );
    // Held a while stopped: the turn asks the model nothing more meanwhile.
    tokio::time::sleep(Duration::from_secs(10)).await;
    windows.push((paused_at + ON_ITS_WAY, wall()));
    pauses(wo.call(asking(&as_owner, false, Some(version), "let-go-running")).await?)?;
    tokio::time::sleep(Duration::from_secs(3)).await;

    // Paused by the machine's owner; the same asking again is done once;
    // paused again by another asking, its version counts up, and a letting
    // go of the version before is refused.
    let paused = pauses(wo.call(asking(&as_owner, true, None, "pause-1")).await?)?;
    let paused_at = wall();
    let first = of(&paused, "alice").cloned();
    record(
        "a holder of the machine pauses an account's use of one of its logins",
        first.as_ref().is_some_and(|state| state.paused && state.version == version + 1),
        json!(format!("{first:?}")),
    );
    let again = pauses(wo.call(asking(&as_owner, true, None, "pause-1")).await?)?;
    record(
        "the same asking again is done once",
        of(&again, "alice") == first.as_ref(),
        json!(format!("{:?}", of(&again, "alice"))),
    );
    let anew = pauses(wo.call(asking(&as_owner, true, None, "pause-1b")).await?)?;
    record(
        "paused again while paused, its version counts up",
        of(&anew, "alice").is_some_and(|state| state.paused && state.version == version + 2),
        json!(format!("{:?}", of(&anew, "alice"))),
    );
    let stale = wo.call(asking(&as_owner, false, Some(version + 1), "let-go-stale")).await;
    record(
        "a letting go of the version paused before is refused",
        stale.is_err(),
        json!(format!("{stale:?}").chars().take(300).collect::<String>()),
    );

    // Alice's words wait; the owner's conversation goes on, and so does
    // alice's on the other login.
    let (alice_before, owner_before, other_before) =
        (last_turn(&host, &alices), last_turn(&host, &owners), last_turn(&host, &alices_other));
    let goes_on_from = wall();
    let held = wa.talk(alices.parse()?, Some("host".parse()?), "PAUSE_HELD_WORDS".into()).await;
    wo.talk(owners.parse()?, Some("host".parse()?), "PAUSE_OWNER_GOES_ON".into()).await?;
    wa.talk(alices_other.parse()?, Some("host".parse()?), "PAUSE_OTHER_LOGIN_GOES_ON".into()).await?;
    record(
        "the owner's conversation goes on while alice's use is paused",
        idle_after(&host, &owners, owner_before).await,
        json!(null),
    );
    record(
        "alice's conversation on another login goes on while her use of the first is paused",
        idle_after(&host, &alices_other, other_before).await,
        json!({"now": now(&host, &alices_other)}),
    );
    let goes_on_until = wall();
    tokio::time::sleep(Duration::from_secs(10)).await;
    record(
        "the paused account's words wait and its conversation starts no turn",
        held.is_ok() && last_turn(&host, &alices) == alice_before && now(&host, &alices)["activity"] == "idle",
        json!({"said": format!("{held:?}").chars().take(300).collect::<String>(), "now": now(&host, &alices)}),
    );

    // Neither one that does not hold the machine, nor a letting go of
    // another version, lets it go.
    let as_alice = HubAccount { hub: hub_id.clone(), account: name("alice") };
    let refused = wa.call(asking(&as_alice, false, Some(version + 2), "let-go-by-alice")).await;
    record(
        "an account that does not hold the machine cannot let the pause go",
        refused.is_err(),
        json!(format!("{refused:?}").chars().take(300).collect::<String>()),
    );
    let wrong = wo.call(asking(&as_owner, false, Some(7), "let-go-wrong")).await;
    record(
        "a letting go that names another version is refused",
        wrong.is_err(),
        json!(format!("{wrong:?}").chars().take(300).collect::<String>()),
    );

    // Across a restart of the node, the pause holds; and across one with
    // its sidecar gone, as the ledger keeps it, which writes it there again.
    host_node.kill()?;
    host_node.wait()?;
    host_node = start(&host)?;
    anyhow::ensure!(online(&host).await, "the node did not start again");
    tokio::time::sleep(Duration::from_secs(10)).await;
    record(
        "the pause holds across a restart of the node",
        last_turn(&host, &alices) == alice_before && sidecar_pauses(&host, "alice"),
        json!({"now": now(&host, &alices)}),
    );
    host_node.kill()?;
    host_node.wait()?;
    std::fs::remove_file(host.join("world/risk-view.json"))?;
    host_node = start(&host)?;
    anyhow::ensure!(online(&host).await, "the node did not start again");
    tokio::time::sleep(Duration::from_secs(10)).await;
    record(
        "the pause holds across a restart with its sidecar gone, and the sidecar holds it again",
        last_turn(&host, &alices) == alice_before && sidecar_pauses(&host, "alice"),
        json!({"now": now(&host, &alices)}),
    );

    // Let go: what waited goes on. Paused anew, its version counts up.
    let let_go_at = wall();
    windows.push((paused_at + ON_ITS_WAY, let_go_at));
    let let_go = pauses(wo.call(asking(&as_owner, false, Some(version + 2), "let-go-1")).await?)?;
    record(
        "let go, the pause stands let go",
        of(&let_go, "alice").is_some_and(|state| !state.paused && state.version == version + 2),
        json!(format!("{:?}", of(&let_go, "alice"))),
    );
    let went_on = idle_after(&host, &alices, alice_before).await;
    record("let go, the words that waited go on", went_on, json!({"now": now(&host, &alices)}));
    let anew = pauses(wo.call(asking(&as_owner, true, None, "pause-2")).await?)?;
    let paused_at = wall();
    record(
        "paused anew, its version counts up",
        of(&anew, "alice").is_some_and(|state| state.paused && state.version == version + 3),
        json!(format!("{:?}", of(&anew, "alice"))),
    );
    tokio::time::sleep(Duration::from_secs(ON_ITS_WAY as u64 + 2)).await;
    windows.push((paused_at + ON_ITS_WAY, wall()));
    let _ = wo.call(asking(&as_owner, false, Some(version + 3), "let-go-2")).await?;

    // What the model was asked is held against these by `placement.py`.
    let expectations = json!({
        "paused": {"marker": "PAUSE_ALICE_OPEN", "windows": windows},
        "held": [{"marker": "PAUSE_HELD_WORDS", "after": let_go_at}],
        "going": [
            {"marker": "PAUSE_OWNER_GOES_ON", "within": [goes_on_from, goes_on_until]},
            {"marker": "PAUSE_OTHER_LOGIN_GOES_ON", "within": [goes_on_from, goes_on_until]},
        ],
    });
    std::fs::write(base.join("risk-expectations.json"), serde_json::to_vec_pretty(&expectations)?)?;

    owner_device.disconnect();
    alice_device.disconnect();
    let _ = host_node.kill();
    let _ = host_node.wait();
    let _ = hub.kill();
    let _ = hub.wait();
    let failed = FAILED.load(std::sync::atomic::Ordering::Relaxed);
    anyhow::ensure!(failed == 0, "{failed} checks of the pause failed");
    println!("PASS every check of the pause, {}", PASSED.load(std::sync::atomic::Ordering::Relaxed));
    Ok(())
}
