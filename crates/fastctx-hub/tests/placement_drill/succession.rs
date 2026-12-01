//! Machines following streams one machine keeps writing, some of them a
//! release before: what each asks the hub of the streams' successions and
//! how the hub answers, counted on both sides. What the hub says it answered
//! unchanged is what the machines of this build say they were so answered,
//! and every machine, of either release, comes to hold what was written,
//! each round in its time.
//!
//! `FASTCTX_DRILL_SUCCESSION` shapes it (`conversations=4,rounds=30,new=3,earlier=2`).
//! `FASTCTX_DRILL_BASELINE` runs it against a build from before successions
//! were asked after with marks: only what every build does is held then.
//! `FASTCTX_DRILL_EARLIER_HUB` runs the hub of the release before.
use super::*;
use fastctx_types::{
    Address, ResidentId,
    history::{HistoryCall, HistoryReply, Scope},
};

const ORIGIN: &str = "succession-origin";

struct Shape {
    conversations: usize,
    rounds: usize,
    new: usize,
    earlier: usize,
}

impl Shape {
    fn asked() -> Result<Shape> {
        let mut shape = Shape { conversations: 4, rounds: 30, new: 3, earlier: 2 };
        let given = std::env::var("FASTCTX_DRILL_SUCCESSION").unwrap_or_default();
        for part in given.split(',').filter(|part| !part.is_empty()) {
            let (name, value) = part.split_once('=').context("FASTCTX_DRILL_SUCCESSION takes name=value")?;
            let value: usize = value.parse()?;
            match name {
                "conversations" => shape.conversations = value,
                "rounds" => shape.rounds = value.max(2),
                "new" => shape.new = value,
                "earlier" => shape.earlier = value,
                other => anyhow::bail!("FASTCTX_DRILL_SUCCESSION has no {other}"),
            }
        }
        Ok(shape)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Change,
    Baseline,
    EarlierHub,
}

struct Follower {
    label: String,
    root: PathBuf,
    child: Child,
    new: bool,
}

fn document(index: usize, round: usize) -> String {
    format!(
        "---\nname: evidence\ndescription: Succession fixture {index}\n---\nround {round} {}\n",
        "followed evidence ".repeat(12)
    )
}
fn scope(index: usize) -> Scope {
    Scope::Conversation { resident: resident(index), machine: machine(ORIGIN) }
}
fn resident(index: usize) -> ResidentId {
    format!("codex-{:08x}", index + 0x20000000).parse().unwrap()
}

/// Whether the machine at `root` holds what round `round` wrote of every
/// conversation.
fn holding(root: &Path, label: &str, round: usize, conversations: usize) -> bool {
    let names = fastctx_types::layout::Names { me: machine(label), was: Vec::new(), renamed: Vec::new() };
    (0..conversations).all(|index| {
        let address = Address { machine: machine(ORIGIN), resident: resident(index) };
        let folder = WorldDir::under(root).owner(&names, &address).path().to_path_buf();
        std::fs::read_to_string(folder.join("history/evidence.md")).ok().as_deref()
            == Some(document(index, round).as_str())
    })
}

/// Waits until the machine at `root` holds round `round`.
async fn holds(root: &Path, label: &str, round: usize, conversations: usize) -> Result<()> {
    let began = std::time::Instant::now();
    while !holding(root, label, round, conversations) {
        anyhow::ensure!(began.elapsed() < Duration::from_secs(240), "{label} did not come to hold round {round}");
        pause().await;
    }
    Ok(())
}

/// Waits until every follower holds round `round`: how long each took, in
/// seconds.
async fn all_hold(followers: &[Follower], round: usize, conversations: usize) -> Result<Vec<f64>> {
    let began = std::time::Instant::now();
    let mut took: Vec<Option<f64>> = vec![None; followers.len()];
    loop {
        for (index, follower) in followers.iter().enumerate() {
            if took[index].is_none() && holding(&follower.root, &follower.label, round, conversations) {
                took[index] = Some(began.elapsed().as_secs_f64());
            }
        }
        if took.iter().all(Option::is_some) {
            return Ok(took.into_iter().flatten().collect());
        }
        let behind: Vec<_> = followers
            .iter()
            .zip(&took)
            .filter(|(_, took)| took.is_none())
            .map(|(follower, _)| follower.label.as_str())
            .collect();
        anyhow::ensure!(
            began.elapsed() < Duration::from_secs(240),
            "round {round}: {behind:?} did not come to hold it"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// The hub's health, written once a second in this drill; read again where
/// it was caught being written.
async fn health(base: &Path) -> Result<Value> {
    for _ in 0..40 {
        if let Ok(value) = serde_json::from_slice(&std::fs::read(base.join("hub/health.json"))?) {
            return Ok(value);
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    anyhow::bail!("the hub's health could not be read whole")
}

/// A count of a list of counts by its name, none where it is not there.
fn counted(counts: &Value, name: &str) -> u64 {
    counts
        .as_array()
        .into_iter()
        .flatten()
        .find(|count| count["name"] == name)
        .and_then(|count| count["value"].as_u64())
        .unwrap_or(0)
}

/// The bytes the hub wrote of `kind`, to every member, or of every kind.
fn written(health: &Value, kind: Option<&str>) -> u64 {
    health["egress"]["kinds"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| kind.is_none_or(|kind| row["kind"] == kind))
        .filter_map(|row| row["bytes"].as_u64())
        .sum()
}

/// What a node of this build counted of its askings: answered unchanged,
/// taken whole.
async fn asked(root: &Path) -> Result<(u64, u64)> {
    let reply = ask(root, json!({"call": "doctor_readings"})).await?;
    let counts = &reply["readings"]["counts"];
    Ok((counted(counts, "sync.succession.unchanged"), counted(counts, "sync.succession.whole")))
}

/// The median, the 90th and the longest of `seconds`.
fn spread(mut seconds: Vec<f64>) -> Value {
    if seconds.is_empty() {
        return Value::Null;
    }
    seconds.sort_by(f64::total_cmp);
    let at = |share: f64| seconds[((seconds.len() - 1) as f64 * share).round() as usize];
    json!({"rounds": seconds.len(), "p50": at(0.5), "p90": at(0.9), "max": at(1.0)})
}

pub(super) async fn run(base: &Path) -> Result<()> {
    let shape = Shape::asked()?;
    let earlier = std::env::var_os("FASTCTX_DRILL_EARLIER").map(PathBuf::from);
    let mode = if std::env::var_os("FASTCTX_DRILL_BASELINE").is_some() {
        Mode::Baseline
    } else if std::env::var_os("FASTCTX_DRILL_EARLIER_HUB").is_some() {
        Mode::EarlierHub
    } else {
        Mode::Change
    };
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
    let mut hub = match (mode, &earlier) {
        (Mode::EarlierHub, Some(earlier)) => serve_with(base, earlier)?,
        (Mode::EarlierHub, None) => anyhow::bail!("the earlier hub is run from FASTCTX_DRILL_EARLIER, not given"),
        _ => serve(base)?,
    };
    for _ in 0..100 {
        if tokio::net::TcpStream::connect(listen).await.is_ok() {
            break;
        }
        pause().await;
    }
    let (device, world) = device(base, "succession-phone", "owner", listen).await?;
    world.history_switch_write(None, Some(name("owner")), true).await?;
    let (origin, mut origin_node) = node(base, ORIGIN, "owner", listen).await?;
    origin_node.kill()?;
    origin_node.wait()?;
    for index in 0..shape.conversations {
        lifecycle::seed(&origin, ORIGIN, &resident(index), None)?;
    }
    origin_node = start(&origin)?;
    anyhow::ensure!(online(&origin).await, "the origin did not start again");
    let save = |index: usize, round: usize| {
        let world = &world;
        async move {
            let saved = world
                .history(HistoryCall::Save {
                    scope: scope(index),
                    name: "evidence".into(),
                    text: document(index, round),
                    expected: (round > 0).then_some(round as u64),
                })
                .await?;
            anyhow::ensure!(matches!(saved, HistoryReply::Saved { .. }), "round {round} of {index} was not kept");
            Ok(())
        }
    };
    for index in 0..shape.conversations {
        let mut registered = false;
        for _ in 0..240 {
            if world.history(HistoryCall::List { scope: scope(index) }).await.is_ok() {
                registered = true;
                break;
            }
            pause().await;
        }
        anyhow::ensure!(registered, "conversation {index} was not registered");
        save(index, 0).await?;
    }
    holds(&origin, ORIGIN, 0, shape.conversations).await?;

    // The machines that follow: of this build, and of the release before.
    let mut followers = Vec::new();
    for index in 0..shape.new {
        let label = format!("succession-new-{index}");
        let (root, child) = node(base, &label, "owner", listen).await?;
        followers.push(Follower { label, root, child, new: true });
    }
    if let Some(earlier) = &earlier {
        for index in 0..shape.earlier {
            let label = format!("succession-earlier-{index}");
            let (root, child) = node_with(base, &label, "owner", listen, Some(earlier), true).await?;
            followers.push(Follower { label, root, child, new: false });
        }
    }
    for follower in &followers {
        holds(&follower.root, &follower.label, 0, shape.conversations).await?;
    }
    // One round first: every machine has asked after every stream, and those
    // of this build hold what they took.
    for index in 0..shape.conversations {
        save(index, 1).await?;
    }
    all_hold(&followers, 1, shape.conversations).await?;
    tokio::time::sleep(Duration::from_secs(2)).await;
    let hub_before = health(base).await?;
    // Every node of this build counts its askings, the origin's among them.
    let mut ours: Vec<&Path> = vec![origin.as_path()];
    ours.extend(followers.iter().filter(|follower| follower.new).map(|follower| follower.root.as_path()));
    let mut ours_before = Vec::new();
    for root in &ours {
        ours_before.push(asked(root).await?);
    }

    let started = std::time::Instant::now();
    let mut took: Vec<Vec<f64>> = vec![Vec::new(); followers.len()];
    for round in 2..=shape.rounds {
        for index in 0..shape.conversations {
            save(index, round).await?;
        }
        // Each round followed before the next is written, so each is its
        // own asking.
        for (index, seconds) in all_hold(&followers, round, shape.conversations).await?.into_iter().enumerate() {
            took[index].push(seconds);
        }
    }
    let seconds = started.elapsed().as_secs_f64();
    tokio::time::sleep(Duration::from_secs(2)).await;
    let hub_after = health(base).await?;

    let told = |name: &str| {
        let name = format!("assets.succession.{name}");
        counted(&hub_after["succession"], &name).saturating_sub(counted(&hub_before["succession"], &name))
    };
    let (mut unchanged, mut whole) = (0, 0);
    for (root, (unchanged_before, whole_before)) in ours.iter().zip(&ours_before) {
        let (unchanged_after, whole_after) = asked(root).await?;
        unchanged += unchanged_after - unchanged_before;
        whole += whole_after - whole_before;
    }
    let delta = |kind: Option<&str>| written(&hub_after, kind).saturating_sub(written(&hub_before, kind));
    let since = |list: &str, prefix: &str| -> Value {
        let mut named = serde_json::Map::new();
        for count in hub_after[list].as_array().into_iter().flatten() {
            let Some(name) = count["name"].as_str().filter(|name| name.starts_with(prefix)) else { continue };
            let by = count["value"].as_u64().unwrap_or(0).saturating_sub(counted(&hub_before[list], name));
            if by > 0 {
                named.insert(name.to_string(), json!(by));
            }
        }
        Value::Object(named)
    };
    let latency = |new: bool| {
        spread(
            followers
                .iter()
                .zip(&took)
                .filter(|(follower, _)| follower.new == new)
                .flat_map(|(_, seconds)| seconds.clone())
                .collect(),
        )
    };
    let report = json!({
        "mode": format!("{mode:?}"),
        "conversations": shape.conversations, "rounds": shape.rounds - 1,
        "new": shape.new, "earlier": if earlier.is_some() { shape.earlier } else { 0 },
        "seconds": seconds,
        "hub": {
            "asked": told("asked"), "unchanged": told("unchanged"), "whole": told("whole"),
            "whole_bytes": told("whole_bytes"), "paced": told("paced"), "again": told("again"),
            "counts": since("succession", "assets.succession."),
            "expired": since("expired", "hub.expired"),
            "handovers": since("handovers", "content.handover."),
        },
        "nodes_of_this_build": {"unchanged": unchanged, "whole": whole},
        "written": {
            "all": delta(None),
            "succession_whole": delta(Some("told/assets/succession")),
            "succession_unchanged": delta(Some("told/assets/succession_same")),
            "frames": delta(Some("told/assets/frames")),
        },
        "round_seconds": {"new": latency(true), "earlier": latency(false)},
    });
    std::fs::write(base.join("succession-results.json"), serde_json::to_vec_pretty(&report)?)?;
    println!("SUCCESSION RESULT {report}");
    match mode {
        Mode::Change => {
            anyhow::ensure!(unchanged > 0, "no machine of this build was answered that a succession stands unchanged");
            anyhow::ensure!(
                told("unchanged") == unchanged,
                "the hub answered unchanged {} times, the machines of this build took {unchanged} such answers",
                told("unchanged")
            );
            anyhow::ensure!(whole == 0, "machines of this build took {whole} successions whole though none changed");
            if earlier.is_some() && shape.earlier > 0 {
                anyhow::ensure!(told("whole") > 0, "the machines of the release before were given no succession whole");
            }
        }
        Mode::EarlierHub => {
            anyhow::ensure!(unchanged == 0, "a hub of the release before answered {unchanged} successions unchanged");
            anyhow::ensure!(
                whole > 0,
                "the machines of this build took no succession whole of a hub of the release before"
            );
        }
        Mode::Baseline => {}
    }
    println!("PASS {mode:?}: every machine came to hold every round, and the two sides count alike");

    device.disconnect();
    for follower in &mut followers {
        let _ = follower.child.kill();
        let _ = follower.child.wait();
    }
    let _ = origin_node.kill();
    let _ = origin_node.wait();
    let _ = hub.kill();
    let _ = hub.wait();
    Ok(())
}
