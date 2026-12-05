//! The two tiers of conversation copies and the hub's pace of background
//! sync (`design-3`, 4.3), on real nodes of one account.
//!
//! Tiers: a machine the application never came to the front on takes in
//! only the conversations read on it; once it comes to the front, every one;
//! its owner pins either and lets the fact decide again; a conversation read
//! on a machine of the lower tier is taken in and followed from then on.
//!
//! Pace: two followers take in the same turn of pictures from the origin
//! through the hub, once without a limit and once with one the super
//! administrator set. What the hub passed of background sync, read every
//! second from its own counts, keeps to the limit over every ten seconds;
//! a page another device reads meanwhile is answered as quickly as ever.
use super::*;
use fastctx_types::accounts::AccountChange;
use fastctx_types::data::DataCall;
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

/// A turn whose command makes three pictures of noise, each too big to pass
/// unscaled, and looks at them: each comes to the model, and into the
/// conversation, as a picture of a few megabytes.
fn pictures(tag: &str) -> String {
    format!(
        "{tag} [[run: on {ORIGIN} <<'PICTURES'\npython3 - \"$FASTCTX_SCRATCH\" <<'PY'\nimport os, struct, sys, zlib\ndef chunk(kind, data):\n    return struct.pack('>I', len(data)) + kind + data + struct.pack('>I', zlib.crc32(kind + data) & 0xffffffff)\nfor index in range(3):\n    width, height = 1800, 1000\n    raw = b''.join(b'\\0' + os.urandom(width * 3) for _ in range(height))\n    with open(f'{{sys.argv[1]}}/{tag}-{{index}}.png', 'wb') as out:\n        out.write(b'\\x89PNG\\r\\n\\x1a\\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', width, height, 8, 2, 0, 0, 0)) + chunk(b'IDAT', zlib.compress(raw, 1)) + chunk(b'IEND', b''))\nPY\nfastctx view \"$FASTCTX_SCRATCH/{tag}-0.png\" \"$FASTCTX_SCRATCH/{tag}-1.png\" \"$FASTCTX_SCRATCH/{tag}-2.png\"\nPICTURES]]"
    )
}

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
    world.add_agent_login(ORIGIN.parse()?, agent.clone(), home.clone()).await.context("adding the mock login")?;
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

    // The tiers.
    let fresh = reported(&first, "pace-follower-0", false, "used").await?;
    record(
        "a machine the application never came to the front on takes in only what is read on it",
        fresh["on"].as_bool() == Some(false) && fresh["source"].as_str() == Some("used"),
        fresh.clone(),
    );
    let opened = fresh["opened"].as_i64().context("when the account was opened")?;
    let terminal = World::new(WorldDir::under(&first), Peer::Command { resident: None, session: None });
    terminal
        .data(DataCall::AppOpened { hub: hub_id.clone(), account: "owner".into(), opened })
        .await
        .context("telling the follower the application came to the front")?;
    let front = reported(&first, "pace-follower-0", true, "app").await?;
    record(
        "once the application comes to the front, every copy is taken in",
        front["on"].as_bool() == Some(true) && front["source"].as_str() == Some("app"),
        front,
    );
    set_copies(&first, "pace-follower-0", &hub_id, false, false).await?;
    let pinned = reported(&first, "pace-follower-0", false, "owner").await?;
    record(
        "the owner pins the lower tier over the fact",
        pinned["on"].as_bool() == Some(false) && pinned["source"].as_str() == Some("owner"),
        pinned,
    );
    set_copies(&first, "pace-follower-0", &hub_id, true, true).await?;
    let again = reported(&first, "pace-follower-0", true, "app").await?;
    record(
        "let go, the pin gives way to the fact again",
        again["on"].as_bool() == Some(true) && again["source"].as_str() == Some("app"),
        again,
    );
    // The second follower stays on the lower tier: what it holds of the
    // conversations stops, until one is read on it.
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
    let mut followed = Value::Null;
    for _ in 0..240 {
        followed = copies(&second, "pace-follower-1").await?;
        if followed["paused_scopes"].as_u64().unwrap_or(u64::MAX) < held {
            break;
        }
        pause().await;
    }
    record(
        "a conversation read on the lower tier is taken in and followed",
        followed["paused_scopes"].as_u64().unwrap_or(u64::MAX) < held,
        json!({"before": waiting, "after": followed}),
    );

    // The pace: the same turn of pictures without a limit, then with one.
    let talked = conversations[0].clone();
    let turn = |tag: &'static str| {
        let (world, talked, origin) = (&world, talked.clone(), origin.clone());
        async move {
            let was = last_turn(&origin, talked.as_str());
            world.talk(talked.clone(), Some(ORIGIN.parse()?), pictures(tag)).await?;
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
        "each turn of pictures passes megabytes of background sync through the hub",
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
