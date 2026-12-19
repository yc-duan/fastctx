//! Explicit conversation selections and background bandwidth limits on
//! real nodes. Foreground reads should not add history subscriptions while
//! a large authored response is being replicated under a rate limit.
use super::*;
use fastctx_types::accounts::AccountChange;
use fastctx_types::data::{DataCall, DataReply};
use fastctx_types::storage::{Answer, Request};
use fastctx_types::timeline_pages::{TimelineAsk, TimelineFrom};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

const ORIGIN: &str = "pace-origin";
/// The limit set, in bytes a second.
const RATE: u64 = 400_000;
/// What the hub counts background sync under (`crate::egress::relayed`).
const BACKGROUND: &str = "data/relay/background";
/// What passes in a window beyond the limit's share of it, by how the pace
/// and the counting work, in bytes: a second's worth after a pause, one run
/// of an object's bytes passed whole (`asset_lines::RUN_BYTES`), and the
/// hub counting what a transfer passed every 256 KiB, for each follower.
const BEYOND: f64 = RATE as f64 + (1 << 20) as f64 + 2.0 * (256 << 10) as f64;
/// The window the limit is held to, in seconds.
const WINDOW: usize = 30;

/// What the hub passed of background sync so far, in bytes.
async fn background(base: &Path) -> Result<u64> {
    Ok(super::traffic::hub_kinds(base).await?.get(BACKGROUND).map_or(0, |counts| counts[0]))
}

/// The account's copies as a machine reports them.
async fn copies(root: &Path, label: &str) -> Result<Value> {
    let reply = ask(root, json!({"call": "machine_copies", "machine": label, "ask": {"do": "report"}})).await?;
    let mut found = None;
    walk(&reply, &mut |value| {
        if found.is_none() && value.get("account").and_then(Value::as_str) == Some("owner") && value.get("on").is_some()
        {
            found = Some(value.clone());
        }
    });
    found.with_context(|| format!("{label} reported no copies of the owner: {reply}"))
}

fn walk(value: &Value, each: &mut impl FnMut(&Value)) {
    each(value);
    match value {
        Value::Array(items) => items.iter().for_each(|item| walk(item, each)),
        Value::Object(fields) => fields.values().for_each(|field| walk(field, each)),
        _ => {}
    }
}

/// Waits until the machine reports the owner's copies as `on` from
/// `source`, for a minute at most; what it reported last.
async fn reported(root: &Path, label: &str, on: bool, source: &str) -> Result<Value> {
    let mut last = Value::Null;
    for _ in 0..120 {
        last = copies(root, label).await?;
        if last["on"].as_bool() == Some(on) && last["source"].as_str() == Some(source) {
            break;
        }
        pause().await;
    }
    Ok(last)
}

async fn set_copies(root: &Path, label: &str, hub: &str, on: bool, auto: bool) -> Result<()> {
    let set = json!({"do": "set", "hub": hub, "account": "owner", "on": on, "auto": auto});
    ask(root, json!({"call": "machine_copies", "machine": label, "ask": set})).await.map(drop)
}

/// What a transfer of background sync came to: the bytes it passed, and the
/// most it passed in any `WINDOW` seconds.
struct Moved {
    bytes: u64,
    most: u64,
    seconds: u64,
}

/// Reads what the hub passed of background sync every second from `from`
/// until nothing more passed for forty seconds, or five minutes went.
async fn moved(base: &Path, from: u64) -> Result<Moved> {
    let mut samples = vec![from];
    let mut still = 0;
    while still < 40 && samples.len() < 300 {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let now = background(base).await?;
        still = if now == *samples.last().unwrap_or(&from) { still + 1 } else { 0 };
        samples.push(now);
    }
    let most = samples.windows(WINDOW + 1).map(|window| window[WINDOW] - window[0]).max().unwrap_or(0);
    Ok(Moved { bytes: samples.last().copied().unwrap_or(from) - from, most, seconds: samples.len() as u64 })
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
    let (_device, world) = device(base, "pace-phone", "owner", listen).await?;
    let (_reading_device, reader) = device(base, "pace-reader", "owner", listen).await?;
    let (origin, origin_node) = node(base, ORIGIN, "owner", listen).await?;
    let home = base.join("codex");
    let agent: AgentName = "codex".parse()?;
    registration::add_login(&world, ORIGIN, &agent, &home).await?;
    world
        .change_agent_login(ORIGIN.parse()?, agent.clone(), home.clone(), true, true, true, None, Some(true))
        .await
        .context("enabling the mock login")?;
    let (first, first_node) = node(base, "pace-follower-0", "owner", listen).await?;
    let (second, second_node) = node(base, "pace-follower-1", "owner", listen).await?;
    let accounts = ask(&origin, json!({"call": "accounts"})).await?;
    let hub_id = accounts["hubs"][0]["hub"].as_str().context("the hub's id")?.to_string();

    let choices = fastctx_types::agents::Choices { home: Some(home.clone()), ..Default::default() };
    let mut conversations = Vec::new();
    for index in 0..3 {
        let said = world
            .open_with(
                agent.clone(),
                None,
                Some(ORIGIN.parse()?),
                format!("PACE_CONVERSATION_{index}"),
                Default::default(),
                choices.clone(),
            )
            .await
            .with_context(|| format!("opening conversation {index}"))?;
        conversations.push(said.to.resident);
    }
    for resident in &conversations {
        anyhow::ensure!(idle_after(&origin, resident.as_str(), None).await, "{resident} did not settle");
    }

    // Compatibility with earlier frontends that announced focus.
    let fresh = reported(&first, "pace-follower-0", false, "used").await?;
    record(
        "a new computer reads history on demand",
        fresh["on"].as_bool() == Some(false) && fresh["source"].as_str() == Some("used"),
        fresh.clone(),
    );
    let opened = fresh["opened"].as_i64().context("when the account was opened")?;
    let terminal = World::new(WorldDir::under(&first), Peer::Command { resident: None, session: None });
    terminal
        .data(DataCall::AppOpened { hub: hub_id.clone(), account: "owner".into(), opened })
        .await
        .context("telling the follower the application came to the front")?;
    let front = reported(&first, "pace-follower-0", false, "used").await?;
    record(
        "opening the app does not subscribe the computer to all history",
        front["on"].as_bool() == Some(false),
        front,
    );
    set_copies(&first, "pace-follower-0", &hub_id, true, false).await?;
    let pinned = reported(&first, "pace-follower-0", true, "owner").await?;
    record("an explicit selection from an older client still works", pinned["on"].as_bool() == Some(true), pinned);
    set_copies(&first, "pace-follower-0", &hub_id, true, true).await?;
    let again = reported(&first, "pace-follower-0", false, "used").await?;
    record("reset restores on-demand history", again["on"].as_bool() == Some(false), again);

    let mut waiting = Value::Null;
    for _ in 0..240 {
        waiting = copies(&second, "pace-follower-1").await?;
        if waiting["paused_scopes"].as_u64().unwrap_or(0) >= conversations.len() as u64 {
            break;
        }
        pause().await;
    }
    let held = waiting["paused_scopes"].as_u64().unwrap_or(0);
    record(
        "the lower tier holds the conversations without taking them in",
        held >= conversations.len() as u64,
        waiting.clone(),
    );
    let second_terminal = World::new(WorldDir::under(&second), Peer::Command { resident: None, session: None });
    second_terminal
        .timeline(
            Some(ORIGIN.parse()?),
            TimelineAsk::Page {
                resident: conversations[0].clone(),
                from: TimelineFrom::Latest,
                max_events: 20,
                max_bytes: 65_536,
            },
        )
        .await
        .context("reading a conversation on the second follower")?;
    let after = copies(&second, "pace-follower-1").await?;
    record(
        "a foreground read leaves the history selection alone",
        after["paused_scopes"].as_u64() == Some(held),
        after,
    );

    let request = |request| DataCall::Storage { hub: None, account: None, request: Box::new(request) };
    let DataReply::Storage { answer } = world.data(request(Request::Settings)).await? else {
        anyhow::bail!("no storage settings")
    };
    let Answer::Settings { view } = *answer else { anyhow::bail!("expected the device list") };
    let id = |label: &str| {
        view.devices.iter().find(|d| d.name == machine(label)).map(|d| d.id.clone()).context("a listed computer")
    };
    let mut policy = view.policy;
    policy.archive = Some(id("pace-follower-0")?);
    let key = fastctx_types::storage::history_key(&format!("c/{hub_id}/{ORIGIN}/{}", conversations[0]));
    policy.pinned.entry(id("pace-follower-1")?).or_default().insert(key);
    world.data(request(Request::Save { policy, expected: view.version })).await?;
    let all = reported(&first, "pace-follower-0", true, "owner").await?;
    record("the history computer follows every conversation", all["on"].as_bool() == Some(true), all);
    let mut followed = Value::Null;
    for _ in 0..240 {
        followed = copies(&second, "pace-follower-1").await?;
        if followed["paused_scopes"].as_u64() == Some(held.saturating_sub(1)) {
            break;
        }
        pause().await;
    }
    record(
        "only the selected conversation is followed on the other computer",
        held > 0 && followed["paused_scopes"].as_u64() == Some(held.saturating_sub(1)),
        json!({"before":waiting,"after":followed}),
    );

    // Long authored messages exercise the actual background stream.
    let talked = conversations[0].clone();
    let turn = |tag: &'static str| {
        let (world, talked, origin) = (&world, talked.clone(), origin.clone());
        async move {
            let was = last_turn(&origin, talked.as_str());
            world.talk(talked.clone(), Some(ORIGIN.parse()?), format!("{tag} [[history: {tag}]]")).await?;
            anyhow::ensure!(idle_after(&origin, talked.as_str(), was).await, "the turn {tag} did not end");
            anyhow::Ok(())
        }
    };
    let from = background(base).await?;
    turn("PACE_FREE").await?;
    let free = moved(base, from).await?;
    world
        .account(None, name("owner"), AccountChange::BackgroundRate { rate: Some(RATE) })
        .await
        .context("setting the hub's pace")?;
    let mut set = Value::Null;
    for _ in 0..100 {
        set = ask(&origin, json!({"call": "accounts"})).await?["hubs"][0].clone();
        if set["background_rate"].as_u64() == Some(RATE) {
            break;
        }
        pause().await;
    }
    record(
        "the limit set is what the hub's machines are told",
        set["paces"].as_bool() == Some(true) && set["background_rate"].as_u64() == Some(RATE),
        json!({"paces": set["paces"], "background_rate": set["background_rate"]}),
    );
    // A page another device reads while the paced turn passes.
    let reading = Arc::new(AtomicBool::new(true));
    let page = TimelineAsk::Page {
        resident: conversations[1].clone(),
        from: TimelineFrom::Latest,
        max_events: 50,
        max_bytes: 262_144,
    };
    let reads = {
        let reading = reading.clone();
        tokio::spawn(async move {
            let mut took = Vec::new();
            while reading.load(Ordering::Relaxed) {
                let began = std::time::Instant::now();
                let answered = reader.timeline(Some(ORIGIN.parse().expect("a machine's name")), page.clone()).await;
                took.push((began.elapsed().as_secs_f64(), answered.is_ok()));
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
            took
        })
    };
    let from = background(base).await?;
    turn("PACE_LIMITED").await?;
    let limited = moved(base, from).await?;
    reading.store(false, Ordering::Relaxed);
    let took = reads.await?;
    let slowest = took.iter().map(|(seconds, _)| *seconds).fold(0.0, f64::max);
    let failed = took.iter().filter(|(_, ok)| !ok).count();
    let held_to = RATE as f64 * WINDOW as f64 + BEYOND;
    let measured = json!({
        "free": {"bytes": free.bytes, "most_in_window": free.most, "seconds": free.seconds},
        "limited": {"bytes": limited.bytes, "most_in_window": limited.most, "seconds": limited.seconds},
        "rate": RATE,
        "window_seconds": WINDOW,
        "held_to": held_to,
    });
    record(
        "each long reply passes megabytes of background sync through the hub",
        free.bytes >= 2_000_000 && limited.bytes >= 2_000_000,
        measured.clone(),
    );
    record(
        "without a limit, background sync passes faster than the limit",
        free.most as f64 > held_to,
        measured.clone(),
    );
    record(
        "with a limit, background sync keeps to it over every thirty seconds",
        limited.most as f64 <= held_to,
        measured.clone(),
    );
    record(
        "a page read meanwhile is answered as quickly as ever",
        !took.is_empty() && failed == 0 && slowest < 3.0,
        json!({"reads": took.len(), "failed": failed, "slowest_seconds": slowest}),
    );
    world
        .account(None, name("owner"), AccountChange::BackgroundRate { rate: None })
        .await
        .context("letting the hub's pace go")?;
    let mut gone = Value::Null;
    for _ in 0..100 {
        gone = ask(&origin, json!({"call": "accounts"})).await?["hubs"][0].clone();
        if gone.get("background_rate").is_none_or(Value::is_null) {
            break;
        }
        pause().await;
    }
    record(
        "the limit let go is gone from what the machines are told",
        gone.get("background_rate").is_none_or(Value::is_null),
        json!({"background_rate": gone.get("background_rate")}),
    );
    std::fs::write(base.join("pace.json"), serde_json::to_vec_pretty(&measured)?)?;
    for mut child in [origin_node, first_node, second_node] {
        let _ = child.kill();
        let _ = child.wait();
    }
    let _ = hub.kill();
    let _ = hub.wait();
    anyhow::ensure!(FAILED.load(Ordering::Relaxed) == 0, "a check failed");
    Ok(())
}
