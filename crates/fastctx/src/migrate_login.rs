//! One login at a time. The network control path carries only a request
//! and progress. Bulk data travels directly or in a private offline packet.
mod coordinator;
mod follow;
use clap::{Args, Subcommand};
#[cfg(target_os = "linux")]
use fastctx_types::AgentName;
use fastctx_types::MachineName;
use std::path::PathBuf;

#[derive(Args)]
pub struct Select {
    /// codex or claude.
    #[arg(long, value_parser=["codex","claude"])]
    agent: String,
    /// Absolute directory of this one login as shown by fastctx logins.
    #[arg(long)]
    home: PathBuf,
    /// Registered machine of the same owner, on this network.
    #[arg(long)]
    to: MachineName,
}

#[derive(Subcommand)]
pub enum Command {
    /// From a third computer: check both Linux endpoints, then instruct
    /// them to drain, transfer directly, activate and retire the original.
    /// No SSH, port forwarding, interactive prompts or relay fallback.
    Move {
        #[command(flatten)]
        select: Select,
        #[arg(long)]
        from: MachineName,
        /// Never send login files through a proxy or the hub (the default).
        #[arg(long)]
        direct: bool,
        /// Select a specific source address already registered for direct use.
        #[arg(long)]
        address: Option<std::net::SocketAddr>,
        /// Check permissions, programs, idle state and direct reachability only.
        #[arg(long, conflicts_with = "yes", required_unless_present = "yes")]
        check: bool,
        /// Wait up to SECONDS for both receipts. Stopping the wait does not cancel.
        #[arg(long,requires="yes",value_name="SECONDS",value_parser=clap::value_parser!(u64).range(1..=86400))]
        wait: Option<u64>,
        /// Start the checked operation. The terminal can disconnect afterwards.
        #[arg(long, required_unless_present = "check")]
        yes: bool,
    },
    /// Show progress or retry a handoff from the owner's third computer.
    /// Cancel is allowed only before the destination commits to install.
    Progress {
        machine: MachineName,
        operation: String,
        /// Observe an existing transfer across short service interruptions.
        #[arg(long,value_name="SECONDS",conflicts_with_all=["retry","cancel","yes"],value_parser=clap::value_parser!(u64).range(1..=86400))]
        wait: Option<u64>,
        #[arg(long, requires = "yes", conflicts_with = "cancel")]
        retry: bool,
        #[arg(long, requires = "yes")]
        cancel: bool,
        #[arg(long)]
        yes: bool,
    },
    /// Inspect the retired host's remaining file count and storage roles.
    /// With --yes, reassign only the roles still pointing at the source.
    /// No unrelated files or other device preferences are moved.
    Storage {
        /// The computer that has accepted this login.
        machine: MachineName,
        /// Completed operation, as returned by move.
        operation: String,
        #[arg(long, conflicts_with = "yes", required_unless_present = "yes")]
        check: bool,
        /// The storage version returned by --check.
        #[arg(long, requires = "yes")]
        expected: Option<u64>,
        #[arg(long, requires = "expected", required_unless_present = "check")]
        yes: bool,
    },
    /// Inspect one stopped login. No offer or transfer is created.
    Plan(Select),
    /// Create a private packet and fence the stopped source until finish.
    /// Contains private sign-in data. Keep this packet until finish.
    Export {
        #[command(flatten)]
        select: Select,
        /// New absolute path under an operator-only directory (0700).
        #[arg(long, value_parser=crate::paths::parser())]
        out: PathBuf,
        #[arg(long, required = true)]
        yes: bool,
    },
    /// Verify a packet on the stopped destination. Use --yes instead of
    /// --check to install in a fresh home, committing to receive it.
    Import {
        #[arg(long)]
        from: MachineName,
        #[arg(value_parser=crate::paths::parser())]
        packet: PathBuf,
        #[arg(long, required_unless_present = "yes", conflicts_with = "yes")]
        check: bool,
        #[arg(long, required_unless_present = "check")]
        yes: bool,
    },
    /// Reissue the fenced offer or resume an interrupted offline install.
    Resume {
        #[arg(long, required = true)]
        yes: bool,
    },
    /// On the restarted destination: verify imported records, accept the
    /// history and current grants, and issue a signed receipt. Safe to retry.
    Activate {
        operation: String,
        #[arg(long, required = true)]
        yes: bool,
    },
    /// Permanently refuse an offer BEFORE install, on the stopped target.
    /// This returns a signed cancellation receipt for the source.
    Decline {
        #[arg(long)]
        from: MachineName,
        /// The offer.json from the packet or source journal.
        #[arg(value_parser=crate::paths::parser())]
        offer: PathBuf,
        #[arg(long, required = true)]
        yes: bool,
    },
    /// On the stopped source: retire just this login after acceptance,
    /// or release the fence unchanged after a signed refusal.
    Finish {
        operation: String,
        #[arg(value_parser=crate::paths::parser())]
        receipt: PathBuf,
        #[arg(long, required = true)]
        yes: bool,
    },
    /// Local operations, offline locks and paths to signed receipts.
    Status { operation: Option<String> },
}

#[cfg(target_os = "linux")]
pub(crate) fn idle(dir: &std::path::Path, agent: &str, default: bool) -> anyhow::Result<()> {
    use std::os::unix::fs::MetadataExt;
    let uid = std::fs::metadata("/proc/self")?.uid();
    let processes = crate::move_login::occupants::for_transfer(dir, agent, default, uid);
    anyhow::ensure!(
        processes.is_empty(),
        "stop processes using the login and retry: {:?}",
        processes.iter().map(|p| p.pid).take(16).collect::<Vec<_>>()
    );
    Ok(())
}

pub fn run(command: Command) -> anyhow::Result<()> {
    use fastctx_types::login_migration::Command as Request;
    let command = match command {
        Command::Move { select, from, address, check, yes, wait, .. } if check != yes => {
            return coordinator::start(select, from, address, yes, wait.unwrap_or_default());
        }
        Command::Storage { machine, operation, check, yes, expected } if check != yes => {
            anyhow::ensure!(fastctx_net::login_transfer::valid_operation(&operation), "invalid login transfer id");
            return coordinator::command(machine, Request::Storage { operation, expected });
        }
        Command::Progress { machine, operation, retry, cancel, yes, wait } => {
            anyhow::ensure!(fastctx_net::login_transfer::valid_operation(&operation), "invalid login transfer id");
            if let Some(seconds) = wait {
                return follow::one(&machine, &operation, seconds);
            }
            let request = match (retry, cancel, yes) {
                (true, false, true) => Request::Retry { operation },
                (false, true, true) => Request::Cancel { operation },
                (false, false, false) => Request::Progress { operation },
                _ => anyhow::bail!("use --yes only with --retry or --cancel"),
            };
            return coordinator::command(machine, request);
        }
        other => other,
    };
    #[cfg(not(target_os = "linux"))]
    {
        let _ = command;
        anyhow::bail!("login migration is available on Linux only")
    }
    #[cfg(target_os = "linux")]
    {
        use fastctx_node::login_transfer as transfer;
        crate::move_login::linux::outside_fastctx()?;
        let choose = |select: Select| -> anyhow::Result<transfer::Selection> {
            Ok(transfer::Selection { agent: select.agent.parse::<AgentName>()?, home: select.home, to: select.to })
        };
        let result = match command {
            Command::Plan(select) => transfer::plan(choose(select)?, &idle)?,
            Command::Export { select, out, yes: true } => transfer::export(choose(select)?, &out, &idle)?,
            Command::Import { from, packet, check, yes } if check != yes => transfer::import(&from, &packet, check)?,
            Command::Resume { yes: true } => transfer::resume()?,
            Command::Activate { operation, yes: true } => {
                let (reply, _) = crate::ask::call(fastctx_types::Call::AcceptLogin { operation: operation.clone() })?;
                anyhow::ensure!(matches!(reply, fastctx_types::Reply::Done), "unexpected reply from the local node");
                transfer::status(Some(&operation))?
            }
            Command::Decline { from, offer, yes: true } => transfer::decline(&from, &offer)?,
            Command::Finish { operation, receipt, yes: true } => transfer::finish(&operation, &receipt, &idle)?,
            Command::Status { operation } => transfer::status(operation.as_deref())?,
            _ => anyhow::bail!("confirm with --yes"),
        };
        println!("{}", serde_json::to_string_pretty(&result)?);
        Ok(())
    }
}
