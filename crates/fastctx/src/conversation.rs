//! `fastctx conversation`: what the app does to one conversation, on the
//! command line: name it, archive it or bring it back, move it between
//! projects, let it sleep or wake it, choose its idle compaction and its
//! MCP servers, fork or rewind it, change its model, compact it, run one of
//! its host's commands, answer what its host asks, delete it. A conversation
//! is named as `fastctx w` names it, `ID` or `ID@MACHINE`.

mod inspect;
mod queue;

use clap::{Args, Subcommand};
use fastctx_types::logins::idle::IdleChoice;
use fastctx_types::management::{Forgetting, Management};
use fastctx_types::session::control::Control;
use fastctx_types::{Call, Reply, TownName};

#[derive(Args)]
pub struct ConversationArgs {
    #[command(subcommand)]
    command: ConversationCommand,
}

#[derive(Subcommand)]
enum ConversationCommand {
    /// Name it.
    Rename { conversation: String, name: String },
    /// Archive it: it leaves the lists until it is restored.
    Archive { conversation: String },
    /// Bring an archived conversation back.
    Restore { conversation: String },
    /// Move it into a project, or out of the one it is in.
    Move {
        conversation: String,
        /// The project.
        #[arg(long, required_unless_present = "none", conflicts_with = "none")]
        to: Option<String>,
        /// Out of its project.
        #[arg(long)]
        none: bool,
    },
    /// Let its agent's session go until words come for it.
    Sleep { conversation: String },
    /// Start its agent's session again.
    Wake { conversation: String },
    /// Its compaction once it is idle: on or off, after how many minutes,
    /// from how many tokens of context, what is not given staying as it was
    /// set; with --login, every part as its login's.
    Idle {
        conversation: String,
        #[arg(long, conflicts_with = "off")]
        on: bool,
        #[arg(long)]
        off: bool,
        #[arg(long, value_name = "MINUTES")]
        after: Option<u32>,
        #[arg(long, value_name = "TOKENS")]
        min_tokens: Option<u64>,
        #[arg(long, conflicts_with_all = ["on", "off", "after", "min_tokens"])]
        login: bool,
    },
    /// The account's MCP servers it runs without, from its next session;
    /// with none named, it runs with every one.
    Mcp {
        conversation: String,
        #[arg(long, value_name = "NAME")]
        without: Vec<String>,
    },
    /// A new conversation carrying on from this one: from its last turn, or
    /// through the turn named.
    Fork {
        conversation: String,
        #[arg(long, value_name = "TURN")]
        through: Option<String>,
    },
    /// Take it back to before the turn named.
    Rewind {
        conversation: String,
        #[arg(long, value_name = "TURN")]
        from: String,
    },
    /// Its model, or how hard it reasons, from its next turn.
    Model {
        conversation: String,
        model: Option<String>,
        #[arg(long)]
        effort: Option<String>,
    },
    /// Compact its context now.
    Compact { conversation: String },
    /// Run one of its host's slash commands in it, named without the slash.
    Command { conversation: String, name: String, args: Vec<String> },
    /// One page of file changes, as JSON. Pass through back as --after.
    Files {
        conversation: String,
        #[arg(long, default_value_t = 0)]
        after: u64,
        #[arg(long,default_value_t=fastctx_types::timeline_pages::FILES_ITEMS)]
        limit: u32,
    },
    /// Request the host record for one item, including the full tool input.
    Item {
        conversation: String,
        item: String,
        #[arg(long)]
        turn: Option<String>,
    },
    /// Remote delivery failures waiting for this conversation's next turn.
    Notices { conversation: String },
    /// Review queued input, reorder it, send one message or discard it.
    Queue(queue::Options),
    /// Take back a command queued for it, by the id it was given.
    Cancel { conversation: String, id: String },
    /// Answer a question its host asked: the question as it came and the
    /// answer, both JSON.
    Answer {
        conversation: String,
        #[arg(long)]
        request: String,
        #[arg(long)]
        answer: String,
    },
    /// Delete it, with all of it, where it lives: ID@MACHINE.
    Delete { conversation: String },
    /// It as Markdown: who said what, its plans, what its agent did.
    Export {
        conversation: String,
        /// The file to write; standard output without it.
        #[arg(long, value_parser = crate::paths::parser())]
        out: Option<std::path::PathBuf>,
    },
    /// The colleagues it asked, and theirs, as a tree.
    Colleagues { conversation: String },
    /// The agents its host runs for it in the background.
    Agents { conversation: String },
    /// What one of those agents was told and said.
    Agent { conversation: String, agent: String },
    /// The machines and folders it is pointed at: MACHINE or
    /// MACHINE=FOLDER,FOLDER; none named, it is pointed at none.
    Focus { conversation: String, machines: Vec<String> },
    /// A Codex session the World did not start, brought in to be held as
    /// the World holds its own. Local ID only, without @MACHINE.
    BringIn { conversation: fastctx_types::ResidentId },
    /// Write a conversation of the account on here from now on, the device
    /// it lived on lost. Local ID only, without @MACHINE.
    Adopt { conversation: fastctx_types::ResidentId },
}

pub fn run(args: ConversationArgs) -> anyhow::Result<()> {
    use ConversationCommand as C;
    match args.command {
        C::Files { conversation, after, limit } => inspect::files(&conversation, after, limit),
        C::Item { conversation, item, turn } => inspect::item(&conversation, turn, item),
        C::Notices { conversation } => inspect::notices(&conversation),
        C::Rename { conversation, name } => control(&conversation, Control::Rename { name }),
        C::Archive { conversation } => manage(&conversation, Management::Archive, "archived"),
        C::Restore { conversation } => manage(&conversation, Management::Restore, "restored"),
        C::Move { conversation, to, none: _ } => {
            let town = to.map(TownName::try_from).transpose().map_err(anyhow::Error::msg)?;
            let said = if town.is_some() { "moved" } else { "out of its project" };
            manage(&conversation, Management::Move { town }, said)
        }
        C::Sleep { conversation } => manage(&conversation, Management::Sleep, "asleep"),
        C::Wake { conversation } => manage(&conversation, Management::Wake, "awake"),
        C::Idle { conversation, on, off, after, min_tokens, login } => {
            if !login && !on && !off && after.is_none() && min_tokens.is_none() {
                anyhow::bail!("say --on, --off, --after, --min-tokens, or --login");
            }
            let choice = if login {
                IdleChoice { on: None, after_minutes: None, min_tokens: None }
            } else {
                let now = idle_now(&conversation)?;
                IdleChoice {
                    on: if on || off { Some(on) } else { now.on },
                    after_minutes: after.or(now.after_minutes),
                    min_tokens: min_tokens.or(now.min_tokens),
                }
            };
            manage(&conversation, Management::IdleCompaction { choice }, "set")
        }
        C::Mcp { conversation, without } => {
            manage(&conversation, Management::Mcp { off: without.into_iter().collect() }, "set")
        }
        C::Fork { conversation, through } => control(&conversation, Control::Fork { through, side: false }),
        C::Rewind { conversation, from } => control(&conversation, Control::Rewind { from }),
        C::Model { conversation, model, effort } => {
            if model.is_none() && effort.is_none() {
                anyhow::bail!("name the model, or the effort with --effort");
            }
            control(&conversation, Control::Model { model, effort })
        }
        C::Compact { conversation } => control(&conversation, Control::Compact),
        C::Command { conversation, name, args } => control(
            &conversation,
            Control::Command { name: name.trim_start_matches('/').to_string(), args: args.join(" "), path: None },
        ),
        C::Queue(options) => queue::run(options),
        C::Cancel { conversation, id } => control(&conversation, Control::CancelControl { id }),
        C::Answer { conversation, request, answer } => control(
            &conversation,
            Control::Answer { request: serde_json::from_str(&request)?, answer: serde_json::from_str(&answer)? },
        ),
        C::Delete { conversation } => delete(&conversation),
        C::Export { conversation, out } => crate::conversation_export::run(&conversation, out),
        C::Colleagues { conversation } => {
            let (resident, machine) = crate::targets::conversation(&conversation)?;
            crate::targets::ask_and_print(Call::Collaboration { resident, machine })
        }
        C::Agents { conversation } => control(&conversation, Control::Agents),
        C::Agent { conversation, agent } => control(&conversation, Control::AgentMessages { agent_id: agent }),
        C::Focus { conversation, machines } => {
            let mut focus = fastctx_types::focus::Focus::default();
            for text in machines {
                let (machine, folders) = text.split_once('=').unwrap_or((text.as_str(), ""));
                focus.machines.push(fastctx_types::focus::FocusedMachine {
                    machine: fastctx_types::access::Written::parse(machine).map_err(anyhow::Error::msg)?,
                    folders: folders.split(',').filter(|folder| !folder.is_empty()).map(str::to_string).collect(),
                });
            }
            manage(&conversation, Management::Focus { focus }, "pointed")
        }
        C::BringIn { conversation: resident } => {
            crate::ask::call(Call::BringIn { resident: resident.clone() })?;
            println!("{resident}: brought in");
            Ok(())
        }
        C::Adopt { conversation: resident } => crate::targets::ask_and_print(Call::AdoptConversation { resident }),
    }
}

fn manage(conversation: &str, action: Management, said: &str) -> anyhow::Result<()> {
    use fastctx_types::management::ManagementOutcome;
    let (resident, machine) = crate::targets::conversation(conversation)?;
    let Reply::Managed { resident, managed } = crate::ask::call(Call::Manage { resident, machine, action })?.0 else {
        anyhow::bail!("the node answered something other than what it did");
    };
    // Each step says how it went; one that failed or could not be done is
    // said, and the command fails.
    let mut failed = false;
    for step in &managed.steps {
        let how = match step.outcome {
            ManagementOutcome::Done => continue,
            ManagementOutcome::Pending => "under way",
            ManagementOutcome::Unsupported => "not supported there",
            ManagementOutcome::Failed => "failed",
        };
        failed |= matches!(step.outcome, ManagementOutcome::Failed | ManagementOutcome::Unsupported);
        println!("{}: {how}: {}", step.stage, step.detail);
    }
    if failed {
        anyhow::bail!("{}@{} was not all {said}", resident.resident, resident.machine);
    }
    println!("{}@{}: {said}", resident.resident, resident.machine);
    Ok(())
}

/// How `conversation` is compacted once idle as set for it alone now.
fn idle_now(conversation: &str) -> anyhow::Result<IdleChoice> {
    use fastctx_types::town::Looked;
    let (resident, machine) = crate::targets::conversation(conversation)?;
    let Reply::Looked { looked } = crate::ask::call(Call::Look { ids: vec![resident.to_string()], machine: None })?.0
    else {
        anyhow::bail!("the node answered something other than details");
    };
    let found: Vec<_> = looked
        .into_iter()
        .flat_map(|one| one.found)
        .filter_map(|found| {
            let on = found.written();
            match found {
                Looked::Resident(detail) => Some((on, detail.resident.about.idle_compaction)),
                _ => None,
            }
        })
        .collect();
    // The one on the machine named, where one is: its own setting is kept.
    // Found without its network, it is the one named with one, a network
    // being said only where it must be; named by an earlier name, the only
    // one found is it.
    let named = found.iter().find(|(on, _)| {
        machine.as_ref().is_none_or(|machine| {
            on.name == machine.name && machine.hub.as_ref().is_none_or(|hub| on.hub.as_ref().is_none_or(|on| on == hub))
        })
    });
    let only = match found.as_slice() {
        [only] => Some(only),
        _ => None,
    };
    named.or(only).map(|(_, choice)| *choice).ok_or_else(|| anyhow::anyhow!("{resident} is not found"))
}

fn control(conversation: &str, control: Control) -> anyhow::Result<()> {
    let (resident, machine) = crate::targets::conversation(conversation)?;
    match crate::ask::call(Call::Control { resident, machine, control })?.0 {
        Reply::Controlled { resident, controlled } => {
            println!("{}@{}: {}", resident.resident, resident.machine, serde_json::to_string(&controlled)?);
            Ok(())
        }
        other => anyhow::bail!("the node answered something else: {other:?}"),
    }
}

fn delete(conversation: &str) -> anyhow::Result<()> {
    let (resident, machine) = crate::targets::conversation(conversation)?;
    let machine = machine.ok_or_else(|| anyhow::anyhow!("name the machine it lives on: {resident}@MACHINE"))?;
    match crate::ask::call(Call::Forget { resident, machine })?.0 {
        Reply::Forgetting { resident, how } => {
            let how = match how {
                Forgetting::Deleted => "deleted",
                Forgetting::Asked => "being deleted where it lives",
                Forgetting::Queued => "to be deleted once its machine is back",
            };
            println!("{}@{}: {how}", resident.resident, resident.machine);
            Ok(())
        }
        other => anyhow::bail!("the node answered something else: {other:?}"),
    }
}
