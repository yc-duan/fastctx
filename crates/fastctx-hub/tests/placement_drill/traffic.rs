//! What a few fixed things cost on the wire. Real nodes of one account and a
//! hub do the same steps in the same order: stand idle, open a conversation,
//! take a turn in it, write its plan, save a note of it, write a skill and
//! change one of its files, have a machine connect again, stand idle again.
//! An idle computer comes and goes and one conversation commits in bursts.
//! Before and after each step the hub's own counts of what it wrote to each
//! machine, by kind, are read, and each node's counts of what it asked and
//! why (`net.asked.*`, `sync.round.*`, `replicas.all.*`, `goals.*`,
//! `skills.copy.*`, `sync.succession.*`). Run against this build and against
//! the release before (`--kernel`), the two tables tell what a change saved
//! and where the rest goes. Nothing is held to a number: it is a
//! measurement. Each step must settle with matching feeds, streams and objects.
//!
//! `FASTCTX_DRILL_TRAFFIC` shapes it (`idle=6,followers=2,conversations=12`):
//! the minutes each idle step lasts, how many machines follow the origin,
//! each taking in the account's copies as a computer the account works on
//! does, and how many conversations the origin has before the first step,
//! as what some costs grow with. The readings go to `traffic.json` in the
//! drill's directory.
mod agreement;
mod visits;

use super::*;
use fastctx_types::history::{HistoryCall, Scope};
use fastctx_types::skill_files::{Change, File, Reply, Request};
use std::collections::BTreeMap;

const ORIGIN: &str = "traffic-origin";

/// Kinds the hub writes whether anything happens or not: heartbeats and
/// what is said of who is online. A step is over once all else stands still.
const ALWAYS: [&str; 4] = ["pong", "presence", "afoot", "ack"];

/// What each node counts that the table shows.
const COUNTED: [&str; 5] = ["net.asked", "sync.", "replicas.", "goals.", "skills.copy."];

struct Shape {
    idle: u64,
    followers: usize,
    conversations: usize,
}

impl Shape {
    fn asked() -> Result<Shape> {
        let mut shape = Shape { idle: 6, followers: 2, conversations: 12 };
        let given = std::env::var("FASTCTX_DRILL_TRAFFIC").unwrap_or_default();
        for part in given.split(',').filter(|part| !part.is_empty()) {
            let (name, value) = part.split_once('=').context("FASTCTX_DRILL_TRAFFIC takes name=value")?;
            let value: u64 = value.parse()?;
            match name {
                "idle" => shape.idle = value,
                "followers" => shape.followers = value as usize,
                "conversations" => shape.conversations = value as usize,
                other => anyhow::bail!("FASTCTX_DRILL_TRAFFIC has no {other}"),
            }
        }
        Ok(shape)
    }
}

/// The hub's counts by kind: bytes, frames and answers written whole.
type Kinds = BTreeMap<String, [u64; 3]>;

/// What the hub and every node counted at one moment.
struct Reading {
    hub: Kinds,
    nodes: Vec<BTreeMap<String, u64>>,
}

pub(super) async fn hub_kinds(base: &Path) -> Result<Kinds> {
    for _ in 0..100 {
        if let Some(health) = std::fs::read(base.join("hub/health.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        {
            let mut kinds = Kinds::new();
            for row in health["egress"]["kinds"].as_array().into_iter().flatten() {
                let count = |name: &str| row[name].as_u64().unwrap_or(0);
                if let Some(kind) = row["kind"].as_str() {
                    kinds.insert(kind.to_string(), [count("bytes"), count("frames"), count("answers")]);
                }
            }
            return Ok(kinds);
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    anyhow::bail!("the hub's health could not be read whole")
}

async fn node_counts(root: &Path) -> Result<BTreeMap<String, u64>> {
    let reply = ask(root, json!({"call": "doctor_readings"})).await?;
    Ok(reply["readings"]["counts"]
        .as_array()
        .context("the node did not give its counters")?
        .iter()
        .filter_map(|count| Some((count["name"].as_str()?.to_string(), count["value"].as_u64()?)))
        .filter(|(name, _)| COUNTED.iter().any(|prefix| name.starts_with(prefix)))
        .collect())
}

async fn read(base: &Path, roots: &[PathBuf]) -> Result<Reading> {
    let hub = hub_kinds(base).await?;
    let mut nodes = Vec::new();
    for root in roots {
        nodes.push(node_counts(root).await?);
    }
    Ok(Reading { hub, nodes })
}

/// What the hub wrote of kinds other than `ALWAYS`, in bytes.
fn moving(kinds: &Kinds) -> u64 {
    kinds.iter().filter(|(kind, _)| !ALWAYS.contains(&kind.as_str())).map(|(_, counts)| counts[0]).sum()
}

/// How many reads three seconds apart what the hub writes must stand still
/// over to be taken as settled: longer than the thirty seconds a node waits
/// to report after taking a change. Count that report in its own step.
const STILL_READS: u32 = 12;

/// Waits `at_least`, then until what the hub writes besides heartbeats
/// stands still over `STILL_READS` reads three seconds apart, or four
/// minutes more have gone: the reading then, and whether it stood still.
async fn settle(base: &Path, roots: &[PathBuf], at_least: Duration) -> Result<(Reading, bool)> {
    tokio::time::sleep(at_least).await;
    let began = std::time::Instant::now();
    let mut was = moving(&hub_kinds(base).await?);
    let mut still = 0;
    while still < STILL_READS && began.elapsed() < Duration::from_secs(240) {
        tokio::time::sleep(Duration::from_secs(3)).await;
        let now = moving(&hub_kinds(base).await?);
        still = if now == was { still + 1 } else { 0 };
        was = now;
    }
    Ok((read(base, roots).await?, still >= STILL_READS))
}

/// What changed from `before` to `after`: the hub's kinds that moved, most
/// bytes first, and each node's counts that moved.
fn step(name: &str, before: &Reading, after: &Reading, labels: &[String], settled: bool, seconds: f64) -> Value {
    let mut kinds: Vec<(String, [u64; 3])> = after
        .hub
        .iter()
        .map(|(kind, now)| {
            let was = before.hub.get(kind).copied().unwrap_or_default();
            (kind.clone(), [now[0] - was[0].min(now[0]), now[1] - was[1].min(now[1]), now[2] - was[2].min(now[2])])
        })
        .filter(|(_, moved)| moved[0] > 0 || moved[2] > 0)
        .collect();
    kinds.sort_by(|a, b| b.1[0].cmp(&a.1[0]));
    let total: u64 = kinds.iter().map(|(_, moved)| moved[0]).sum();
    let nodes: serde_json::Map<String, Value> = labels
        .iter()
        .zip(before.nodes.iter().zip(&after.nodes))
        .map(|(label, (was, now))| {
            // A node started again counts from nothing: what it counts now is
            // all it did since.
            let restarted = was.iter().any(|(name, value)| now.get(name).copied().unwrap_or(0) < *value);
            let moved: serde_json::Map<String, Value> = now
                .iter()
                .filter_map(|(name, value)| {
                    let since = if restarted { 0 } else { was.get(name).copied().unwrap_or(0) };
                    let by = value.saturating_sub(since);
                    (by > 0).then(|| (name.clone(), json!(by)))
                })
                .collect();
            (label.clone(), Value::Object(moved))
        })
        .collect();
    json!({
        "step": name,
        "seconds": seconds,
        "settled": settled,
        "bytes": total,
        "kinds": kinds.iter().map(|(kind, moved)| json!({"kind": kind, "bytes": moved[0], "frames": moved[1], "answers": moved[2]})).collect::<Vec<_>>(),
        "nodes": nodes,
    })
}

/// The steps measured so far, and the reading the next is measured from.
struct Steps {
    before: Reading,
    done: Vec<Value>,
}

impl Steps {
    /// The step `name`, begun at `began`, is done: once all it set going
    /// settles, what it cost is shown and kept.
    async fn done(
        &mut self,
        base: &Path,
        roots: &[PathBuf],
        labels: &[String],
        name: &str,
        began: std::time::Instant,
        at_least: Duration,
    ) -> Result<()> {
        let (after, settled) = settle(base, roots, at_least).await?;
        let mut done = step(name, &self.before, &after, labels, settled, began.elapsed().as_secs_f64());
        show(&done);
        let compared = agreement::compare(base, roots);
        let ok = settled && compared.is_ok();
        let details = compared.unwrap_or_else(|error| json!({"error": format!("{error:#}")}));
        record(&format!("after {name} all copies agree"), ok, details.clone());
        done["compared"] = details;
        self.done.push(done);
        self.before = after;
        Ok(())
    }
}

/// Prints a step as a table a person reads.
fn show(step: &Value) {
    println!(
        "TRAFFIC {} — {} bytes in {:.0} s{}",
        step["step"].as_str().unwrap_or_default(),
        step["bytes"],
        step["seconds"].as_f64().unwrap_or_default(),
        if step["settled"].as_bool() == Some(true) { "" } else { " (still moving when read)" }
    );
    for kind in step["kinds"].as_array().into_iter().flatten().take(25) {
        println!(
            "  {:<52} {:>12} B {:>7} frames {:>6} answers",
            kind["kind"].as_str().unwrap_or_default(),
            kind["bytes"],
            kind["frames"],
            kind["answers"]
        );
    }
    for (label, counts) in step["nodes"].as_object().into_iter().flatten() {
        let said: Vec<String> =
            counts.as_object().into_iter().flatten().map(|(name, value)| format!("{name}={value}")).collect();
        if !said.is_empty() {
            println!("  {label}: {}", said.join(" "));
        }
    }
}

pub(super) async fn run(base: &Path) -> Result<()> {
    let shape = Shape::asked()?;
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
    let (_device, world) = device(base, "traffic-phone", "owner", listen).await?;
    // Notes are off for an account until its user turns them on.
    world.history_switch_write(None, Some(name("owner")), true).await.context("turning notes on")?;
    let visitor = visits::Visitor::join(base, listen).await?;
    let (origin, origin_node) = node(base, ORIGIN, "owner", listen).await?;
    let home = base.join("codex");
    let agent: AgentName = "codex".parse()?;
    world.add_agent_login(ORIGIN.parse()?, agent.clone(), home.clone()).await.context("adding the mock login")?;
    world
        .change_agent_login(ORIGIN.parse()?, agent.clone(), home.clone(), true, true, true, None, Some(true))
        .await
        .context("enabling the mock login")?;
    let mut labels = vec![ORIGIN.to_string()];
    let mut roots = vec![origin.clone()];
    let mut children = vec![origin_node];
    for index in 0..shape.followers {
        let label = format!("traffic-follower-{index}");
        let (root, child) = node(base, &label, "owner", listen).await?;
        labels.push(label);
        roots.push(root);
        children.push(child);
    }
    // Each follower takes in the account's copies, as a computer the
    // account works on does.
    let accounts = ask(&origin, json!({"call": "accounts"})).await?;
    let hub_id = accounts["hubs"][0]["hub"].as_str().context("the hub's id")?.to_string();
    for (root, label) in roots.iter().zip(&labels).skip(1) {
        let set = json!({"do": "set", "hub": hub_id, "account": "owner", "on": true});
        ask(root, json!({"call": "machine_copies", "machine": label, "ask": set}))
            .await
            .with_context(|| format!("taking in the owner's copies on {label}"))?;
    }
    // The conversations the origin has before the first step.
    let choices = fastctx_types::agents::Choices { home: Some(home.clone()), ..Default::default() };
    let mut had = Vec::new();
    for index in 0..shape.conversations {
        let said = world
            .open_with(
                agent.clone(),
                None,
                Some(ORIGIN.parse()?),
                format!("TRAFFIC_BEFORE_{index}"),
                Default::default(),
                choices.clone(),
            )
            .await
            .with_context(|| format!("opening conversation {index} before the steps"))?;
        had.push(said.to.resident);
    }
    for resident in &had {
        anyhow::ensure!(idle_after(&origin, resident.as_str(), None).await, "{resident} did not settle");
    }
    let (before, settled) = settle(base, &roots, Duration::from_secs(60)).await?;
    let starting = agreement::compare(base, &roots);
    record(
        "the starting copies agree",
        settled && starting.is_ok(),
        starting.unwrap_or_else(|error| json!({"error": format!("{error:#}")})),
    );
    let mut steps = Steps { before, done: Vec::new() };
    let idle = Duration::from_secs(shape.idle * 60);
    let now = std::time::Instant::now;
    let quick = Duration::from_secs(20);

    let began = now();
    tokio::time::sleep(idle).await;
    steps.done(base, &roots, &labels, "idle", began, Duration::ZERO).await?;

    let began = now();
    for _ in 0..20 {
        visitor.visit(&roots).await?;
    }
    steps.done(base, &roots, &labels, "20 unrelated connections", began, Duration::ZERO).await?;

    let began = now();
    let said = world
        .open_with(agent.clone(), None, Some(ORIGIN.parse()?), "TRAFFIC_OPEN".into(), Default::default(), choices)
        .await
        .context("opening the conversation")?;
    let (resident, at) = (said.to.resident.clone(), said.to.machine.clone());
    anyhow::ensure!(idle_after(&origin, resident.as_str(), None).await, "the conversation did not settle");
    steps.done(base, &roots, &labels, "open a conversation", began, quick).await?;

    let began = now();
    let was = last_turn(&origin, resident.as_str());
    world.talk(resident.clone(), Some(ORIGIN.parse()?), "TRAFFIC_TURN".into()).await?;
    anyhow::ensure!(idle_after(&origin, resident.as_str(), was).await, "the turn did not end");
    steps.done(base, &roots, &labels, "a turn", began, quick).await?;

    let began = now();
    for index in 0..12 {
        let was = last_turn(&origin, resident.as_str());
        let text = format!("TRAFFIC_COMMIT_{index} {}", "words ".repeat(if index == 0 { 12000 } else { 1 }));
        world.talk(resident.clone(), Some(ORIGIN.parse()?), text).await?;
        anyhow::ensure!(idle_after(&origin, resident.as_str(), was).await, "turn {index} did not end");
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    steps.done(base, &roots, &labels, "12 consecutive turns", began, quick).await?;

    let began = now();
    world
        .plan_write(None, None, resident.clone(), None, "# Plan\nTRAFFIC_PLAN\n".into(), Some(ORIGIN.parse()?))
        .await
        .context("writing the plan")?;
    steps.done(base, &roots, &labels, "write the plan", began, quick).await?;

    let began = now();
    world
        .history(HistoryCall::Save {
            scope: Scope::Conversation { resident: resident.clone(), machine: at },
            name: "traffic-note".into(),
            text: "---\nname: traffic-note\ndescription: A note the traffic drill saves\n---\nTRAFFIC_NOTE\n".into(),
            expected: None,
        })
        .await
        .context("saving the note")?;
    steps.done(base, &roots, &labels, "save a note", began, quick).await?;

    let began = now();
    let mut files = vec![File::text(
        "SKILL.md",
        "---\nname: traffic-kit\ndescription: A skill the traffic drill writes\n---\nTRAFFIC_SKILL\n",
    )];
    for index in 0..9 {
        files.push(File::text(format!("references/part-{index}.md"), &"TRAFFIC_REFERENCE ".repeat(200)));
    }
    let written =
        world.skill_files(None, None, Request::Write { name: "traffic-kit".into(), expected: None, files }).await?;
    let Reply::Written { metadata } = written else { anyhow::bail!("writing the skill conflicted") };
    steps.done(base, &roots, &labels, "write a skill of ten files", began, quick).await?;

    let began = now();
    let edited = world
        .skill_files(
            None,
            None,
            Request::Edit {
                name: "traffic-kit".into(),
                expected: metadata.version,
                changes: vec![Change::Put { file: File::text("references/part-0.md", "TRAFFIC_CHANGED") }],
            },
        )
        .await?;
    anyhow::ensure!(matches!(edited, Reply::Written { .. }), "changing the skill conflicted");
    steps.done(base, &roots, &labels, "change one file of the skill", began, quick).await?;

    if shape.followers > 0 {
        let began = now();
        children[1].kill()?;
        children[1].wait()?;
        children[1] = start(&roots[1])?;
        anyhow::ensure!(online(&roots[1]).await, "the follower did not come back");
        steps.done(base, &roots, &labels, "a follower connects again", began, Duration::from_secs(30)).await?;
    }

    let began = now();
    tokio::time::sleep(idle).await;
    steps.done(base, &roots, &labels, "idle again", began, Duration::ZERO).await?;

    std::fs::write(base.join("traffic.json"), serde_json::to_vec_pretty(&json!({"steps": steps.done}))?)?;
    record("every step of the traffic drill was done and read", true, json!({"steps": steps.done.len()}));
    for mut child in children {
        let _ = child.kill();
        let _ = child.wait();
    }
    let _ = hub.kill();
    let _ = hub.wait();
    anyhow::ensure!(FAILED.load(std::sync::atomic::Ordering::Relaxed) == 0, "a check failed");
    Ok(())
}
