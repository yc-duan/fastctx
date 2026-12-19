//! Local operational diagnostics of the serving node.

#[derive(clap::Subcommand)]
pub enum Doctor {
    /// Collect a local JSON report of selected timings, health and recovery counts.
    Report {
        /// Save to a new file instead of printing. Nothing is uploaded.
        #[arg(long, value_name = "FILE.json")]
        out: Option<std::path::PathBuf>,
    },
    /// Start Fastctx's MCP server, list its tools and verify run on a machine.
    Run {
        /// The computer to check. Defaults to this one.
        machine: Option<fastctx_types::MachineName>,
        /// Print the result and the stage reached.
        #[arg(long)]
        json: bool,
    },
    /// Export one stopped node's conversation before moving its directory.
    ExportConversation {
        /// The conversation directory's name.
        conversation: String,
        /// The source Fastctx root, containing world/.
        #[arg(long)]
        dir: std::path::PathBuf,
        /// The machine it goes to: the streams this machine orders in it are
        /// released to that machine, which orders them from then on.
        #[arg(long)]
        to: Option<String>,
    },
    /// Let a conversation go from a stopped node once another machine
    /// imported its export, setting its directory aside.
    ReleaseConversation {
        /// The conversation directory's name.
        conversation: String,
        /// The fingerprint the other machine lists the import under.
        #[arg(long)]
        fingerprint: String,
        /// The source Fastctx root, containing world/.
        #[arg(long)]
        dir: std::path::PathBuf,
    },
    /// Conversation imports, pending, rejected or done, and conversations
    /// released, with their fingerprints and explanations.
    ConversationImports {
        /// The Fastctx root, containing world/.
        #[arg(long)]
        dir: std::path::PathBuf,
        /// Print structured diagnostics.
        #[arg(long)]
        json: bool,
    },
    /// Calls being answered, waiting for admission, or still finishing.
    Calls {
        /// Continue after the last call ID returned by an incomplete snapshot.
        #[arg(long)]
        after: Option<u64>,
        /// Print structured diagnostics.
        #[arg(long)]
        json: bool,
    },
    /// The node's health, its measures of itself, the rules it broke, and
    /// the scenes it left when it was held up or stuck.
    Readings {
        /// Print structured diagnostics.
        #[arg(long)]
        json: bool,
    },
    /// What a node holds its own work to and how it came out: the faults it
    /// outlived, the rules its work broke, and each comparison of one fact
    /// kept in two places. This machine's in full, or another's.
    Checks {
        /// The machine whose checks are told in full.
        machine: Option<String>,
        /// One line for every machine this computer knows.
        #[arg(long, conflicts_with = "machine")]
        all: bool,
        /// Print structured checks.
        #[arg(long)]
        json: bool,
    },
}

pub fn run(command: Doctor) -> anyhow::Result<()> {
    let (call, json) = match command {
        Doctor::Report { out } => return report(out.as_deref()),
        Doctor::Run { machine, json } => return run_check(machine, json),
        Doctor::ExportConversation { conversation, dir, to } => {
            let exported = fastctx_node::export_conversation(&dir, &conversation, to.as_deref())?;
            println!("{}", exported.bundle.display());
            println!("fingerprint {}", exported.fingerprint);
            if let Some(release) = &exported.release {
                println!("released {}", release.display());
            }
            return Ok(());
        }
        Doctor::ReleaseConversation { conversation, fingerprint, dir } => {
            let kept = fastctx_node::release_conversation(&dir, &conversation, &fingerprint)?;
            println!("{}", kept.display());
            return Ok(());
        }
        Doctor::ConversationImports { dir, json } => {
            let imports = fastctx_node::conversation_imports(&dir)?;
            if json {
                println!("{}", serde_json::to_string(&imports)?);
            } else if imports.is_empty() {
                println!("No conversation imports.");
            } else {
                for import in imports {
                    println!(
                        "{}: {}{}{}",
                        import.conversation,
                        import.state,
                        import.from.map(|from| format!(" from {from}")).unwrap_or_default(),
                        import.reason.map(|reason| format!(" — {reason}")).unwrap_or_default()
                    );
                    if let Some(fingerprint) = import.fingerprint {
                        println!("  fingerprint {fingerprint}");
                    }
                    if let Some(archive) = import.archive {
                        println!("  {}", archive.display());
                    }
                }
            }
            return Ok(());
        }
        Doctor::Checks { machine, all, json } => return crate::checks::run(machine, all, json),
        Doctor::Calls { json, after } => (fastctx_types::Call::DoctorCalls { after }, json),
        Doctor::Readings { json } => (fastctx_types::Call::DoctorReadings, json),
    };
    let world = fastctx_types::layout::WorldDir::under(&fastctx_platform::fastctx_root()?);
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    let reply = runtime.block_on(async {
        let mut client = fastctx_client::Client::connect(&world, fastctx_client::command_peer()?).await?;
        Ok::<_, anyhow::Error>(client.call(call).await?)
    })?;
    match reply {
        fastctx_types::Reply::DoctorCalls { calls, partial, next } => {
            if partial {
                eprintln!(
                    "Diagnostic snapshot is incomplete; only the obtained calls and wait descriptions are shown. Next call ID: {next:?}"
                );
            }
            calls_out(calls, json, partial)
        }
        fastctx_types::Reply::DoctorReadings { readings, health, scenes } => {
            readings_out(&readings, &health, &scenes, json)
        }
        _ => anyhow::bail!("the node returned no diagnostics"),
    }
}

fn report(path: Option<&std::path::Path>) -> anyhow::Result<()> {
    let world = fastctx_client::World::here()?;
    let snapshot = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(fastctx_client::diagnostics::report(&world));
    if let Some(path) = path {
        fastctx_client::diagnostics::save(&snapshot, path)?;
        println!("Saved a local report to {}", path.display());
    } else {
        println!("{}", serde_json::to_string_pretty(&snapshot)?);
    }
    Ok(())
}

fn run_check(machine: Option<fastctx_types::MachineName>, json: bool) -> anyhow::Result<()> {
    let report = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(fastctx_install::check_run::from_cli(machine))?;
    if json {
        println!("{}", serde_json::to_string(&report)?);
    }
    if let Some(problem) = report.problem {
        anyhow::bail!("run check stopped at {:?}: {problem}", report.stage);
    }
    if !json {
        let target = report.target.expect("verified location");
        let version = report.server.as_deref().unwrap_or("unknown version");
        println!("MCP fastctx {version} offered run. {target} confirmed execution in {} ms.", report.elapsed_ms);
    }
    Ok(())
}

fn calls_out(calls: Vec<fastctx_types::stats::CallWork>, json: bool, partial: bool) -> anyhow::Result<()> {
    use fastctx_types::call_diagnostics::{Class, Summary};
    if json {
        println!("{}", serde_json::to_string(&calls)?);
    } else if calls.is_empty() && !partial {
        println!("No calls in progress.");
    } else {
        let class = |call: &fastctx_types::stats::CallWork| {
            call.class.unwrap_or(if call.within.is_some() { Class::Request } else { Class::Unknown })
        };
        let mut summary = Summary::default();
        for call in &calls {
            summary.record(class(call), call.seconds, call.overdue);
        }
        calls_summary(summary);
        for call in calls.iter().filter(|call| class(call) != Class::Subscription || call.overdue) {
            let term = match call.within {
                Some(within) if call.overdue => format!(", overdue past its {within} s"),
                Some(within) => format!(" of its {within} s"),
                None => ", no total deadline".to_string(),
            };
            println!(
                "{} {} ({}, {}) for {} from {}: {}, {} s{term}, {}{}",
                call.id,
                call.kind,
                class(call).name(),
                call.pool,
                call.account,
                call.machine,
                call.phase,
                call.seconds,
                call.waiting,
                call.conversation.as_ref().map(|id| format!(" ({id})")).unwrap_or_default()
            );
        }
    }
    Ok(())
}

fn calls_summary(summary: fastctx_types::call_diagnostics::Summary) {
    println!("Calls still open (age buckets: <1m, 1–5m, 5m–1h, 1h–1d, >=1d):");
    for (class, ages) in summary.groups() {
        println!(
            "  {}: {}, oldest {} s, ages {:?}, {} overdue",
            class.name(),
            ages.count,
            ages.oldest_seconds,
            ages.buckets,
            ages.overdue
        );
    }
}

/// What work cost since the node started, the costliest first: the time its
/// tasks held a thread, the time it blocked, the bytes it read from files,
/// its reads of the database, and its writes of it with how many of them
/// waited for the disk.
fn costs_out(readings: &fastctx_types::readings::Readings) {
    const SHOWN: usize = 20;
    let mut costs: std::collections::BTreeMap<&str, [u64; 6]> = std::collections::BTreeMap::new();
    for count in &readings.counts {
        let Some(named) = count.name.strip_prefix("cost.") else { continue };
        let Some((what, measure)) = named.rsplit_once('.') else { continue };
        let slot = match measure {
            "task_us" => 0,
            "blocking_us" => 1,
            "read_bytes" => 2,
            "database_reads" => 3,
            "database_writes" => 4,
            "disk_waits" => 5,
            _ => continue,
        };
        costs.entry(what).or_default()[slot] = count.value;
    }
    if costs.is_empty() {
        return;
    }
    let mut costs: Vec<_> = costs.into_iter().collect();
    costs.sort_by_key(|(_, [task, blocking, ..])| std::cmp::Reverse(task + blocking));
    println!(
        "What work cost, the costliest first (on task threads, blocking, read from files, database reads, \
         database writes and those of them that waited for the disk):"
    );
    for (what, [task, blocking, read, reads, writes, waits]) in costs.iter().take(SHOWN) {
        println!(
            "  {what}: {:.1} s, {:.1} s, {:.1} MiB, {reads}, {writes} ({waits})",
            *task as f64 / 1e6,
            *blocking as f64 / 1e6,
            *read as f64 / (1024.0 * 1024.0)
        );
    }
    if costs.len() > SHOWN {
        println!("  and {} more (--json lists them all)", costs.len() - SHOWN);
    }
}

fn readings_out(
    readings: &fastctx_types::readings::Readings,
    health: &fastctx_types::health::Health,
    scenes: &[String],
    json: bool,
) -> anyhow::Result<()> {
    if json {
        let all = serde_json::json!({ "health": health, "readings": readings, "scenes": scenes });
        println!("{}", serde_json::to_string(&all)?);
        return Ok(());
    }
    let mut said = vec![if health.busy { "busy".to_string() } else { "not busy".to_string() }];
    if health.held_up_ms > 0 {
        said.push(format!("work waited up to {} ms for a thread in the last minute", health.held_up_ms));
    }
    if health.stuck > 0 {
        said.push(format!("{} stuck", health.stuck));
    }
    if let Some(near) = &health.near {
        said.push(format!("{} is {}% used", near.bound, near.used));
    }
    println!("Health: {}.", said.join("; "));
    if let Some(calls) = health.calls {
        calls_summary(calls);
    }
    println!("Rules broken since the node started: {}.", readings.violations_total);
    for violation in &readings.violations {
        println!(
            "  {} at {}: {} times, worst {} ms, last {}{}",
            violation.kind,
            violation.place,
            violation.count,
            violation.worst_ms,
            violation.last,
            if violation.doing.is_empty() { String::new() } else { format!(", doing {}", violation.doing) }
        );
    }
    if !readings.timings.is_empty() {
        println!("Timings (median, 99th percentile, longest, in milliseconds):");
        for timing in &readings.timings {
            println!(
                "  {}: {} times, {:.1}, {:.1}, {:.1}",
                timing.name,
                timing.count,
                timing.p50_us as f64 / 1000.0,
                timing.p99_us as f64 / 1000.0,
                timing.max_us as f64 / 1000.0
            );
        }
    }
    costs_out(readings);
    if !readings.counts.is_empty() || !readings.levels.is_empty() {
        println!("Counts and levels:");
        for count in readings.counts.iter().filter(|count| !count.name.starts_with("cost.")) {
            println!("  {}: {}", count.name, count.value);
        }
        for level in &readings.levels {
            println!("  {}: {}", level.name, level.value);
        }
    }
    if scenes.is_empty() {
        println!("No scenes left.");
    } else {
        println!("Scenes left:");
        for scene in scenes {
            println!("  {scene}");
        }
    }
    Ok(())
}
