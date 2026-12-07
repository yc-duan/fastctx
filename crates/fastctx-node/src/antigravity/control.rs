//! What an Antigravity conversation offers besides words, done with what its
//! ACP server takes: its models and thinking levels are its session's
//! options, compacting is its `/compact` command, its own commands are words
//! beginning with a slash, and a fork from its end is a session of its own.
//! Renaming, rewinding and forking from an earlier turn have no public
//! entrance and are not offered.

use std::sync::Arc;

use fastctx_types::ipc::Failure;
use fastctx_types::residents::{About, Origin};
use fastctx_types::session::control::{
    CommandArguments, CommandOffer, ContextUsage, Control, ControlKind, Controlled, HistoryLimits, ModelOffer, Offers,
    TurnCheckpoint, Usage,
};
use fastctx_types::session::{Happened, SessionChange, SessionEvent, TurnHow};
use fastctx_types::{Address, ResidentId};
use jiff::Timestamp;
use serde_json::{Value, json};

use super::spec::{self, Spec};
use crate::Node;

pub(crate) async fn offers(node: &Arc<Node>, resident: &ResidentId) -> Result<Offers, Failure> {
    let kept = spec::read(node, resident).ok();
    let live = node.antigravity.live(resident);
    let (options, commands, context) = match &live {
        Some(conversation) => (conversation.options(), conversation.commands(), conversation.context()),
        None => (
            kept.as_ref().map(|spec| spec.options.clone()).unwrap_or_default(),
            kept.as_ref().map(|spec| spec.commands.clone()).unwrap_or_default(),
            None,
        ),
    };
    let window = context.and_then(|(_, window)| window);
    let models = models(&options, window);
    let current = |category: &str| {
        fastctx_hosts::acp::selected(&options, category).and_then(|value| value.as_str().map(str::to_string))
    };
    let last = node.residents.now(resident).and_then(|now| now.last_turn);
    Ok(Offers {
        gathering: options.is_null(),
        checkpoints: Some(last.into_iter().map(|turn| TurnCheckpoint { turn, rewind: false, fork: true }).collect()),
        history_limits: Some(HistoryLimits {
            files_restored: false,
            compacted_turns_reachable: true,
            empty_prefix_allowed: false,
            complete_prefix: true,
        }),
        controls: vec![ControlKind::Command, ControlKind::Compact, ControlKind::Model, ControlKind::Fork],
        commands: command_offers(&commands),
        models,
        model: kept.as_ref().and_then(|spec| spec.model.clone()).or_else(|| current("model")),
        effort: kept.as_ref().and_then(|spec| spec.effort.clone()).or_else(|| current("thought_level")),
        usage: context.map(|(used, window)| Usage {
            context: Some(ContextUsage { used, window }),
            limits: Vec::new(),
            limits_at: None,
            cost_usd: None,
            raw: Value::Null,
        }),
        ..Offers::default()
    })
}

/// The models a session's options list, each with the thinking levels it
/// lists: Antigravity lists one level option for whichever model is chosen.
fn models(options: &Value, window: Option<u64>) -> Vec<ModelOffer> {
    let option = |category: &str| {
        options.as_array().and_then(|options| {
            options.iter().find(|option| option["category"] == category || option["id"] == category).cloned()
        })
    };
    let efforts: Vec<String> = option("thought_level").map(|level| values(&level["options"])).unwrap_or_default();
    let default_effort = option("thought_level").and_then(|level| level["currentValue"].as_str().map(str::to_string));
    let Some(model) = option("model") else { return Vec::new() };
    let current = model["currentValue"].as_str().unwrap_or_default().to_string();
    flatten(&model["options"])
        .into_iter()
        .filter_map(|choice| {
            let id = choice["value"].as_str()?.to_string();
            Some(ModelOffer {
                default: id == current,
                name: choice["name"].as_str().map(str::to_string),
                description: choice["description"].as_str().map(str::to_string),
                efforts: efforts.clone(),
                default_effort: default_effort.clone(),
                service_tiers: Vec::new(),
                default_service_tier: None,
                context_window: window,
                id,
            })
        })
        .collect()
}

/// An option's choices, its groups opened (ACP select options come plain or
/// grouped).
fn flatten(choices: &Value) -> Vec<Value> {
    choices
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|choice| match choice["options"].as_array() {
            Some(grouped) => grouped.clone(),
            None => vec![choice.clone()],
        })
        .collect()
}

fn values(choices: &Value) -> Vec<String> {
    flatten(choices).iter().filter_map(|choice| choice["value"].as_str().map(str::to_string)).collect()
}

fn command_offers(commands: &Value) -> Vec<CommandOffer> {
    commands
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|command| {
            Some(CommandOffer {
                name: command["name"].as_str()?.to_string(),
                description: command["description"].as_str().unwrap_or_default().trim().to_string(),
                args: command["input"]["hint"].as_str().map(str::to_string),
                argument_forms: Vec::new(),
                arguments: CommandArguments::Optional,
                source: Some("antigravity".to_string()),
                path: None,
            })
        })
        .collect()
}

pub(crate) async fn control(node: &Arc<Node>, resident: &ResidentId, control: Control) -> Result<Controlled, Failure> {
    let (about, _) = node.residents.about(resident).ok_or_else(|| Failure::new("unknown conversation"))?;
    crate::logins::workbench::works(node, &about)?;
    match control {
        Control::Compact => compact(node, &about).await,
        Control::Model { model, effort } => select(node, &about, model, effort).await,
        Control::Fork { through, side } => fork(node, &about, through, side).await,
        Control::Command { name, args, path: None } => match name.as_str() {
            "compact" if args.trim().is_empty() => compact(node, &about).await,
            "model" => Err(Failure::not_run(crate::control::MODEL_COMMAND)),
            "fork" if args.trim().is_empty() => fork(node, &about, None, false).await,
            _ => {
                let conversation = started(node, &about).await?;
                let words = if args.trim().is_empty() { format!("/{name}") } else { format!("/{name} {args}") };
                let sent = conversation
                    .prompt(vec![json!({ "type": "text", "text": words })])
                    .await
                    .map_err(|error| Failure::not_run(error.to_string()))?;
                Ok(Controlled::Reported {
                    said: Some(format!(
                        "/{name} went into {} turn {}",
                        if sent.joined { "the running" } else { "a new" },
                        sent.turn
                    )),
                    queued: None,
                })
            }
        },
        Control::Command { path: Some(_), .. } => Err(Failure::not_run("Antigravity's commands are named, not paths")),
        Control::Rename { .. } => Err(Failure::not_run("Antigravity names its conversations itself")),
        Control::Rewind { .. } => Err(Failure::not_run("Antigravity has no entrance for rewinding a conversation")),
        Control::Answer { .. } => Err(Failure::not_run("Antigravity's requests are answered as they come")),
        Control::Agents | Control::AgentMessages { .. } => {
            Err(Failure::not_run("this host does not offer native agent controls"))
        }
        Control::CancelControl { .. } => unreachable!("queued controls are cancelled by the node"),
        Control::Goal { .. } => unreachable!("the node sets a goal itself (`goals::slash`)"),
    }
}

/// Compacts with its `/compact` command. Antigravity says it did in words,
/// with no structured sign of it: what it said is told as said.
async fn compact(node: &Arc<Node>, about: &About) -> Result<Controlled, Failure> {
    let conversation = started(node, about).await?;
    let sent = conversation.compact().await.map_err(|error| Failure::not_run(error.to_string()))?;
    match tokio::time::timeout(COMPACT_TAKES, conversation.turn_end(&sent.turn)).await {
        Ok(Some(end)) if end.how == TurnHow::Completed => {
            Ok(Controlled::Reported { said: end.last_message, queued: None })
        }
        Ok(Some(end)) => Ok(Controlled::Refused {
            said: end.reason.unwrap_or_else(|| format!("compacting ended {}", end.how)),
            current_model: None,
        }),
        Ok(None) => Err(Failure::new("Antigravity stopped before compacting ended")),
        Err(_) => {
            let _ = conversation.cancel(&sent.turn);
            Err(Failure::new(format!(
                "Antigravity did not end compacting within {} minutes; it was asked to stop",
                COMPACT_TAKES.as_secs() / 60
            )))
        }
    }
}

/// How long compacting may take before it is stopped.
const COMPACT_TAKES: std::time::Duration = std::time::Duration::from_secs(10 * 60);

/// The conversation's process, started for a control through the World's
/// one way of bringing a host back (`lifecycle::wake`), with its checks.
async fn started(node: &Arc<Node>, about: &About) -> Result<Arc<fastctx_hosts::acp::Conversation>, Failure> {
    crate::lifecycle::wake::wake(node, &about.id, crate::lifecycle::wake::Source::Control, None)
        .await
        .map_err(crate::lifecycle::wake::WakeFailure::control)?;
    node.antigravity.live(&about.id).ok_or_else(|| Failure::new("its Antigravity process is not running"))
}

/// Keeps the model and thinking level for the conversation's next turns, and
/// sets them on its session at once where its process runs.
async fn select(
    node: &Arc<Node>,
    about: &About,
    model: Option<String>,
    effort: Option<String>,
) -> Result<Controlled, Failure> {
    // Set on a running session first, each as it is taken: what it refuses
    // stays as it was, and is said so.
    let mut refused = None;
    let (mut taken_model, mut taken_effort, mut options) = (None, None, None);
    if let Some(conversation) = node.antigravity.live(&about.id) {
        for (option, chosen) in [("model", &model), ("thought_level", &effort)] {
            let Some(chosen) = chosen else { continue };
            if let Err(error) = conversation.set_option(option, json!(chosen)).await {
                refused = Some(format!("Antigravity did not take {option} {chosen}: {error}"));
                break;
            }
            if option == "model" {
                taken_model = Some(chosen.clone());
            } else {
                taken_effort = Some(chosen.clone());
            }
        }
        options = Some(conversation.options());
    } else {
        (taken_model, taken_effort) = (model.clone(), effort.clone());
    }
    let kept = spec::update(node, &about.id, |kept| {
        if let Some(model) = taken_model {
            kept.model = Some(model);
        }
        if let Some(effort) = taken_effort {
            kept.effort = Some(effort);
        }
        if let Some(options) = options {
            kept.options = options;
        }
    })?;
    // The conversation's choices as every other part of the World reads them.
    crate::session_options::set_choice(node, &about.id, kept.model.clone(), kept.effort.clone()).await?;
    match refused {
        Some(said) => Ok(Controlled::Refused { said, current_model: kept.model }),
        None => Ok(Controlled::Selected { model: kept.model, effort: kept.effort }),
    }
}

/// Whether an event of its source belongs in a fork's record: what the
/// source's turns said and did, not what was said of the source itself, as
/// its forks, title, menus and context, nor a control of it under way.
fn inherited(event: &SessionEvent) -> bool {
    match &event.happened {
        Happened::Heard { turn, .. } | Happened::Changed { turn, .. } | Happened::Health { turn, .. } => turn.is_some(),
        Happened::TurnStarted { .. }
        | Happened::TurnEnded { .. }
        | Happened::Began { .. }
        | Happened::Grew { .. }
        | Happened::Updated { .. }
        | Happened::Finished { .. }
        | Happened::Steps { .. } => true,
        _ => false,
    }
}

/// A new conversation holding this one's history as it stands: Antigravity
/// forks a session from its end alone.
async fn fork(node: &Arc<Node>, source: &About, through: Option<String>, side: bool) -> Result<Controlled, Failure> {
    let parent = &source.id;
    let last = node.residents.now(parent).and_then(|now| now.last_turn);
    if through.as_ref().is_some_and(|through| Some(through) != last.as_ref()) {
        return Err(Failure::not_run("Antigravity forks a conversation from its end only"));
    }
    crate::logins::workbench::may_start(node, &source.acting, source.host.agent.as_str(), source.home.as_deref())?;
    // Its source held as Codex's forks hold it: shared, as words are.
    let gate = node.residents.management(parent)?;
    let _source = crate::gate_waits::shared_owned(node, parent, &gate).await?;
    let conversation = started(node, source).await?;
    if conversation.running_turn().is_some() {
        return Err(Failure::not_run("a turn is running; the conversation is forked once it ends"));
    }
    // A turn Antigravity ended that the World has not recorded yet would go
    // into the fork unseen, and past the turn it was asked to fork through.
    let recorded = node.residents.now(parent).and_then(|now| now.last_turn);
    if conversation.last_ended().is_some_and(|ended| recorded.as_deref() != Some(ended.as_str())) {
        return Err(Failure::not_run("its last turn is still being recorded; fork it again in a moment"));
    }
    let kept = spec::read(node, parent)?;
    let town = node.residents.about(parent).and_then(|(_, town)| town);
    let id = node.residents.new_id(&source.host.agent)?;
    crate::record_migration::born(node, &id);
    let born_as = {
        let (giving, home, working, agent) =
            (node.clone(), source.home.clone(), source.acting.clone(), source.host.agent.clone());
        fastctx_platform::task::blocking(move || crate::assists::born_as(&giving, &working, &agent, home.as_deref()))
            .await?
    };
    let _permit = crate::purges::permit(node, &born_as)?;
    let _birth = crate::here::born(
        node,
        &id,
        source.acting.clone(),
        Origin::User,
        source.host.agent.as_str(),
        source.home.as_deref(),
    );
    let options = crate::session_options::load(node, parent).await?;
    crate::session_options::keep(node, &id, &options).await?;
    crate::focus::open(node, &node.world.conversation(&id), &source.acting, &source.focus).await?;
    let (words, _, heard) = crate::colleagues::instructions_parts(
        node,
        &id,
        town.as_ref(),
        &Origin::User,
        &source.acting,
        true,
        Default::default(),
    )
    .await?;
    let session = conversation.fork(&kept.cwd).await.map_err(|error| {
        super::sign_in::or_signed_out(node, &conversation, source.home.as_deref(), Failure::new(error))
    })?;
    let at = Timestamp::now();
    let about = About {
        forked_from: Some(Address { machine: node.machine(), resident: parent.clone() }),
        side,
        mcp_off: source.mcp_off.clone(),
        idle_compaction: Default::default(),
        id: id.clone(),
        host: source.host.clone(),
        machine: node.machine(),
        born_at: at,
        origin: Origin::User,
        session: Some(session.clone()),
        world_started: true,
        native_resumed: false,
        model: source.model.clone(),
        acting: source.acting.clone(),
        focus: source.focus.clone(),
        home: source.home.clone(),
        login: source.login.clone(),
        born_as: Some(born_as),
        callee: None,
        born_shared: crate::timeline::born_shared::now(node),
    };
    if let Some(town) = &town {
        crate::town::access::check(node, &about.acting, town)?;
    }
    let created = {
        let creating = node.clone();
        let now = super::idle(at);
        fastctx_platform::task::blocking(move || creating.residents.create(&creating.world, about, town, now)).await
    };
    created.map_err(|error| {
        Failure::new(format!("Antigravity forked session {session}, but recording its resident {id} failed: {error}"))
    })?;
    let made = async {
        let child = Spec { instructions: words, ..kept };
        spec::write(node, &id, &child)?;
        // What the source's turns showed, as the World alone keeps it, the
        // fork shows too, its attachments still held for it.
        let inherited: Vec<SessionEvent> = {
            let directory = node.world.conversation(parent);
            fastctx_platform::task::spawn_blocking(move || crate::delivery::history(&directory))
                .await
                .map_err(|error| Failure::new(error.to_string()))?
                .map_err(|error| Failure::new(error.to_string()))?
                .into_iter()
                .filter(inherited)
                .collect()
        };
        {
            let (seeding, source, child, inherited) = (node.clone(), parent.clone(), id.clone(), inherited);
            fastctx_platform::task::spawn_blocking(move || {
                crate::attachments::inherit(&seeding, &source, &child, &inherited)?;
                crate::claude::fork_history::seed(&seeding, &child, &inherited)
            })
            .await
            .map_err(|error| Failure::new(error.to_string()))??;
        }
        crate::context::instructed(node, &id, &heard).await.map_err(|error| Failure::new(error.to_string()))?;
        node.residents.set_instructed(&id, heard);
        let event = SessionEvent {
            at,
            happened: Happened::Changed {
                turn: None,
                change: SessionChange::Forked {
                    source: Address { machine: node.machine(), resident: parent.clone() },
                    thread: source.session.clone().unwrap_or_default(),
                    through,
                },
            },
        };
        crate::turns::apply(node, &id, event).await.map_err(|error| Failure::new(error.to_string()))
    };
    made.await.map_err(|failure| {
        Failure::new(format!(
            "{parent} was forked into {id}, but making {id} whole failed: {}; delete {id} and fork again",
            failure.message
        ))
    })?;
    // Its context is not told again with its first words, as a fork of
    // another agent's is: Antigravity takes the fork up with the
    // instructions given then (`systemPrompt.append` holds on resume), and
    // they hold all it was told.
    Ok(Controlled::Forked { resident: Address { machine: node.machine(), resident: id } })
}
