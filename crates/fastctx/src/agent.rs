//! `fastctx agent`: the agents' logins on a machine, as the app's agent
//! pages keep them: looking for logins on a machine, listing a directory as
//! one, the folders looked in, a Codex login naming its conversations, a
//! Claude Code login's models, idle compaction, the plan shown for a login,
//! its limits now, its usage and its calls, resetting the week's usage, the
//! risk events of a login and whether it pauses by itself, Claude Code's
//! record that it runs the World's sessions without approvals, and signing
//! an Antigravity login in.

use std::path::PathBuf;

use clap::{Args, Subcommand};
use fastctx_types::access::Written;
use fastctx_types::accounts::{AccountChange, PlanLabel};
use fastctx_types::logins::FolderChange;
use fastctx_types::logins::idle::IdleCompaction;
use fastctx_types::logins::models::ModelChange;
use fastctx_types::usage_calls::UsageCallsQuery;
use fastctx_types::{AccountName, AgentName, Call, HubName, Reply, ResidentId};

#[derive(Args)]
pub struct AgentArgs {
    #[command(subcommand)]
    command: AgentCommand,
}

/// One login of an agent on a machine.
#[derive(Args)]
struct Login {
    /// The machine the login is on, `name.network` where a name is on more
    /// than one network.
    machine: Written,
    /// The agent: codex, claude or antigravity.
    #[arg(long)]
    agent: AgentName,
    /// The login's directory on that machine, as `fastctx logins` lists it.
    #[arg(long)]
    home: PathBuf,
}

/// The holder of the machine a change is asked as.
#[derive(Args)]
struct Holder {
    /// The account to ask as, logged in on this computer: the machine's
    /// owner where it is logged in here.
    #[arg(long = "as")]
    by: Option<AccountName>,
    /// The network, where this computer is on several.
    #[arg(long)]
    hub: Option<HubName>,
}

impl Holder {
    fn network(&self, machine: &Written) -> anyhow::Result<Option<HubName>> {
        if let (Some(explicit), Some(named)) = (&self.hub, &machine.hub) {
            anyhow::ensure!(explicit == named, "--hub {explicit} conflicts with the machine's network {named}");
        }
        Ok(machine.hub.clone().or_else(|| self.hub.clone()))
    }
}

#[derive(Subcommand)]
enum AgentCommand {
    /// The agent programs on a machine, or on every online machine.
    List { machine: Option<fastctx_types::access::Written> },
    /// An agent's login directory on a machine: list it, hide one the World
    /// found, or show it again.
    Home {
        machine: Written,
        #[arg(long)]
        agent: AgentName,
        dir: PathBuf,
        #[arg(value_parser = ["add", "hide", "show"])]
        change: String,
    },
    /// Whether a week the vendor cleared before its reset counts anew from
    /// then, for this login.
    ResetInPlace {
        #[command(flatten)]
        login: Login,
        #[arg(value_parser = ["on", "off"])]
        state: String,
    },
    /// Look for the agents' logins on a machine, or stop looking.
    Scan {
        machine: Written,
        #[arg(long)]
        stop: bool,
    },
    /// List a directory of a machine as one of its logins.
    Add {
        #[command(flatten)]
        login: Login,
    },
    /// A folder of a machine looked in for logins: look in it, stop, or
    /// forget it.
    Folder {
        machine: Written,
        dir: PathBuf,
        #[arg(value_parser = ["look", "stop", "forget"])]
        change: String,
    },
    /// Whether a Codex login names its conversations by itself.
    Titles {
        #[command(flatten)]
        login: Login,
        #[arg(value_parser = ["on", "off"])]
        state: String,
    },
    /// The models a Claude Code login offers: add one, remove one, or its
    /// defaults again.
    Models {
        #[command(flatten)]
        login: Login,
        #[arg(long, conflicts_with_all = ["remove", "reset"])]
        add: Option<String>,
        #[arg(long, conflicts_with = "reset")]
        remove: Option<String>,
        #[arg(long)]
        reset: bool,
        /// Ask the installed Claude Code to refresh models for this workbench login.
        #[arg(long, conflicts_with_all = ["add", "remove", "reset"])]
        refresh: bool,
    },
    /// A login's compaction of idle conversations, for the account asking:
    /// on or off, after how many minutes, from how many tokens of context;
    /// what is not given stays as it was set.
    Idle {
        #[command(flatten)]
        login: Login,
        #[arg(long, conflicts_with = "off")]
        on: bool,
        #[arg(long)]
        off: bool,
        #[arg(long, value_name = "MINUTES")]
        after: Option<u32>,
        #[arg(long, value_name = "TOKENS")]
        min_tokens: Option<u64>,
    },
    /// The plan shown for a login that names none, such as a long-lived
    /// token: ultra, max, pro, free, or none. The network's super
    /// administrator's.
    Plan {
        #[command(flatten)]
        login: Login,
        #[arg(value_parser = ["ultra", "max", "pro", "free", "none"])]
        plan: String,
        #[command(flatten)]
        holder: Holder,
    },
    /// Its limits, as its vendor reads them now.
    Limits {
        #[command(flatten)]
        login: Login,
    },
    /// Signs an Antigravity login in with its own program: `begin` prints
    /// the link to open in any browser and the attempt it begins; `finish`
    /// hands back the code the page shows, or the address the browser landed
    /// on, read from standard input; `cancel` ends a sign-in that waits.
    SignIn {
        #[command(flatten)]
        login: Login,
        #[arg(value_parser = ["begin", "finish", "cancel"])]
        step: String,
        /// The attempt `begin` printed: a finish or cancel for it never
        /// reaches a later one. Without it, whichever waits.
        #[arg(long)]
        attempt: Option<String>,
    },
    /// Its usage, by day and by model.
    Usage {
        #[command(flatten)]
        login: Login,
        /// Omit redundant raw readings, as the usage chart does.
        #[arg(long)]
        lean: bool,
        /// Request an initial history digest or reuse a previously saved prefix.
        #[arg(long, value_name="DIGEST",num_args=0..=1,require_equals=true,default_missing_value="")]
        history: Option<String>,
    },
    /// Its calls, the newest first.
    Calls {
        #[command(flatten)]
        login: Login,
        /// Only those of this model.
        #[arg(long)]
        model: Option<String>,
        /// Only those of this conversation.
        #[arg(long)]
        conversation: Option<ResidentId>,
        /// Filter by the origin of the call.
        #[arg(long, value_parser=["main","agent","background"])]
        source: Option<String>,
        /// Filter by the observed outcome.
        #[arg(long,value_parser=["completed","failed","interrupted","held","unknown"])]
        outcome: Option<String>,
        /// Filter by host turn id.
        #[arg(long)]
        turn: Option<String>,
        /// Continue with a JSON cursor from the preceding response.
        #[arg(long, value_name="CURSOR", conflicts_with_all=["page","csv"])]
        before: Option<String>,
        /// Which page, from the newest; the first when not given.
        #[arg(long)]
        page: Option<u32>,
        /// How many on a page.
        #[arg(long)]
        size: Option<u32>,
        /// Export every matching call available in the last 30 days to a new CSV file.
        #[arg(long, value_name = "FILE", conflicts_with_all = ["page", "size"])]
        csv: Option<PathBuf>,
        /// Filter on an account (HUB-ID/ACCOUNT), or "machine" for local use.
        #[arg(long)]
        person: Option<String>,
        /// Include calls ending at or after this RFC 3339 instant.
        #[arg(long)]
        from: Option<jiff::Timestamp>,
        /// Include calls ending before this RFC 3339 instant.
        #[arg(long)]
        until: Option<jiff::Timestamp>,
    },
    /// Reset the week's usage of a login to a part of its week, in percent;
    /// or take a reset back by the id it was given.
    Reset {
        #[command(flatten)]
        login: Login,
        #[arg(long, value_name = "PERCENT", required_unless_present = "undo", conflicts_with = "undo")]
        to: Option<f64>,
        #[arg(long, value_name = "ID")]
        undo: Option<String>,
    },
    /// The risk events a login saw for the account asked as, and whether
    /// it pauses an account by itself: --auto on or off.
    Risk {
        #[command(flatten)]
        login: Login,
        #[arg(long, value_parser = ["on", "off"])]
        auto: Option<String>,
        #[command(flatten)]
        holder: Holder,
    },
    /// Claude Code's record, on a machine, that it may run the World's
    /// sessions without approvals (its bypass-permissions dialog accepted),
    /// as opening the workbench writes it; --withdraw takes it back.
    Consent {
        machine: Written,
        /// The Claude Code login's directory there, when not the default one.
        #[arg(long)]
        home: Option<PathBuf>,
        #[arg(long)]
        withdraw: bool,
    },
}

fn call_person(value: &str) -> anyhow::Result<fastctx_types::usage_calls::CallPerson> {
    let account = if value == "machine" {
        None
    } else {
        let (hub, name) = value.split_once('/').ok_or_else(|| anyhow::anyhow!("use HUB-ID/ACCOUNT or machine"))?;
        Some(fastctx_types::access::HubAccount {
            hub: hub.parse().map_err(anyhow::Error::msg)?,
            account: name.parse()?,
        })
    };
    Ok(fastctx_types::usage_calls::CallPerson { account, with_machine: false })
}

pub fn run(args: AgentArgs) -> anyhow::Result<()> {
    use AgentCommand as A;
    match args.command {
        A::List { machine } => crate::targets::ask_and_print(Call::Agents { machine, at_once: false }),
        A::Home { machine, agent, dir, change } => {
            use fastctx_types::agents::HomeChange;
            let change = match change.as_str() {
                "add" => HomeChange::Add { agent, dir },
                "hide" => HomeChange::Hide { agent, dir },
                _ => HomeChange::Show { agent, dir },
            };
            crate::targets::ask_and_print(Call::Homes { machine, change })
        }
        A::ResetInPlace { login, state } => changed(Call::SetAgentResetInPlace {
            machine: login.machine,
            agent: login.agent,
            dir: login.home,
            on: state == "on",
        }),
        A::Scan { machine, stop } => crate::targets::ask_and_print(Call::ScanAgents { machine, stop }),
        A::Add { login } => crate::targets::ask_and_print(Call::AddAgentLogin {
            machine: login.machine,
            agent: login.agent,
            dir: login.home,
        }),
        A::Folder { machine, dir, change } => {
            let change = match change.as_str() {
                "look" => FolderChange::Choose,
                "stop" => FolderChange::Stop,
                _ => FolderChange::Forget,
            };
            crate::targets::ask_and_print(Call::AgentFolder { machine, dir, change })
        }
        A::Titles { login, state } => changed(Call::SetAgentTitle {
            machine: login.machine,
            agent: login.agent,
            dir: login.home,
            on: state == "on",
        }),
        A::Models { login, refresh: true, .. } => {
            let listed = login_now(&login)?;
            anyhow::ensure!(
                login.agent.as_str() == "claude" && listed.workbench && listed.model_discovery.is_some(),
                "model discovery needs an active Claude Code workbench on an updated node"
            );
            let home = comparable(&login.home);
            let call = Call::ChangeAgentModels {
                machine: login.machine,
                agent: login.agent,
                dir: login.home,
                change: ModelChange::Refresh,
            };
            let Reply::MachineAgentLogins(record) = crate::ask::call(call)?.0 else {
                anyhow::bail!("expected the machine's logins")
            };
            let result = record
                .claude
                .listed
                .iter()
                .find(|l| comparable(&l.dir) == home)
                .and_then(|l| l.model_discovery.as_ref())
                .ok_or_else(|| anyhow::anyhow!("the login changed during discovery"))?;
            println!("{}", serde_json::to_string(result)?);
            anyhow::ensure!(
                result.issue.is_none() && result.last_success.is_some(),
                "Claude model discovery did not complete"
            );
            Ok(())
        }
        A::Models { login, add, remove, reset, .. } => {
            let change = match (add, remove) {
                (Some(model), _) => ModelChange::Add { model },
                (None, Some(model)) => ModelChange::Remove { model },
                (None, None) if reset => ModelChange::Reset,
                (None, None) => anyhow::bail!("say --add MODEL, --remove MODEL or --reset"),
            };
            changed(Call::ChangeAgentModels { machine: login.machine, agent: login.agent, dir: login.home, change })
        }
        A::Idle { login, on, off, after, min_tokens } => {
            if !on && !off && after.is_none() && min_tokens.is_none() {
                anyhow::bail!("say --on, --off, --after or --min-tokens");
            }
            let now = idle_now(&login)?;
            let setting = IdleCompaction {
                on: if on || off { on } else { now.on },
                after_minutes: after.unwrap_or(now.after_minutes),
                min_tokens: min_tokens.unwrap_or(now.min_tokens),
            };
            if let Some(problem) = setting.problem() {
                anyhow::bail!(problem);
            }
            changed(Call::SetIdleCompaction { machine: login.machine, agent: login.agent, dir: login.home, setting })
        }
        A::Plan { login, plan, holder } => {
            let seen = crate::targets::network(holder.network(&login.machine)?.as_ref())?;
            let by = crate::world::account_or_owner(Some(&seen.name), holder.by, Some(&login.machine.name))?;
            let (plan, ultra) = match plan.as_str() {
                "ultra" => (Some(PlanLabel::Max), true),
                "max" => (Some(PlanLabel::Max), false),
                "pro" => (Some(PlanLabel::Pro), false),
                "free" => (Some(PlanLabel::Free), false),
                _ => (None, false),
            };
            let change = AccountChange::Plan {
                machine: login.machine.name,
                agent: login.agent,
                home: Some(login.home),
                plan,
                ultra,
            };
            match crate::ask::call(Call::Account { hub: Some(seen.name), account: by, change })?.0 {
                Reply::Changed { .. } | Reply::Done => {
                    println!("set");
                    Ok(())
                }
                other => anyhow::bail!("the node answered something else: {other:?}"),
            }
        }
        A::Limits { login } => crate::targets::ask_and_print(Call::ReadAgentLimits {
            machine: login.machine,
            agent: login.agent,
            dir: login.home,
        }),
        A::SignIn { login, step, attempt } => sign_in(login, &step, attempt),
        A::Usage { login, lean, history } => crate::targets::ask_and_print(Call::AgentUsage {
            machine: login.machine,
            agent: login.agent,
            dir: login.home,
            lean,
            history,
        }),
        A::Calls {
            login,
            model,
            conversation,
            page,
            size,
            csv,
            person,
            from,
            until,
            source,
            outcome,
            turn,
            before,
        } => {
            let person = person.as_deref().map(call_person).transpose()?;
            if let (Some(from), Some(until)) = (from, until) {
                anyhow::ensure!(from < until, "--from must precede --until");
            }
            if let Some(size) = size {
                let most = fastctx_types::usage_calls::CALLS_MOST;
                anyhow::ensure!((1..=most).contains(&size), "--size must be between 1 and {most}");
            }
            let query = UsageCallsQuery {
                person,
                model,
                conversation,
                page,
                size,
                from,
                until,
                turn,
                source: source.map(|name| serde_json::from_value(serde_json::Value::String(name))).transpose()?,
                outcome: outcome.map(|name| serde_json::from_value(serde_json::Value::String(name))).transpose()?,
                before: before.as_deref().map(serde_json::from_str).transpose()?,
            };
            if let Some(path) = csv {
                let path = std::path::absolute(path)?;
                let world = fastctx_client::World::here()?;
                let total = tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(
                    fastctx_client::calls_csv::save(&world, login.machine, login.agent, login.home, query, &path),
                )?;
                println!("Exported {total} calls to {}", path.display());
                return Ok(());
            }
            crate::targets::ask_and_print(Call::AgentCalls {
                machine: login.machine,
                agent: login.agent,
                dir: login.home,
                query,
            })
        }
        A::Reset { login, to, undo } => {
            let (id, to_tenths) = match (to, undo) {
                (_, Some(id)) => (id, None),
                (Some(percent), None) => {
                    if !(0.0..=100.0).contains(&percent) {
                        anyhow::bail!("the part of the week is from 0 to 100 percent, not {percent}");
                    }
                    let tenths = (percent * 10.0).round() as u32;
                    // Each asking is a reset of its own; one taken back stays so.
                    (format!("cli-{}", jiff::Timestamp::now().as_nanosecond()), Some(tenths))
                }
                (None, None) => anyhow::bail!("say --to PERCENT or --undo ID"),
            };
            let call = Call::ResetAgentUsage {
                machine: login.machine,
                agent: login.agent,
                dir: login.home,
                id: id.clone(),
                to_tenths,
                week_end: None,
                holder: None,
            };
            crate::ask::call(call)?;
            match to_tenths {
                Some(_) => println!("reset {id}; take it back with --undo {id}"),
                None => println!("reset {id} is taken back"),
            }
            Ok(())
        }
        A::Risk { mut login, auto, holder } => {
            login.machine.hub = holder.network(&login.machine)?;
            let by = crate::targets::account(login.machine.hub.as_ref(), holder.by, Some(&login.machine.name))?;
            let call = match auto {
                Some(state) => Call::RiskAuto {
                    machine: login.machine,
                    agent: login.agent,
                    dir: login.home,
                    by,
                    off: state == "off",
                },
                None => Call::RiskEvents { machine: login.machine, agent: login.agent, dir: login.home, by },
            };
            crate::targets::ask_and_print(call)
        }
        A::Consent { machine, home, withdraw } => {
            match crate::ask::call(Call::ClaudeConsent { machine, accept: !withdraw, home })?.0 {
                Reply::ClaudeConsent { machine, accepted, changed } => {
                    let state = if accepted { "accepted" } else { "withdrawn" };
                    let news = if changed { "" } else { " (it already was)" };
                    println!("{machine}: {state}{news}");
                    Ok(())
                }
                other => anyhow::bail!("the node answered something else: {other:?}"),
            }
        }
    }
}

/// How the account asking compacts the idle conversations of `login` now:
/// as the machine lists the login, its defaults where it never set it.
fn idle_now(login: &Login) -> anyhow::Result<IdleCompaction> {
    Ok(login_now(login)?.idle_compaction.unwrap_or_default())
}

fn login_now(login: &Login) -> anyhow::Result<fastctx_types::logins::Login> {
    use fastctx_types::logins::{MachineLogins, MachineLoginsHeard};
    let call = Call::AgentLogins { machine: Some(login.machine.clone()), at_once: false };
    let machines: Vec<MachineLogins> = match crate::ask::call(call)?.0 {
        Reply::AgentLogins(world) => world
            .machines
            .into_iter()
            .filter_map(|heard| match heard {
                MachineLoginsHeard::Answered { logins, .. } => Some(*logins),
                _ => None,
            })
            .collect(),
        Reply::MachineAgentLogins(one) => vec![*one],
        other => anyhow::bail!("the node answered something else: {other:?}"),
    };
    let home = comparable(&login.home);
    let listed = machines
        .iter()
        .filter_map(|machine| machine.of(login.agent.as_str()))
        .flat_map(|logins| &logins.listed)
        .find(|listed| comparable(&listed.dir) == home)
        .ok_or_else(|| {
            anyhow::anyhow!("{} lists no {} login at {}", login.machine, login.agent, login.home.display())
        })?;
    Ok(listed.clone())
}

/// A login's directory as two writings of it compare: separators one way,
/// none last.
fn comparable(dir: &std::path::Path) -> String {
    let dir = dir.to_string_lossy().replace('\\', "/");
    match dir.trim_end_matches('/') {
        "" => dir,
        trimmed => trimmed.to_string(),
    }
}

/// Asks for a change of a login, and says it was made.
fn changed(call: Call) -> anyhow::Result<()> {
    crate::ask::call(call)?;
    println!("set");
    Ok(())
}

/// A step of signing a login in; the code comes on standard input, so that
/// no command line holds it.
fn sign_in(login: Login, step: &str, attempt: Option<String>) -> anyhow::Result<()> {
    use fastctx_types::sign_in::{OneTimeCode, SignIn, SignInStep};
    let step = match step {
        "begin" => SignInStep::Begin,
        "cancel" => SignInStep::Cancel { attempt },
        _ => {
            let mut code = String::new();
            std::io::stdin().read_line(&mut code)?;
            SignInStep::Finish { code: OneTimeCode(code.trim().to_string()), attempt }
        }
    };
    let (machine, home) = (login.machine.clone(), login.home.clone());
    let call = Call::SignInAgentLogin { machine: login.machine, agent: login.agent.clone(), dir: login.home, step };
    match crate::ask::call(call)?.0 {
        Reply::AgentSignIn(SignIn::Waiting { url, minutes, attempt }) => {
            println!("open this link in a browser and choose the account:\n\n  {url}\n");
            println!(
                "then, within {minutes} minutes, give the code the page shows, or the address it landed on, on the standard input of:\n  fastctx agent sign-in {machine} --agent {} --home '{}' finish --attempt {attempt}",
                login.agent,
                home.display()
            );
            Ok(())
        }
        Reply::AgentSignIn(SignIn::Done { said }) => {
            println!("signed in: {said}");
            Ok(())
        }
        Reply::AgentSignIn(SignIn::Ended) => {
            println!("no sign-in waits");
            Ok(())
        }
        other => anyhow::bail!("the node answered something else: {other:?}"),
    }
}
