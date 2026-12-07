//! Machines following conversations one machine keeps having, some of them a
//! release before: what each asks the hub of the conversations' streams'
//! successions and how the hub answers, counted on both sides. A mock model
//! answers every turn, so each round writes on every conversation's
//! streams; every follower's asset library is then read until it holds each
//! stream as far as the origin's did, and once every machine is stopped,
//! each library is held against the origin's, stream by stream. What the hub
//! says it answered unchanged is what the machines say they were so
//! answered: those of the release before count theirs too from beta.31,
//! which asks conditionally as this build does; an earlier one asks with no
//! mark and counts nothing.
//!
//! `FASTCTX_DRILL_SUCCESSION` shapes it (`conversations=4,rounds=30,new=3,earlier=2`,
//! and `epochs=N`, `churn=M`). With `epochs`, the origin first renews each
//! stream it tells the hub of until each conversation has a stream of at
//! least N epochs, as a stream renewed again and again comes to have; with
//! `churn`, it does so again every Mth round counted. Both take
//! `FASTCTX_LAB_OFTEN_AT=renew:1*K`, K renewals at each telling. Each
//! machine's facts are held against the hub's own at the end. With
//! `flap=M` (and `down=S`, 40 by default), every Mth round counted begins
//! after loopback dropped every packet for S seconds, past what a machine and
//! the hub wait for one another: every connection is lost and made again.
//! `FASTCTX_DRILL_BASELINE` runs it against a build from before successions
//! were asked after with marks: only what every build does is held then.
//! `FASTCTX_DRILL_EARLIER_HUB` runs the hub of the release before.
use super::succession_facts as facts;
use super::*;
use fastctx_storage::rusqlite::{Connection, OpenFlags};

const ORIGIN: &str = "succession-origin";
/// How long a round is waited for: past the five minutes a node's driver
/// looks again by itself when a push was lost on the way.
const FOLLOWED_WITHIN: Duration = Duration::from_secs(420);
/// A follower that takes longer than this to follow a round counts as
/// having stood still in it.
const STOOD_STILL: f64 = 30.0;
/// The most rounds the origin renews its streams in before they are counted.
const SETUP_ROUNDS: usize = 40;

/// A library's streams by scope and stream: the sequence each one's next
/// frame takes, and its chain head.
pub(super) type Streams = std::collections::BTreeMap<(String, String), (i64, Option<Vec<u8>>)>;

struct Shape {
    conversations: usize,
    rounds: usize,
    new: usize,
    earlier: usize,
    epochs: usize,
    churn: usize,
    flap: usize,
    down: usize,
}

impl Shape {
    fn asked() -> Result<Shape> {
        let mut shape =
            Shape { conversations: 4, rounds: 30, new: 3, earlier: 2, epochs: 0, churn: 0, flap: 0, down: 40 };
        let given = std::env::var("FASTCTX_DRILL_SUCCESSION").unwrap_or_default();
        for part in given.split(',').filter(|part| !part.is_empty()) {
            let (name, value) = part.split_once('=').context("FASTCTX_DRILL_SUCCESSION takes name=value")?;
            let value: usize = value.parse()?;
            match name {
                "conversations" => shape.conversations = value.max(1),
                "rounds" => shape.rounds = value.max(2),
                "new" => shape.new = value,
                "earlier" => shape.earlier = value,
                "epochs" => shape.epochs = value,
                "churn" => shape.churn = value,
                "flap" => shape.flap = value,
                "down" => shape.down = value.max(1),
                other => anyhow::bail!("FASTCTX_DRILL_SUCCESSION has no {other}"),
            }
        }
        anyhow::ensure!(
            (shape.epochs == 0 && shape.churn == 0)
                || std::env::var("FASTCTX_LAB_OFTEN_AT").is_ok_and(|often| often.contains("renew:")),
            "epochs and churn are made by the origin renewing its streams: FASTCTX_LAB_OFTEN_AT=renew:1*K is not set"
        );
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

/// The conversations' streams as the asset library at `root` holds them.
/// `live` reads a library its node still writes, without writing to it.
fn streams_of(root: &Path, residents: &[String], live: bool) -> Result<Streams> {
    let path = WorldDir::under(root).assets().join(fastctx_content::v2::FILE);
    let db = if live {
        Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?
    } else {
        Connection::open(&path)?
    };
    db.busy_timeout(Duration::from_secs(5))?;
    let mut statement =
        db.prepare("SELECT c.key, s.name, s.next, s.head FROM streams s JOIN scopes c ON c.id = s.scope")?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, i64>(2)?,
            row.get::<_, Option<Vec<u8>>>(3)?,
        ))
    })?;
    let mut streams = Streams::new();
    for row in rows {
        let (scope, stream, next, head) = row?;
        if residents.iter().any(|resident| scope.ends_with(resident.as_str())) {
            streams.insert((scope, stream), (next, head));
        }
    }
    Ok(streams)
}

/// Speaks to every conversation once and waits for each turn to end.
async fn round(world: &World, origin: &Path, residents: &[String], round: usize) -> Result<()> {
    let before: Vec<_> = residents.iter().map(|resident| last_turn(origin, resident)).collect();
    for resident in residents {
        world.talk(resident.parse()?, Some(ORIGIN.parse()?), format!("SUCCESSION_ROUND_{round}")).await?;
    }
    for (resident, before) in residents.iter().zip(before) {
        anyhow::ensure!(idle_after(origin, resident, before).await, "round {round} of {resident} did not end");
    }
    Ok(())
}

/// Drops every packet on loopback for `down`, as a link lost for a while
/// drops them: each machine's connection to the hub goes quiet past what
/// either side waits for. Placed under the rate placement.py may hold
/// loopback to (its handle 1:), else at loopback's root; the drill runs in a
/// network namespace of its own.
async fn blackout(down: Duration) -> Result<()> {
    // The drill's PATH may hold no sbin.
    let program = ["/usr/sbin/tc", "/sbin/tc"].into_iter().find(|path| Path::new(path).exists()).unwrap_or("tc");
    let shown = std::process::Command::new(program).args(["qdisc", "show", "dev", "lo"]).output()?;
    let rated = String::from_utf8_lossy(&shown.stdout).contains("qdisc tbf 1:");
    let tc = |verb: &str, place: &[&str], rest: &[&str]| -> Result<()> {
        let status =
            std::process::Command::new(program).args(["qdisc", verb, "dev", "lo"]).args(place).args(rest).status()?;
        anyhow::ensure!(status.success(), "tc qdisc {verb} on loopback failed");
        Ok(())
    };
    if !rated {
        tc("add", &["root", "handle", "10:"], &["netem", "loss", "100%"])?;
        tokio::time::sleep(down).await;
        return tc("del", &["root"], &[]);
    }
    // Under the rate the blackout takes the place of the rate's own queue,
    // which is put back as it was after: a queue taken away from under it
    // leaves one that holds nothing.
    let queue = std::env::var("FASTCTX_DRILL_LO_QUEUE").map_err(|_| {
        anyhow::anyhow!("a blackout under a rate needs FASTCTX_DRILL_LO_QUEUE, the bytes its queue holds")
    })?;
    tc("replace", &["parent", "1:1", "handle", "10:"], &["netem", "loss", "100%"])?;
    tokio::time::sleep(down).await;
    tc("replace", &["parent", "1:1", "handle", "11:"], &["bfifo", "limit", &queue])
}

/// Waits for every machine to be back on the hub after a blackout: the
/// origin seeing each follower online, and the device answered again; how
/// long it took, in seconds.
async fn back_on(world: &World, origin: &Path, followers: &[Follower]) -> Result<f64> {
    let began = std::time::Instant::now();
    loop {
        // A machine answering the device through the hub: the device is back on it.
        let mut all = world
            .agent_logins(None)
            .await
            .ok()
            .and_then(|logins| serde_json::to_value(logins).ok())
            .is_some_and(|logins| logins.to_string().contains("\"kind\":\"answered\""));
        for follower in followers {
            all = all && online_now(origin, &follower.label).await;
        }
        if all {
            return Ok(began.elapsed().as_secs_f64());
        }
        anyhow::ensure!(
            began.elapsed() < FOLLOWED_WITHIN,
            "the machines did not come back on the hub after a blackout"
        );
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

/// Waits until every follower's library holds each of the conversations'
/// streams at least as far as the origin's holds it now: how long each took,
/// in seconds.
async fn all_follow(followers: &[Follower], origin: &Path, residents: &[String], round: usize) -> Result<Vec<f64>> {
    let began = std::time::Instant::now();
    let wanted = streams_of(origin, residents, true)?;
    anyhow::ensure!(!wanted.is_empty(), "the origin's library holds none of the conversations' streams");
    let mut took: Vec<Option<f64>> = vec![None; followers.len()];
    loop {
        for (index, follower) in followers.iter().enumerate() {
            if took[index].is_some() {
                continue;
            }
            let theirs = streams_of(&follower.root, residents, true).unwrap_or_default();
            if wanted.iter().all(|(key, (next, _))| theirs.get(key).is_some_and(|(at, _)| at >= next)) {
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
        anyhow::ensure!(began.elapsed() < FOLLOWED_WITHIN, "round {round}: {behind:?} did not follow it");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// The hub's health, written once a second in this drill; read again where
/// it was caught being written.
async fn health(base: &Path) -> Result<Value> {
    for _ in 0..100 {
        if let Some(value) =
            std::fs::read(base.join("hub/health.json")).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok())
        {
            return Ok(value);
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    anyhow::bail!("the hub's health could not be read whole")
}

/// Waits until the hub's counts of successions and of answers let go, and
/// every node's own counts, its failures among them, stand still over two
/// reads three seconds apart each, within two minutes: the hub's health and
/// the nodes' counts as they then stand, and whether they did.
async fn quiet(base: &Path, ours: &[&Path]) -> Result<(Value, Vec<Asked>, bool)> {
    let read = || async {
        let health = health(base).await?;
        let mut nodes = Vec::new();
        for root in ours {
            nodes.push(asked(root).await?);
        }
        Ok::<_, anyhow::Error>((health, nodes))
    };
    let standing = |health: &Value| (health["succession"].to_string(), health["expired"].to_string());
    let began = std::time::Instant::now();
    let (mut health_was, mut nodes_was) = read().await?;
    let mut still_for = 0;
    loop {
        tokio::time::sleep(Duration::from_secs(3)).await;
        let (health_now, nodes_now) = read().await?;
        still_for =
            if standing(&health_now) == standing(&health_was) && nodes_now == nodes_was { still_for + 1 } else { 0 };
        if still_for >= 2 || began.elapsed() > Duration::from_secs(120) {
            return Ok((health_now, nodes_now, still_for >= 2));
        }
        (health_was, nodes_was) = (health_now, nodes_now);
    }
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
        .filter(|row| match kind {
            Some(kind) => row["kind"] == kind,
            None => !row["kind"].as_str().is_some_and(|kind| kind.starts_with("dropped/")),
        })
        .filter_map(|row| row["bytes"].as_u64())
        .sum()
}

/// What a node counted of its askings (one of a release before beta.31
/// counts none): answered unchanged,
/// taken whole for a mark of other facts, taken whole asked with no mark,
/// and failed, however.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
struct Asked {
    unchanged: u64,
    changed: u64,
    whole: u64,
    failed: u64,
}

async fn asked(root: &Path) -> Result<Asked> {
    let reply = ask(root, json!({"call": "doctor_readings"})).await?;
    let counts = &reply["readings"]["counts"];
    let count = |kind: &str| counted(counts, &format!("sync.succession.{kind}"));
    let failed = counts
        .as_array()
        .into_iter()
        .flatten()
        .filter(|count| count["name"].as_str().is_some_and(|name| name.starts_with("sync.succession.failed_")))
        .filter_map(|count| count["value"].as_u64())
        .sum();
    Ok(Asked { unchanged: count("unchanged"), changed: count("changed"), whole: count("whole"), failed })
}

/// What every node counted of its asset sync, and how far each follower's
/// library is behind the origin's: told where a round is not followed.
async fn tell_where(origin: &Path, followers: &[Follower], residents: &[String]) {
    let origin_streams = streams_of(origin, residents, true).unwrap_or_default();
    for (label, root) in
        std::iter::once((ORIGIN, origin)).chain(followers.iter().map(|f| (f.label.as_str(), f.root.as_path())))
    {
        let counts: Vec<String> = match ask(root, json!({"call": "doctor_readings"})).await {
            Ok(reply) => reply["readings"]["counts"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|count| count["name"].as_str().is_some_and(|name| name.starts_with("sync.")))
                .map(|count| format!("{}={}", count["name"].as_str().unwrap_or_default(), count["value"]))
                .collect(),
            Err(error) => vec![format!("unread: {error}")],
        };
        let theirs = streams_of(root, residents, true).unwrap_or_default();
        let behind: Vec<String> = origin_streams
            .iter()
            .filter(|(key, (next, _))| theirs.get(*key).is_none_or(|(at, _)| at < next))
            .map(|(key, (next, _))| format!("{} {} {}/{next}", key.0, key.1, theirs.get(key).map_or(-1, |(at, _)| *at)))
            .collect();
        println!("WHERE {label}: {} | behind: {}", counts.join(" "), behind.join("; "));
    }
}

/// The median, the 90th, 95th and 99th and the longest of `seconds`.
fn spread(mut seconds: Vec<f64>) -> Value {
    if seconds.is_empty() {
        return Value::Null;
    }
    seconds.sort_by(f64::total_cmp);
    let at = |share: f64| seconds[((seconds.len() - 1) as f64 * share).round() as usize];
    json!({"rounds": seconds.len(), "p50": at(0.5), "p90": at(0.9), "p95": at(0.95), "p99": at(0.99), "max": at(1.0)})
}

/// A user's small asking of the origin, made through the hub every half
/// second while it runs: what such an asking waits for while followers pull
/// what a round wrote, on the same connections and the same hub. It is the
/// stop a user presses, of a conversation of the origin, for a turn that is
/// not running: the origin judges the turn it names against the one that
/// runs and answers that nothing was stopped, through the hub each way, as a
/// hub of the release before carries it too, and stops nothing.
struct Probe {
    running: std::sync::Arc<std::sync::atomic::AtomicBool>,
    task: tokio::task::JoinHandle<(Vec<f64>, usize)>,
}

impl Probe {
    fn start(world: &World, resident: &fastctx_types::ResidentId) -> Probe {
        let running = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let (world, still) = (world.clone(), running.clone());
        let asked = fastctx_types::Call::Stop {
            resident: resident.clone(),
            machine: Some(ORIGIN.parse().expect("the origin's name")),
            turn: Some("succession-probe-no-such-turn".into()),
            words: None,
        };
        let task = tokio::spawn(async move {
            let (mut answered, mut unanswered) = (Vec::new(), 0);
            while still.load(std::sync::atomic::Ordering::Relaxed) {
                let began = std::time::Instant::now();
                match world.call(asked.clone()).await {
                    Ok((fastctx_types::Reply::Stopped { stopped: false, .. }, _)) => {
                        answered.push(began.elapsed().as_secs_f64())
                    }
                    _ => unanswered += 1,
                }
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
            (answered, unanswered)
        });
        Probe { running, task }
    }

    /// Its askings' seconds, and how many were not answered.
    async fn stop(self) -> (Vec<f64>, usize) {
        self.running.store(false, std::sync::atomic::Ordering::Relaxed);
        self.task.await.unwrap_or_default()
    }
}

pub(super) async fn run(base: &Path) -> Result<()> {
    let shape = Shape::asked()?;
    let earlier = std::env::var_os("FASTCTX_DRILL_EARLIER").map(PathBuf::from);
    anyhow::ensure!(
        earlier.is_some() || shape.earlier == 0,
        "{} machines of the release before were asked for, and FASTCTX_DRILL_EARLIER names none",
        shape.earlier
    );
    let mode = if std::env::var_os("FASTCTX_DRILL_BASELINE").is_some() {
        Mode::Baseline
    } else if std::env::var_os("FASTCTX_DRILL_EARLIER_HUB").is_some() {
        Mode::EarlierHub
    } else {
        Mode::Change
    };
    anyhow::ensure!(
        mode != Mode::Baseline || (shape.epochs == 0 && shape.churn == 0),
        "a kernel of before has no renewals of its own: epochs and churn take a kernel of this build"
    );
    anyhow::ensure!(
        shape.new + if earlier.is_some() { shape.earlier } else { 0 } > 0,
        "no machine follows: nothing is held against the origin"
    );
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
    let (origin, mut origin_node) = node(base, ORIGIN, "owner", listen).await?;
    // The origin's mock Codex login, which a mock model answers.
    let home = base.join("codex");
    let agent: AgentName = "codex".parse()?;
    world.add_agent_login(ORIGIN.parse()?, agent.clone(), home.clone()).await.context("adding the mock login")?;
    world
        .change_agent_login(ORIGIN.parse()?, agent.clone(), home.clone(), true, true, true, None, Some(true))
        .await
        .context("enabling the mock login")?;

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
    // A machine without the application takes in no account's copies until
    // its owner says so (`assets::copies`): the owner says so on each
    // follower, as a user does on a server they follow conversations on.
    // Where streams are first given many epochs, only once they have them:
    // a renewal that cut a stream written to then cut what no follower took.
    let accounts = ask(&origin, json!({"call": "accounts"})).await?;
    let hub_id = accounts["hubs"][0]["hub"].as_str().context("the hub's id")?.to_string();
    let take_copies = |followers: &[Follower]| {
        let followers: Vec<(PathBuf, String)> =
            followers.iter().map(|follower| (follower.root.clone(), follower.label.clone())).collect();
        let hub_id = hub_id.clone();
        async move {
            for (root, label) in followers {
                let set = json!({"do": "set", "hub": hub_id, "account": "owner", "on": true});
                ask(&root, json!({"call": "machine_copies", "machine": label, "ask": set}))
                    .await
                    .with_context(|| format!("taking in the owner's copies on {label}"))?;
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
            anyhow::Ok(())
        }
    };
    if shape.epochs == 0 {
        take_copies(&followers).await?;
    }
    let choices = fastctx_types::agents::Choices { home: Some(home.clone()), ..Default::default() };
    let mut residents = Vec::new();
    for index in 0..shape.conversations {
        let said = world
            .open_with(
                agent.clone(),
                None,
                Some(ORIGIN.parse()?),
                format!("SUCCESSION_OPEN_{index}"),
                Default::default(),
                choices.clone(),
            )
            .await
            .with_context(|| format!("opening conversation {index}"))?;
        residents.push(said.to.resident.to_string());
    }
    for resident in &residents {
        anyhow::ensure!(idle_after(&origin, resident, None).await, "{resident} did not settle after opening");
    }
    // One round first: every machine has asked after every stream, and those
    // of this build hold what they took.
    round(&world, &origin, &residents, 1).await?;
    if shape.epochs == 0 {
        all_follow(&followers, &origin, &residents, 1).await?;
    }
    // Streams of many epochs, as streams renewed again and again come to
    // have: the origin renews each stream it tells the hub of while its gate
    // is there; then every follower takes the successions as they stand.
    let gate = origin.join(OFTEN);
    let mut setup_rounds = 0;
    if shape.epochs > 0 {
        std::fs::write(&gate, b"")?;
        while setup_rounds < SETUP_ROUNDS && facts::fewest(&facts::signed(base, &residents)?, &residents) < shape.epochs
        {
            setup_rounds += 1;
            round(&world, &origin, &residents, 1000 + setup_rounds).await?;
            // A stream is renewed once it stood still a while after its
            // round's writes (`renew_at_head`): the next round waits for it.
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
        std::fs::remove_file(&gate)?;
        tokio::time::sleep(Duration::from_secs(5)).await;
        take_copies(&followers).await?;
        round(&world, &origin, &residents, 2000).await?;
        all_follow(&followers, &origin, &residents, 2000).await?;
    }
    // What renewals cut before any follower followed cut nothing of theirs.
    let cut_before = {
        let reply = ask(&origin, json!({"call": "doctor_readings"})).await?;
        counted(&reply["readings"]["counts"], "lab.renew.cut")
    };
    let made_signed = facts::signed(base, &residents)?;
    anyhow::ensure!(
        facts::fewest(&made_signed, &residents) >= shape.epochs,
        "in {setup_rounds} rounds the origin's streams came to {}, not the {} epochs asked for",
        facts::spread_of(&made_signed),
        shape.epochs
    );
    let made = facts::spread_of(&made_signed);
    // Every node counts its askings, the origin's among them, and those of
    // the release before; both sides are read once nothing more is asked.
    let mut ours: Vec<&Path> = vec![origin.as_path()];
    ours.extend(followers.iter().map(|follower| follower.root.as_path()));
    let (hub_before, ours_before, quiet_before) = quiet(base, &ours).await?;

    let started = std::time::Instant::now();
    let mut took: Vec<Vec<f64>> = vec![Vec::new(); followers.len()];
    let (mut renewed, mut churned) = (0, 0);
    // The rounds begun after a blackout, by their place in `took`, and how
    // long the machines took to be back on the hub after each.
    let (mut flapped, mut back) = (Vec::new(), Vec::new());
    // A user's small askings through the hub as each round is written and
    // followed, and those not answered: a stop of one of the origin's
    // conversations, for a turn that does not run (`Probe`).
    let (mut small, mut unanswered) = (Vec::new(), 0);
    let probed: fastctx_types::ResidentId = residents[0].parse()?;
    for at in 2..=shape.rounds {
        if shape.flap > 0 && at % shape.flap == 0 {
            blackout(Duration::from_secs(shape.down as u64)).await?;
            back.push(back_on(&world, &origin, &followers).await?);
            flapped.push(at - 2);
        }
        // A round of churn: the origin renews what it tells of this round.
        let churning = shape.churn > 0 && at % shape.churn == 0;
        let before = if churning {
            let before = facts::signed(base, &residents)?;
            std::fs::write(&gate, b"")?;
            Some(before)
        } else {
            None
        };
        let probing = Probe::start(&world, &probed);
        round(&world, &origin, &residents, at).await?;
        if before.is_some() {
            tokio::time::sleep(Duration::from_secs(5)).await;
            std::fs::remove_file(&gate)?;
        }
        let followed = match all_follow(&followers, &origin, &residents, at).await {
            Ok(followed) => followed,
            Err(error) => {
                tell_where(&origin, &followers, &residents).await;
                return Err(error);
            }
        };
        let (answered, missed) = probing.stop().await;
        small.extend(answered);
        unanswered += missed;
        for (index, seconds) in followed.into_iter().enumerate() {
            took[index].push(seconds);
        }
        if let Some(before) = before {
            churned += 1;
            renewed += facts::added(&before, &facts::signed(base, &residents)?);
        }
    }
    let seconds = started.elapsed().as_secs_f64();
    let (hub_after, ours_after, quiet_after) = quiet(base, &ours).await?;
    let quiet = quiet_before && quiet_after;
    // What the hosts write once idle, as each thread is let go, is followed
    // too before the libraries are held against each other.
    tokio::time::sleep(Duration::from_secs(90)).await;
    all_follow(&followers, &origin, &residents, shape.rounds + 1).await?;
    let settled = streams_of(&origin, &residents, true)?;

    let told = |name: &str| {
        let name = format!("hub.succession.{name}");
        counted(&hub_after["succession"], &name).saturating_sub(counted(&hub_before["succession"], &name))
    };
    let (mut unchanged, mut changed, mut whole, mut failures) = (0, 0, 0, 0);
    for (before, after) in ours_before.iter().zip(&ours_after) {
        unchanged += after.unchanged.saturating_sub(before.unchanged);
        changed += after.changed.saturating_sub(before.changed);
        whole += after.whole.saturating_sub(before.whole);
        failures += after.failed.saturating_sub(before.failed);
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
    // A round after a blackout is held apart: what it takes is the machines
    // finding one another again as much as following it.
    let stood_still: Vec<Value> = followers
        .iter()
        .zip(&took)
        .map(|(follower, seconds)| {
            let still = seconds
                .iter()
                .enumerate()
                .filter(|(place, seconds)| !flapped.contains(place) && **seconds > STOOD_STILL)
                .count();
            json!({"follower": follower.label, "rounds": still})
        })
        .collect();
    let latency_of = |new: bool, after_blackout: bool| {
        spread(
            followers
                .iter()
                .zip(&took)
                .filter(|(follower, _)| follower.new == new)
                .flat_map(|(_, seconds)| {
                    seconds
                        .iter()
                        .enumerate()
                        .filter(|(place, _)| flapped.contains(place) == after_blackout)
                        .map(|(_, seconds)| *seconds)
                        .collect::<Vec<_>>()
                })
                .collect(),
        )
    };
    let latency = |new: bool| latency_of(new, false);
    // How the origin's renewals went: one that cut a stream written to as the
    // hub was asked leaves its followers a part no machine should see.
    let renewals = {
        let reply = ask(&origin, json!({"call": "doctor_readings"})).await?;
        let counts = &reply["readings"]["counts"];
        let count = |kind: &str| counted(counts, &format!("lab.renew.{kind}"));
        json!({"done": count("done"), "skipped": count("skipped"), "cut_before": cut_before,
               "cut": count("cut").saturating_sub(cut_before)})
    };
    // Answers let go unsent, or askings that failed, leave the two sides'
    // counts apart, each lawfully: held alike only where there were none.
    let expired = since("expired", "hub.expired").as_object().is_some_and(|expired| !expired.is_empty());
    let alike = failures == 0 && !expired;
    let (whole_written, unchanged_written) =
        (delta(Some("told/assets/succession")), delta(Some("told/assets/succession_same")));
    let mean = |bytes: u64, count: u64| if count == 0 { 0 } else { bytes / count };
    // An unchanged answer against a whole one of the same streams then, the
    // bytes of each as the hub wrote them.
    let (whole_mean, unchanged_mean) = (mean(whole_written, told("whole")), mean(unchanged_written, told("unchanged")));
    let mut report = json!({
        "mode": format!("{mode:?}"),
        "conversations": shape.conversations, "rounds": shape.rounds - 1,
        "new": shape.new, "earlier": if earlier.is_some() { shape.earlier } else { 0 },
        "seconds": seconds,
        "quiet": quiet,
        "epochs": {"asked": shape.epochs, "setup_rounds": setup_rounds, "made": made,
                   "churn_rounds": churned, "epochs_added": renewed, "renewals": renewals,
                   "at_end": facts::spread_of(&facts::signed(base, &residents)?)},
        "hub": {
            "asked": told("asked"), "unchanged": told("unchanged"), "changed": told("changed"),
            "whole": told("whole"), "whole_bytes": told("whole_bytes"), "paced": told("paced"),
            "again": told("again"), "waited": told("waited"),
            "counts": since("succession", "hub.succession."),
            "expired": since("expired", "hub.expired"),
            "handovers": since("handovers", "content.handover."),
        },
        "nodes": {"unchanged": unchanged, "changed": changed, "whole": whole, "failed": failures},
        "counts_held_alike": alike,
        "written": {
            "all": delta(None),
            "succession_whole": whole_written,
            "succession_unchanged": unchanged_written,
            "frames": delta(Some("told/assets/frames")),
            "whole_mean": whole_mean,
            "unchanged_mean": unchanged_mean,
            "unchanged_of_whole": if whole_mean == 0 { Value::Null } else { json!(unchanged_mean as f64 / whole_mean as f64) },
        },
        "round_seconds": {"new": latency(true), "earlier": latency(false)},
        "stood_still": stood_still,
        "small_askings": {"seconds": spread(small.clone()), "unanswered": unanswered},
        "blackouts": {"every": shape.flap, "seconds": shape.down, "count": flapped.len(), "back_on": spread(back.clone()),
                      "round_seconds_after": {"new": latency_of(true, true), "earlier": latency_of(false, true)}},
    });

    // Every node stopped, each follower's library is held against the
    // origin's, stream by stream.
    device.disconnect();
    for follower in &mut followers {
        let _ = follower.child.kill();
        let _ = follower.child.wait();
    }
    let _ = origin_node.kill();
    let _ = origin_node.wait();
    // Read once nothing writes: the hub too, an epoch it was asked for as the
    // origin stopped counted in what it signed or not at all.
    let _ = hub.kill();
    let _ = hub.wait();
    // Each follower's library holds every stream at least as far as the
    // origin's did once all stood still, and no further than the origin's
    // own at the end; where as far as either, on the same chain.
    let origin_streams = streams_of(&origin, &residents, false)?;
    let mut behind = Vec::new();
    for follower in &followers {
        let theirs = streams_of(&follower.root, &residents, false)?;
        for (key, (next, head)) in &settled {
            match theirs.get(key) {
                Some((at, _)) if at < next => {
                    behind.push(format!("{} {} {}: next {at}, the origin's {next}", follower.label, key.0, key.1))
                }
                Some((at, theirs)) if at == next && theirs != head => {
                    behind.push(format!("{} {} {}: another chain at {at}", follower.label, key.0, key.1))
                }
                Some(_) => {}
                None => behind.push(format!("{} {} {}: not held", follower.label, key.0, key.1)),
            }
        }
        for (key, (at, theirs)) in &theirs {
            match origin_streams.get(key) {
                Some((next, _)) if at > next => {
                    behind.push(format!("{} {} {}: next {at}, past the origin's {next}", follower.label, key.0, key.1))
                }
                Some((next, head)) if at == next && theirs != head => behind
                    .push(format!("{} {} {}: another chain than the origin's at {at}", follower.label, key.0, key.1)),
                _ => {}
            }
        }
    }
    let same = followers
        .iter()
        .all(|follower| streams_of(&follower.root, &residents, false).is_ok_and(|theirs| theirs == origin_streams));
    report["streams"] = json!({"origin": origin_streams.len(), "behind": behind, "all_as_origin": same});
    // Every fact each follower took is the hub's own, byte for byte, and it
    // holds every epoch and gap its streams stand past the start of.
    let signed = facts::signed(base, &residents)?;
    let mut parted = Vec::new();
    let mut held = Vec::new();
    for follower in &followers {
        let taken = facts::taken(&follower.root, &residents)?;
        let stands = streams_of(&follower.root, &residents, false)?;
        parted.extend(facts::parted(&follower.label, &signed, &taken, &stands));
        held.push(json!({"follower": follower.label, "facts": facts::spread_of(&taken)}));
    }
    report["facts"] = json!({"signed": facts::spread_of(&signed), "held": held, "parted": parted});
    std::fs::write(base.join("succession-results.json"), serde_json::to_vec_pretty(&report)?)?;
    println!("SUCCESSION RESULT {report}");
    anyhow::ensure!(
        renewals["cut"] == 0,
        "the origin renewed a stream {} times as it was written to: this run is not to be read",
        renewals["cut"]
    );
    anyhow::ensure!(behind.is_empty(), "streams apart from the origin's once all stood still: {behind:?}");
    anyhow::ensure!(parted.is_empty(), "facts the followers took part from the hub's: {parted:?}");
    match mode {
        Mode::Change => {
            anyhow::ensure!(unchanged > 0, "no machine was answered that a succession stands unchanged");
            anyhow::ensure!(
                quiet,
                "the machines kept asking after successions: the two sides' counts are not read at one standing"
            );
            if alike {
                anyhow::ensure!(
                    told("unchanged") == unchanged,
                    "the hub answered unchanged {} times, the machines took {unchanged} such answers",
                    told("unchanged")
                );
                anyhow::ensure!(
                    told("changed") == changed,
                    "the hub gave {} successions whole for marks of other facts, the machines took {changed}",
                    told("changed")
                );
                // A mark let go where a whole answer gave none, a holding that
                // ended, or one kept past its bound would each ask with none.
                // A blackout ends every holding, its marks with it: each
                // machine may ask after each stream once with none after each.
                let let_go = (flapped.len() * origin_streams.len() * (followers.len() + 1)) as u64;
                anyhow::ensure!(
                    whole <= let_go,
                    "the machines asked {whole} times with no mark of what they held, more than the {let_go} \
                     its blackouts let go"
                );
            }
            if shape.churn == 0 {
                anyhow::ensure!(changed == 0, "the machines took {changed} successions whole though none changed");
            } else {
                anyhow::ensure!(renewed > 0, "no epoch was added in {churned} rounds of churn");
                anyhow::ensure!(
                    changed > 0,
                    "the machines took no succession whole though {renewed} epochs were added"
                );
            }
        }
        Mode::EarlierHub => {
            anyhow::ensure!(unchanged == 0, "a hub of the release before answered {unchanged} successions unchanged");
            anyhow::ensure!(
                whole > 0 && changed == 0,
                "the machines of this build took {whole} successions of a hub of the release before whole, {changed} for a mark"
            );
            anyhow::ensure!(shape.churn == 0 || renewed > 0, "no epoch was added in {churned} rounds of churn");
        }
        Mode::Baseline => {}
    }
    println!(
        "PASS {mode:?}: every follower's library came to hold every stream and fact as the origin and the hub do{}",
        if alike {
            ", and the two sides count alike"
        } else {
            "; the counts were not held alike, as answers were let go or askings failed"
        }
    );
    Ok(())
}
