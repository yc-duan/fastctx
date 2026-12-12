//! `fastctx doctor checks`: what each node holds its own work to and how it
//! came out (`fastctx_types::checks`). One line a machine, `ok` where every
//! count that must be zero is; a machine named alone is told in full, with
//! what it measured of its work a day at a time (`days`).

mod days;

use fastctx_client::World;
use fastctx_types::access::Written;
use fastctx_types::checks::{Checks, LAGGING_LIBRARIES, Tally};
use fastctx_types::{Call, Reply};
use jiff::Timestamp;
use std::sync::Arc;

/// Machines asked at once with `--all`.
const AT_ONCE: usize = 8;

pub fn run(machine: Option<String>, all: bool, json: bool) -> anyhow::Result<()> {
    let world = World::here()?;
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    if !all {
        let machine = machine.as_deref().map(Written::parse).transpose()?;
        if machine.is_none() {
            runtime.block_on(answers_here(&world))?;
        }
        let checks = runtime.block_on(ask(&world, machine))?;
        if json {
            println!("{}", serde_json::to_string(&checks)?);
        } else {
            print!("{}", details(&checks));
        }
        return Ok(());
    }
    let lines = runtime.block_on(every(world))?;
    if json {
        let lines: Vec<_> = lines
            .iter()
            .map(|(machine, told)| match told {
                Ok(checks) => serde_json::json!({ "machine": machine, "checks": checks }),
                Err(why) => serde_json::json!({ "machine": machine, "not_told": why }),
            })
            .collect();
        println!("{}", serde_json::to_string(&lines)?);
        return Ok(());
    }
    let width = lines.iter().map(|(machine, _)| machine.chars().count()).max().unwrap_or(0);
    for (machine, told) in &lines {
        let pad = " ".repeat(width - machine.chars().count());
        match told {
            Ok(checks) => println!("{machine}{pad}  {}", summary(checks)),
            Err(why) => println!("{machine}{pad}  {why}"),
        }
    }
    Ok(())
}

/// Whether this computer's node keeps checks to tell: one of a release before
/// cannot read the call.
async fn answers_here(world: &World) -> anyhow::Result<()> {
    if let Reply::Nodes(nodes) = world.call(Call::Nodes).await?.0
        && let Some(facts) = nodes.facts
        && !facts.checks
    {
        anyhow::bail!("this computer's node runs Fastctx {}, which keeps no checks to tell; update it", facts.version);
    }
    Ok(())
}

async fn ask(world: &World, machine: Option<Written>) -> anyhow::Result<Checks> {
    match world.call(Call::DoctorChecks { machine }).await?.0 {
        Reply::DoctorChecks { checks } => Ok(*checks),
        _ => anyhow::bail!("the node answered something other than its checks"),
    }
}

/// Every machine this computer knows, this one first: its checks, or why
/// they were not asked or not told.
async fn every(world: World) -> anyhow::Result<Vec<(String, Result<Checks, String>)>> {
    let Reply::Nodes(nodes) = world.call(Call::Nodes).await?.0 else {
        anyhow::bail!("the node answered something other than its machines");
    };
    // Every machine is asked through this computer's node, which must read
    // the call itself.
    if let Some(facts) = nodes.facts.as_ref().filter(|facts| !facts.checks) {
        anyhow::bail!("this computer's node runs Fastctx {}, which keeps no checks to tell; update it", facts.version);
    }
    let mut lines = vec![(nodes.machine.to_string(), ask(&world, None).await.map_err(|error| error.to_string()))];
    let mut seen = std::collections::HashSet::from([nodes.machine.to_string()]);
    let mut asking = tokio::task::JoinSet::new();
    let room = Arc::new(tokio::sync::Semaphore::new(AT_ONCE));
    for node in nodes.hubs.iter().flat_map(|hub| hub.machines.iter()) {
        // This computer is the one listed under its own name as it is written;
        // another of that name on another hub is written with its hub.
        if !seen.insert(node.written.clone()) {
            continue;
        }
        let shown = node.written.clone();
        let not_asked = match (&node.facts, node.online) {
            (_, Some(false)) => Some("offline".to_string()),
            (Err(why), _) => Some(format!("not asked: {why}")),
            (Ok(facts), _) if !facts.checks => {
                Some(format!("runs Fastctx {}, which keeps no checks to tell", facts.version))
            }
            (Ok(_), _) => None,
        };
        if let Some(why) = not_asked {
            lines.push((shown, Err(why)));
            continue;
        }
        let (world, room) = (world.clone(), room.clone());
        asking.spawn(async move {
            let _turn = room.acquire_owned().await;
            let told = match Written::parse(&shown) {
                Ok(written) => ask(&world, Some(written)).await.map_err(|error| error.to_string()),
                Err(error) => Err(error.to_string()),
            };
            (shown, told)
        });
    }
    let mut asked = Vec::new();
    while let Some(line) = asking.join_next().await {
        asked.push(line?);
    }
    lines.extend(asked);
    lines[1..].sort_by(|a, b| a.0.cmp(&b.0));
    Ok(lines)
}

/// What stood otherwise than designed, each by name; none on a machine that
/// goes as it should.
fn exceptions(checks: &Checks) -> Vec<String> {
    let faults = &checks.faults;
    let told: u64 = checks
        .logins
        .iter()
        .map(|login| login.fable.as_ref().map_or(0, Tally::beyond) + login.shares.as_ref().map_or(0, Tally::beyond))
        .sum();
    [
        ("tasks faulted", faults.tasks),
        ("lasting tasks lost", faults.lost),
        ("made again", faults.restarted),
        ("locks left by a panic", faults.locks_left),
        ("usage indexes unlike their ledgers", faults.usage_index_differed),
        ("gates held over a wait outside", checks.broken.get("held-outside").copied().unwrap_or_default()),
        ("asset libraries behind for 10 min", checks.broken.get(LAGGING_LIBRARIES).copied().unwrap_or_default()),
        ("starts faulted", checks.start.faults),
        ("reconcilers found", checks.reconcilers.found.values().sum()),
        ("told apart from the ledger", told),
    ]
    .into_iter()
    .filter(|(_, count)| *count > 0)
    .map(|(what, count)| format!("{what} {count}"))
    .collect()
}

fn summary(checks: &Checks) -> String {
    let found = exceptions(checks);
    let verdict = if found.is_empty() { "ok".to_string() } else { found.join(", ") };
    let mut line = format!("{}  since {}  {verdict}", checks.version, at(checks.since));
    // The rules broken are told beside: work slow at once or held up is a
    // measure of the machine's load, not of what must stay at none.
    let others: std::collections::BTreeMap<String, u64> = checks
        .broken
        .iter()
        .filter(|(kind, _)| !matches!(kind.as_str(), "held-outside" | LAGGING_LIBRARIES))
        .map(|(k, v)| (k.clone(), *v))
        .collect();
    if !others.is_empty() {
        line.push_str(&format!("; rules broken: {}", counts(&others)));
    }
    let through: u64 = checks.held_through.values().sum();
    if through > 0 {
        line.push_str(&format!("; held through by design {through}"));
    }
    let (near, compared) = checks
        .logins
        .iter()
        .filter_map(|login| login.vendor.as_ref())
        .fold((0, 0), |(near, compared), tally| (near + tally.near, compared + tally.compared));
    if compared > 0 {
        line.push_str(&format!("; weeks within a point of the vendor {near} of {compared}"));
    }
    line
}

fn details(checks: &Checks) -> String {
    let mut text =
        format!("Fastctx {}, started {}, counting since {}\n", checks.version, at(checks.started), at(checks.since));
    let found = exceptions(checks);
    text.push_str(&format!("{}\n", if found.is_empty() { "ok".to_string() } else { found.join(", ") }));
    let faults = &checks.faults;
    text.push_str(&format!(
        "faults: tasks {}, lasting lost {}, made again {}, locks left {}, usage indexes unlike their ledgers {}\n",
        faults.tasks, faults.lost, faults.restarted, faults.locks_left, faults.usage_index_differed
    ));
    if !checks.held_outside.is_empty() {
        text.push_str("held over a wait outside, not by design:\n");
        for place in &checks.held_outside {
            let doing = if place.doing.is_empty() { String::new() } else { format!(" ({})", place.doing) };
            text.push_str(&format!("  {}x {}{doing}, last {}\n", place.count, place.place, at(Some(place.last))));
        }
    }
    if !checks.held_through.is_empty() {
        text.push_str(&format!("held through by design: {}\n", counts(&checks.held_through)));
    }
    if !checks.broken.is_empty() {
        text.push_str(&format!("rules broken: {}\n", counts(&checks.broken)));
    }
    let start = &checks.start;
    if start.faults > 0 {
        text.push_str(&format!(
            "start: {} faulted since {}, {} kept up, the latest {}\n",
            start.faults,
            at(start.since),
            start.stayed,
            at(start.latest)
        ));
    }
    let reconcilers = &checks.reconcilers;
    text.push_str(&format!("reconcilers: {} looks since {}", reconcilers.looks, at(reconcilers.since)));
    if reconcilers.found.is_empty() {
        text.push_str(", nothing found\n");
    } else {
        text.push_str(&format!(", found {}\n", counts(&reconcilers.found)));
        for finding in &reconcilers.latest {
            let conversation = if finding.conversation.is_empty() { "a conversation" } else { &finding.conversation };
            text.push_str(&format!("  {} {conversation} {}\n", at(Some(finding.at)), finding.law));
        }
    }
    for login in &checks.logins {
        text.push_str(&format!("{}:\n", login.login));
        if let Some(vendor) = &login.vendor {
            text.push_str(&format!(
                "  {}\n",
                tally("week against the vendor's readings", vendor, "one point", "two", 10)
            ));
        }
        if let Some(fable) = &login.fable {
            text.push_str(&format!("  {}\n", tally("Fable told against the ledger", fable, "one point", "two", 1)));
        }
        if let Some(shares) = &login.shares {
            text.push_str(&format!("  {}\n", tally("accounts' parts told against the ledger", shares, "2‰", "10‰", 1)));
        }
    }
    text.push_str(&days::told(&checks.days, &checks.bounds_us));
    text
}

/// `tally` as a line: `per` is how many of its units make one of those it
/// shows, ten tenths to a point.
fn tally(what: &str, tally: &Tally, near: &str, within: &str, per: u32) -> String {
    let mut line = format!(
        "{what}: {} compared since {}, {} within {near}, {} within {within}",
        tally.compared,
        at(tally.since),
        tally.near,
        tally.within
    );
    if let Some((when, one, other)) = tally.apart.last() {
        let shown =
            |value: u32| if per == 1 { value.to_string() } else { format!("{:.1}", f64::from(value) / f64::from(per)) };
        line.push_str(&format!(
            "; the latest further apart {}: {} against {}",
            at(Some(*when)),
            shown(*one),
            shown(*other)
        ));
    }
    line
}

fn counts(counts: &std::collections::BTreeMap<String, u64>) -> String {
    counts.iter().map(|(what, count)| format!("{what} {count}")).collect::<Vec<_>>().join(", ")
}

fn at(at: Option<Timestamp>) -> String {
    at.map_or_else(|| "(not yet)".to_string(), |at| at.strftime("%Y-%m-%d %H:%M UTC").to_string())
}
