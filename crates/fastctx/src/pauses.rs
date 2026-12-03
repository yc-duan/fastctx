//! `fastctx pause` and `fastctx unpause`: a holder of a machine pauses an
//! account's use of one of its agents' logins, or the machine's own use of
//! it, or lets such a pause go. What is for a paused account waits, and goes
//! on once the pause is let go.

use clap::Args;
use fastctx_types::access::HubAccount;
use fastctx_types::risk::{PauseAsk, PauseState, Subject};
use fastctx_types::{AccountName, AgentName, Call, HubName, MachineName, Reply};

#[derive(Args)]
pub struct PauseArgs {
    /// The machine the login is on.
    machine: MachineName,
    /// The agent: codex or claude.
    #[arg(long)]
    agent: AgentName,
    /// The login's directory on that machine, as `fastctx logins` lists it.
    #[arg(long)]
    home: std::path::PathBuf,
    /// The account whose use of the login is paused or let go.
    #[arg(long, required_unless_present = "here", conflicts_with = "here")]
    account: Option<AccountName>,
    /// The machine's own use of the login instead of an account's.
    #[arg(long)]
    here: bool,
    /// The holder of the machine to ask as, an account logged in on this
    /// computer: the machine's owner where it is logged in here.
    #[arg(long)]
    by: Option<AccountName>,
    /// The network, where this computer is on several.
    #[arg(long)]
    hub: Option<HubName>,
    /// Letting go: the version of the pause, as the pause said it.
    #[arg(long)]
    version: Option<u64>,
}

pub fn pause(args: PauseArgs) -> anyhow::Result<()> {
    asked(args, true)
}

pub fn unpause(args: PauseArgs) -> anyhow::Result<()> {
    asked(args, false)
}

fn asked(args: PauseArgs, pause: bool) -> anyhow::Result<()> {
    let Reply::Accounts(reply) = crate::ask::call(Call::Accounts)?.0 else {
        anyhow::bail!("the node answered something else")
    };
    let hubs: Vec<_> = reply.hubs.iter().filter(|seen| args.hub.as_ref().is_none_or(|hub| seen.name == *hub)).collect();
    let [seen] = hubs.as_slice() else {
        anyhow::bail!("this computer is on {} networks; name one with --hub", hubs.len());
    };
    let by = crate::world::account_or_owner(Some(&seen.name), args.by.clone(), Some(&args.machine))?;
    let subject = match &args.account {
        Some(account) => Subject::Account { hub: seen.hub.clone(), account: account.clone(), opened: None },
        None => Subject::Here,
    };
    // The asking's name: given again, it is done once.
    let op = format!("cli-{}-{}", std::process::id(), jiff::Timestamp::now().as_nanosecond());
    let call = Call::RiskPause {
        machine: args.machine.clone().into(),
        agent: args.agent.clone(),
        dir: args.home.clone(),
        by: HubAccount { hub: seen.hub.clone(), account: by },
        ask: PauseAsk { subject, pause, version: args.version, op, as_seen: false },
    };
    let Reply::RiskPauses { pauses } = crate::ask::call(call)?.0 else {
        anyhow::bail!("the node answered something else")
    };
    if pauses.is_empty() {
        println!("nobody's use of the {} login {} on {} is paused", args.agent, args.home.display(), args.machine);
    }
    for state in &pauses {
        println!("{}", told(state));
    }
    Ok(())
}

/// How a subject's use of the login stands, in a line.
fn told(state: &PauseState) -> String {
    let whose = match &state.subject {
        Subject::Account { account, .. } => format!("{account}'s use"),
        Subject::Here => "this machine's own use".to_string(),
    };
    let how = if state.paused { "paused" } else { "let go" };
    format!("{whose}: {how} since {} (version {})", state.since.strftime("%Y-%m-%d %H:%M:%S UTC"), state.version)
}
