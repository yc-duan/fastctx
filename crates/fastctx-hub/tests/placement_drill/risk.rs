//! A holder of a machine pauses an account's use of one of its agents'
//! logins and lets it go (`agent-pause-risk-control`), on real nodes with a
//! mock model: the paused account's words wait and its conversation starts
//! no turn, while the owner's goes on; a turn of it under way is stopped;
//! the pause holds across a restart of the node; one that does not hold the
//! machine cannot let it go; asked again, an asking is done once; a letting
//! go that names another version is refused; let go, what waited goes on;
//! paused anew, its version counts up.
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
    let home = base.join("codex");
    let agent: AgentName = "codex".parse()?;
    wo.add_agent_login("host".parse()?, agent.clone(), home.clone()).await.context("adding the mock login")?;
    wo.change_agent_login("host".parse()?, agent.clone(), home.clone(), true, true, true, None, Some(true))
        .await
        .context("enabling the mock login")?;
    wo.account(
        None,
        name("owner"),
        AccountChange::Assist {
            machine: machine("host"),
            to: name("alice"),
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
            shown: Vec::new(),
        },
    )
    .await
    .context("assisting alice")?;
    tokio::time::sleep(Duration::from_secs(2)).await;
    let choices = fastctx_types::agents::Choices { home: Some(home.clone()), ..Default::default() };
    let owners = wo
        .open_with(
            agent.clone(),
            None,
            Some("host".parse()?),
            "PAUSE_OWNER_OPEN".into(),
            Default::default(),
            choices.clone(),
        )
        .await
        .context("opening the owner's conversation")?
        .to
        .resident
        .to_string();
    let alices = wa
        .open_with(
            agent.clone(),
            None,
            Some("host".parse()?),
            "PAUSE_ALICE_OPEN".into(),
            Default::default(),
            choices.clone(),
        )
        .await
        .context("opening alice's conversation")?
        .to
        .resident
        .to_string();
    anyhow::ensure!(
        idle_after(&host, &owners, None).await && idle_after(&host, &alices, None).await,
        "the two conversations did not settle"
    );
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
        ask: PauseAsk { subject: alice.clone(), pause, version, op: op.into() },
    };
    let pauses = |reply: (Reply, MachineName)| match reply.0 {
        Reply::RiskPauses { pauses } => Ok(pauses),
        other => Err(anyhow::anyhow!("answered {other:?}")),
    };

    // A turn of alice's under way, a long command in it, is stopped as her
    // use is paused; the pause is let go again for what follows.
    let long_before = last_turn(&host, &alices);
    wa.talk(alices.parse()?, Some("host".parse()?), "PAUSE_LONG_TURN [[run: on host <<'LONG'\nsleep 45\nLONG]]".into())
        .await?;
    anyhow::ensure!(working(&host, &alices).await, "alice's long turn did not start");
    tokio::time::sleep(Duration::from_secs(2)).await;
    let asked_at = std::time::Instant::now();
    let paused = pauses(wo.call(asking(&as_owner, true, None, "pause-running")).await?)?;
    let version = of(&paused, "alice").map_or(0, |state| state.version);
    let stopped = idle_after(&host, &alices, long_before).await;
    record(
        "a turn of the paused account under way is stopped",
        stopped && asked_at.elapsed() < Duration::from_secs(30),
        json!({"seconds": asked_at.elapsed().as_secs_f64(), "now": now(&host, &alices)}),
    );
    pauses(wo.call(asking(&as_owner, false, Some(version), "let-go-running")).await?)?;
    tokio::time::sleep(Duration::from_secs(3)).await;

    // Paused by the machine's owner, and the same asking again is done once.
    let paused = pauses(wo.call(asking(&as_owner, true, None, "pause-1")).await?)?;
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

    // Alice's words wait; the owner's conversation goes on.
    let (alice_before, owner_before) = (last_turn(&host, &alices), last_turn(&host, &owners));
    let held = wa.talk(alices.parse()?, Some("host".parse()?), "PAUSE_HELD_WORDS".into()).await;
    wo.talk(owners.parse()?, Some("host".parse()?), "PAUSE_OWNER_GOES_ON".into()).await?;
    record(
        "the owner's conversation goes on while alice's use is paused",
        idle_after(&host, &owners, owner_before).await,
        json!(null),
    );
    tokio::time::sleep(Duration::from_secs(10)).await;
    record(
        "the paused account's words wait and its conversation starts no turn",
        held.is_ok() && last_turn(&host, &alices) == alice_before && now(&host, &alices)["activity"] == "idle",
        json!({"said": format!("{held:?}").chars().take(300).collect::<String>(), "now": now(&host, &alices)}),
    );

    // Neither one that does not hold the machine, nor a letting go of
    // another version, lets it go.
    let as_alice = HubAccount { hub: hub_id.clone(), account: name("alice") };
    let refused = wa.call(asking(&as_alice, false, Some(version + 1), "let-go-by-alice")).await;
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

    // Across a restart of the node, the pause holds.
    host_node.kill()?;
    host_node.wait()?;
    host_node = start(&host)?;
    anyhow::ensure!(online(&host).await, "the node did not start again");
    tokio::time::sleep(Duration::from_secs(10)).await;
    record(
        "the pause holds across a restart of the node",
        last_turn(&host, &alices) == alice_before && host.join("world/risk-view.json").exists(),
        json!({"now": now(&host, &alices)}),
    );

    // Let go: what waited goes on. Paused anew, its version counts up.
    let let_go = pauses(wo.call(asking(&as_owner, false, Some(version + 1), "let-go-1")).await?)?;
    record(
        "let go, the pause stands let go",
        of(&let_go, "alice").is_some_and(|state| !state.paused && state.version == version + 1),
        json!(format!("{:?}", of(&let_go, "alice"))),
    );
    record(
        "let go, the words that waited go on",
        idle_after(&host, &alices, alice_before).await,
        json!({"now": now(&host, &alices)}),
    );
    let anew = pauses(wo.call(asking(&as_owner, true, None, "pause-2")).await?)?;
    record(
        "paused anew, its version counts up",
        of(&anew, "alice").is_some_and(|state| state.paused && state.version == version + 2),
        json!(format!("{:?}", of(&anew, "alice"))),
    );
    let _ = wo.call(asking(&as_owner, false, Some(version + 2), "let-go-2")).await?;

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
