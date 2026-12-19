//! `fastctx apply` and `fastctx unapply`: the World's tools in the sessions
//! the user opens on this machine (`fastctx_install::apply`).

use std::path::{Path, PathBuf};

use anyhow::bail;
use clap::Args;
use clap::builder::{PossibleValuesParser, TypedValueParser};
use fastctx_install::agents::{self, Agent};
use fastctx_install::apply::{self, Hosts, Places, Report};
use fastctx_install::codex::Approval;
use fastctx_types::access::Written;
use fastctx_types::logins::ChangeEnd;
use fastctx_types::{Call, Reply};

mod homes;
mod preview;
mod remove;

/// What `--target` selects: Codex, Claude Code, or one of the agents
/// connected through their configuration alone (`fastctx_install::agents`).
#[derive(Clone, Copy)]
pub enum Target {
    Codex,
    Claude,
    Other(&'static Agent),
}

/// The words `--target` takes: `codex`, `claude` and each other agent's name.
fn targets() -> impl TypedValueParser<Value = Target> {
    let names = ["codex", "claude"].into_iter().chain(agents::all().iter().map(|agent| agent.name));
    PossibleValuesParser::new(names).try_map(|name| match name.as_str() {
        "codex" => Ok(Target::Codex),
        "claude" => Ok(Target::Claude),
        other => agents::find(other).map(Target::Other).ok_or(format!("no agent is named {other}")),
    })
}

/// The agents besides Codex and Claude Code whose logins the workbench opens
/// in.
const WORKBENCH_OTHERS: &[&str] = &["antigravity"];

#[derive(Args)]
pub struct ApplyArgs {
    #[command(flatten)]
    homes: homes::Homes,
    /// Raise Codex's tool_output_token_limit when it is set lower than the
    /// World's answers need. It is shared by every tool, so it is not raised
    /// without this.
    #[arg(long)]
    raise_output_limit: bool,
    /// Rewrite what the World put in that was changed since as this fastctx
    /// writes it: Codex's mcp_servers.fastctx entry and native tool settings,
    /// Claude Code's limits and denied tools, and the fastctx block in
    /// AGENTS.md or CLAUDE.md; the rest of each file stays as it is.
    #[arg(long)]
    take_back: bool,
    /// Open the workbench in the login too, by this machine's node: Fastctx
    /// then starts and drives conversations with it, reads its limits and
    /// asks its models.
    #[arg(long)]
    workbench: bool,
    /// Preview the files, commands and permissions without making changes.
    #[arg(long)]
    dry_run: bool,
}

#[derive(Args)]
pub struct UnapplyArgs {
    #[command(flatten)]
    homes: homes::Homes,
    /// Show what will be restored and what will be left in place.
    #[arg(long)]
    dry_run: bool,
}

/// Opens the workbench in each of `homes` by this machine's node, which
/// writes what it needs there and keeps it open.
fn open_workbench(homes: &[(&str, PathBuf)], raise_output_limit: bool, take_back: bool) -> anyhow::Result<()> {
    let machine = here()?;
    for (agent, dir) in homes {
        change_login(&machine, agent, dir, true, raise_output_limit, take_back, Some(true))
            .map_err(|error| anyhow::anyhow!("opening the workbench in {}: {error}", shown(dir)))?;
        println!("The workbench is open in {}.", shown(dir));
    }
    Ok(())
}

/// This machine, as its node names it.
fn here() -> anyhow::Result<Written> {
    let world = fastctx_types::layout::WorldDir::under(&fastctx_platform::fastctx_root()?);
    let client = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(fastctx_client::Client::connect_or_start(&world, fastctx_client::command_peer()?))?;
    let machine = client.machine;
    Ok(Written { name: machine, hub: None })
}

/// Asks this machine's node to put the World's tools into the login `dir`
/// of `agent` (`into`) or take them out, as the app asks it; with
/// `workbench`, opening or closing the workbench in it too.
fn change_login(
    machine: &Written,
    agent: &str,
    dir: &Path,
    into: bool,
    raise_output_limit: bool,
    take_back: bool,
    workbench: Option<bool>,
) -> anyhow::Result<()> {
    let call = Call::ChangeAgentLogin {
        machine: machine.clone(),
        agent: agent.parse()?,
        dir: dir.to_path_buf(),
        into,
        raise_output_limit,
        take_back,
        expected: None,
        workbench,
    };
    match crate::ask::call(call)?.0 {
        Reply::AgentLoginChanged(change) => match change.end {
            Some(ChangeEnd::Done { kept, leftovers, workbench: effective, .. }) => {
                for leftover in leftovers {
                    eprintln!("could not clear: {leftover}");
                }
                for item in kept {
                    println!("left {}: {}", item.location, item.reason);
                }
                for step in change.steps {
                    if let fastctx_types::logins::StepState::Failed { reason } = step.state {
                        let state = match effective.or(workbench) {
                            Some(true) => "The workbench is open.",
                            Some(false) => "The workbench is closed.",
                            None => "Settings were saved.",
                        };
                        bail!("{state} The host check failed. {reason}");
                    }
                    if let fastctx_types::logins::Step::Files { changed } = step.step {
                        for file in changed {
                            println!("changed {}", shown(&file));
                        }
                    }
                }
                Ok(())
            }
            Some(ChangeEnd::Failed { reason, .. }) => bail!("{reason}"),
            None => bail!("the node did not say how it ended"),
        },
        other => bail!("the node answered {other:?}"),
    }
}

pub fn apply(args: ApplyArgs) -> anyhow::Result<()> {
    let places = Places::here()?;
    let others = args.homes.others()?;
    if args.workbench
        && let Some((agent, _)) = others.iter().find(|(agent, _)| !WORKBENCH_OTHERS.contains(&agent.name))
    {
        bail!("the workbench opens in logins of Codex, Claude Code and Antigravity, not of {}", agent.title);
    }
    let approval = if args.raise_output_limit { Approval::RaiseOutputLimit } else { Approval::Require };
    let edits = if args.take_back { apply::Edits::TakeBack } else { apply::Edits::Keep };
    if args.dry_run {
        return preview::show(&places, &args.homes, true, args.workbench, args.take_back);
    }
    let mut errors = Vec::new();
    let mut applied = Hosts { codex: false, claude: false };
    let mut homes = Vec::new();
    for (places, hosts) in args.homes.places(&places, true)? {
        applied.codex |= hosts.codex;
        applied.claude |= hosts.claude;
        if hosts.codex {
            homes.push(("codex", places.codex_home.clone()));
        }
        if hosts.claude {
            homes.push(("claude", places.claude_home.clone()));
        }
        let report = match apply::apply_reporting(&places, hosts, approval, edits, None) {
            Ok(report) => report,
            Err(apply::Error::Edit(fastctx_install::Error::TokenLimitApproval { location, current, requested })) => {
                errors.push(format!(
                    "{} is {current}, and the World's answers need {requested}. It is the \
                     limit for every tool in Codex: repeat this command with --raise-output-limit to raise it",
                    shown(std::path::Path::new(&location))
                ));
                continue;
            }
            Err(error) => {
                errors.push(error.to_string());
                continue;
            }
        };
        say(&report);
        if report.tools.iter().any(|check| check.result.is_err()) {
            errors.push("Configuration was committed and recorded, but native tool verification did not pass; see the checks above".into());
        }
        if report.changed.is_empty() && report.commands.is_empty() {
            println!("Already in place.");
        }
    }
    for (agent, home) in &others {
        match apply::agent_apply_expecting(&places, agent, home, args.take_back, None, None) {
            Ok(report) => {
                say(&report);
                if report.changed.is_empty() && report.commands.is_empty() {
                    println!("{}: already in place in {}.", agent.title, shown(home));
                }
                homes.push((agent.name, home.clone()));
            }
            Err(error) => errors.push(format!("{} in {}: {error}", agent.title, shown(home))),
        }
    }
    if !errors.is_empty() {
        bail!("{}", errors.join("\n"));
    }
    if args.workbench {
        open_workbench(&homes, args.raise_output_limit, args.take_back)?;
    }
    // Codex reads its configuration when a session starts. Claude Code
    // rereads its permissions at once, but loads plugins only at the start.
    if applied.codex {
        println!(
            "Codex sessions opened from now on have the World's tools; those open now keep what they started with."
        );
    }
    if applied.claude {
        println!("Reopen Claude Code to load run. The shell restriction can already affect open sessions.");
    }
    if !others.is_empty() {
        println!("Reopen {} to load run.", titles(&others));
    }
    println!("Check the MCP endpoint and a real command with fastctx doctor run [MACHINE].");
    Ok(())
}

/// The titles of the agents among `homes`, each once.
fn titles(homes: &[(&'static Agent, PathBuf)]) -> String {
    let mut titles: Vec<&str> = Vec::new();
    for (agent, _) in homes {
        if !titles.contains(&agent.title) {
            titles.push(agent.title);
        }
    }
    titles.join(", ")
}

pub fn unapply(args: UnapplyArgs) -> anyhow::Result<()> {
    let places = Places::here()?;
    if args.dry_run {
        return preview::show(&places, &args.homes, false, false, false);
    }
    remove::selected(&places, &args.homes)
}

/// The hosts asked for, or, for an apply, those installed here; an unapply
/// takes out whatever its record names.
fn hosts(places: &Places, apply: bool) -> anyhow::Result<Hosts> {
    if !apply {
        return Ok(Hosts { codex: true, claude: true });
    }
    let present = Hosts::present(places);
    if !present.codex {
        println!("Codex: {} does not exist; skipped.", places.codex_home.display());
    }
    if !present.claude {
        println!("Claude Code: the claude command is not on PATH; skipped.");
    }
    if !present.codex && !present.claude {
        bail!("neither Codex nor Claude Code is installed here");
    }
    Ok(present)
}

fn say(report: &Report) {
    for message in &report.messages {
        println!("{message}");
    }
    for manifest in &report.preserved {
        println!("preserved file versions: {}", shown(manifest));
    }
    for command in &report.commands {
        println!("ran {command}");
    }
    for path in &report.changed {
        println!("changed {}", shown(path));
    }
    for notice in &report.notices {
        println!("left {}: {}", notice.location, notice.reason);
    }
    for leftover in &report.leftovers {
        println!("could not clear: {}", leftover.replace(r"\\?\", ""));
    }
    for check in &report.tools {
        match &check.result {
            Ok(()) => println!("{}: verified {}", check.host, check.scope),
            Err(reason) => println!("{}: not verified ({}): {reason}", check.host, check.scope),
        }
    }
}

/// A path as the user would write it, without Windows' verbatim prefix.
fn shown(path: &std::path::Path) -> String {
    let text = path.display().to_string();
    text.strip_prefix(r"\\?\").map(str::to_string).unwrap_or(text)
}
