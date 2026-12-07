//! User management follows the resident's machine. Host effects and World
//! membership are reported separately so partial completion stays visible.
//! Archiving keeps everything of a conversation and takes it out of the
//! list; deleting it is `crate::forget`'s.

use crate::{Node, speech};
use fastctx_types::access::Written;
use fastctx_types::access::{Acting, Purpose};
use fastctx_types::ipc::Failure;
use fastctx_types::management::{Managed, Management, ManagementOutcome as Outcome, ManagementStep};
use fastctx_types::remote::{RemoteCall, RemoteReply};
use fastctx_types::residents::{Activity, Delivery, Notice, WorldFact};
use fastctx_types::{Address, ResidentId, TownName};
use jiff::Timestamp;
use std::sync::Arc;

/// `acting` is whom the asker works for: a conversation elsewhere is found
/// and asked as that, never as another account logged in here.
pub async fn manage(
    node: &Arc<Node>,
    acting: &Acting,
    resident: ResidentId,
    machine: Option<Written>,
    action: Management,
) -> Result<(Address, Managed), Failure> {
    let local = machine.is_none() && node.residents.about(&resident).is_some();
    let machine = match machine {
        Some(machine) => machine,
        None if node.residents.about(&resident).is_some() => node.machine().into(),
        None => crate::colleagues::find_for(node, acting, &resident).await?,
    };
    let managed = if local || node.is_here(&machine) {
        // Moved into a project only one that asks may use, as the machine a
        // conversation lives on judges one asked from elsewhere (`admission`).
        if let Management::Move { town: Some(town) } = &action
            && !matches!(acting, Acting::Here)
            && !crate::town::access::permits(node, acting, town)?
        {
            return Err(Failure::refused(format!("the accounts asking may not use the project {town}")));
        }
        here(node, &resident, action).await?
    } else {
        if matches!(action, Management::Mcp { .. }) {
            let (link, account) =
                node.speaking(acting, &machine, Purpose::Agents).await.map_err(|e| Failure::new(e.to_string()))?;
            crate::mcp::supports(node, &link, &account, &machine.name).await?;
        }
        let call = RemoteCall::Manage { resident: resident.clone(), action };
        match node
            .call(acting, &machine, Purpose::Agents, call)
            .await
            .map_err(|error| Failure::new(error.to_string()))??
        {
            RemoteReply::Managed(managed) => managed,
            _ => return Err(Failure::new(format!("{machine} answered something other than a management result"))),
        }
    };
    Ok((Address { machine: machine.name, resident }, managed))
}

/// How the conversation is compacted once idle a while, as the user set it
/// for it alone; each part not set follows its login's setting
/// (`crate::idle_compaction`).
fn idle_compaction(
    node: &Node,
    id: &ResidentId,
    choice: fastctx_types::logins::idle::IdleChoice,
) -> Result<Managed, Failure> {
    if let Some(why) = choice.problem() {
        return Err(Failure::not_run(why));
    }
    node.residents.active(id)?;
    node.residents.set_idle_compaction(&node.world, id, choice).map_err(|error| Failure::new(error.to_string()))?;
    let (_, town) = node.residents.about(id).ok_or_else(|| Failure::new("unknown resident"))?;
    let mut result = Managed {
        removed: node.residents.removed(id),
        town,
        activity: node.residents.now(id).map(|now| now.activity),
        steps: Vec::new(),
        notification: None,
    };
    step(&mut result, "records", Outcome::Done, "Idle compaction choice saved.".into());
    Ok(result)
}

/// Managing a conversation is submitted work (`crate::submitted`): it may
/// stop a turn, and start or stop the host's session. A try that did not
/// finish is not done again, since moving it tells the agent so each time.
const FAMILY: crate::submitted::Family = crate::submitted::Family {
    name: "call/manage",
    at_once: 8,
    within: std::time::Duration::from_secs(30 * 60),
    stays: std::time::Duration::from_secs(240),
    again: false,
};

/// What `here` records of what it was asked.
#[derive(serde::Serialize, serde::Deserialize)]
struct Asked {
    resident: ResidentId,
    action: Management,
}

/// Names what manages conversations, before the node's jobs start.
pub(crate) fn register(node: &Arc<Node>) {
    crate::submitted::register(node, FAMILY, |node: Arc<Node>, asked: Asked| async move {
        manage_here(&node, &asked.resident, asked.action).await
    });
}

pub async fn here(node: &Arc<Node>, id: &ResidentId, action: Management) -> Result<Managed, Failure> {
    // A choice kept in its record alone: taken at once, a turn under way or
    // not.
    if let Management::IdleCompaction { choice } = action {
        return idle_compaction(node, id, choice);
    }
    // Archiving and restoring go through the conversation's host, which is
    // not started where the workbench is closed in its login.
    if matches!(action, Management::Archive | Management::Restore)
        && let Some((about, _)) = node.residents.about(id)
        && !crate::logins::workbench::drives(node, &about)
    {
        return Err(Failure::refused(crate::logins::workbench::CLOSED));
    }
    crate::submitted::submit(node, &FAMILY, id.as_str(), &Asked { resident: id.clone(), action }).await
}

/// How long archiving waits for the turn it stopped to end, the stop's own
/// asking of the host within it (a Codex interrupt waits two minutes at
/// most): the host ends a stopped turn in a second or so, and one that does
/// not end is left as it is.
const ARCHIVE_STOPS: std::time::Duration = std::time::Duration::from_secs(180);

/// What changing a conversation this way is, as its reconciler tells it.
fn life_of(action: &Management) -> &'static str {
    match action {
        Management::Archive => "archiving it",
        Management::Restore => "restoring it",
        Management::Sleep => "putting it to sleep",
        Management::Wake => "waking it",
        Management::Move { .. } => "moving it between projects",
        _ => "changing its settings",
    }
}

async fn manage_here(node: &Arc<Node>, id: &ResidentId, action: Management) -> Result<Managed, Failure> {
    let _doing = fastctx_platform::doing::doing(format!("{action:?} of {id}"));
    // A sealed conversation stays as it was sealed: archiving and restoring
    // it would ask its host, and nothing else may be asked of it.
    if node.residents.sealed(id).is_some() {
        return Err(crate::residents::sealed_refusal(id));
    }
    // Under way from its asking: its reconciler sees what waits meanwhile wait
    // for it (`reconciler::Work::Life`).
    let _life = crate::reconciler::doing(node, id, crate::reconciler::Work::Life(life_of(&action)));
    let actions = crate::control_queue::gate(node, id);
    let _action = if matches!(action, Management::Sleep | Management::Archive) {
        None
    } else {
        Some(crate::gate_waits::action(node, id, &actions).await?)
    };
    let gate = node.residents.management(id)?;
    if matches!(action, Management::Sleep) {
        node.residents.active(id)?;
        if busy(node, id) {
            return Err(Failure::new("this resident is busy or starting a turn and cannot sleep"));
        }
    }
    // A turn it runs is stopped before it is archived, outside the gate:
    // what ends a turn may wait on it, as a tool call it answers does.
    if matches!(action, Management::Archive) && node.residents.removed(id).is_none() {
        let within = fastctx_platform::waits::within(ARCHIVE_STOPS);
        tokio::time::timeout(within, crate::talk::stop_and_wait(node, id)).await.map_err(|_| {
            Failure::new(format!(
                "its turn did not end within {} s of being stopped; it was not archived",
                ARCHIVE_STOPS.as_secs()
            ))
        })??;
    }
    let (_shared, _exclusive) = if matches!(action, Management::Wake) {
        (Some(crate::gate_waits::shared(node, id, &gate).await?), None)
    } else {
        (None, Some(Arc::new((gate.clone(), crate::gate_waits::alone_owned(node, id, &gate).await?))))
    };
    // What changes its life asks its host holding its gates, by design.
    let _through = fastctx_platform::doing::held_through("management");
    if !matches!(action, Management::Archive | Management::Restore) {
        node.residents.active(id)?;
    }
    if matches!(action, Management::Archive)
        && node.residents.removed(id).is_none()
        && node.residents.now(id).is_some_and(|now| now.turn.is_some())
    {
        return Err(Failure::new("it began a turn again as it was being archived; nothing was changed"));
    }
    let (about, town) = node.residents.about(id).ok_or_else(|| Failure::new("unknown resident"))?;
    if matches!(action, Management::Wake) {
        crate::homes::available(node, &about)?;
    }
    // A background birth can already be visible before its CLI returns the
    // session ID. Removing it then would let the later registration create
    // a different resident for the same session.
    if about.world_started && about.session.is_none() {
        return Err(Failure::new(
            "the host has not identified this resident's session yet; management cannot act until that identity is known; its World records were left unchanged",
        ));
    }
    let mut result = Managed {
        removed: node.residents.removed(id),
        town,
        activity: node.residents.now(id).map(|now| now.activity),
        steps: Vec::new(),
        notification: None,
    };
    match action {
        Management::Archive => {
            let host = match (about.host.agent.as_str(), &about.session, about.world_started) {
                ("codex", Some(thread), _) => {
                    crate::codex::claim(node, thread, id).await;
                    match node.codex.of(node, &about) {
                        Ok(_) => crate::lifecycle::release_locked(
                            node,
                            &about,
                            crate::lifecycle::ReleaseReason::Archive,
                            None,
                        )
                        .await
                        .map(|_| ()),
                        Err(failure) => Err(failure),
                    }
                }
                ("claude", Some(session), _) => {
                    match crate::claude::management::background_session(node, about.home.as_deref(), session).await {
                        Ok(Some(_)) => crate::lifecycle::release_locked(
                            node,
                            &about,
                            crate::lifecycle::ReleaseReason::Archive,
                            None,
                        )
                        .await
                        .map(|_| ()),
                        Ok(None) => {
                            step(&mut result, "host", Outcome::Unsupported, "Claude Code exposes no background management ID for this session; its window remains open.".into());
                            Ok(())
                        }
                        Err(error) => Err(error),
                    }
                }
                // Its process is let go; Antigravity keeps the session itself.
                (crate::antigravity::HOST, Some(_), true) => {
                    crate::lifecycle::release_locked(node, &about, crate::lifecycle::ReleaseReason::Archive, None)
                        .await
                        .map(|_| ())
                }
                _ => {
                    step(
                        &mut result,
                        "host",
                        Outcome::Unsupported,
                        "The World cannot close this user-opened host session; its window remains open.".into(),
                    );
                    Ok(())
                }
            };
            if result.steps.is_empty() {
                completed(
                    &mut result,
                    "host",
                    host,
                    "The host archived the thread or stopped its background session; World jobs keep running.",
                );
            }
            let (working, resident, held) = (node.clone(), id.clone(), _exclusive.clone());
            let removed = fastctx_platform::task::spawn_blocking(move || {
                let _held = held;
                working.residents.remove(&working.world, &resident)
            })
            .await
            .map_err(std::io::Error::other)
            .and_then(|result| result);
            match removed {
                Ok(path) => step(
                    &mut result,
                    "records",
                    Outcome::Done,
                    format!(
                        "Records kept in {path} until the conversation is deleted. Its jobs keep running. This session's subsequent World tool calls are refused."
                    ),
                ),
                Err(error) => step(&mut result, "records", Outcome::Failed, format!("Recording the removal: {error}")),
            }
            result.removed = node.residents.removed(id);
            crate::timeline::described(node, id);
            if result.removed.is_some() {
                crate::desk::removed(node, id);
                crate::composer::removed(node, id);
                if about.host.agent.as_str() == "claude"
                    && let Some(session) = &about.session
                {
                    crate::claude::control::ended(node, session);
                    crate::claude::removed(node, id);
                }
                crate::colleagues::left(node, id.clone());
            }
        }
        Management::Restore => {
            if result.removed.is_none() {
                step(&mut result, "records", Outcome::Done, "It is not archived.".into());
                return Ok(result);
            }
            let host = match (about.host.agent.as_str(), &about.session) {
                ("codex", Some(thread)) => match node.codex.of(node, &about) {
                    Ok(codex) => codex.unarchive(thread).await.map_err(Failure::new),
                    Err(failure) => Err(failure),
                },
                // Claude Code's background session, stopped when it was
                // archived, is started again when it is next spoken to.
                _ => Ok(()),
            };
            completed(&mut result, "host", host, "The host's record of it is out of its archive.");
            let (working, resident, held) = (node.clone(), id.clone(), _exclusive.clone());
            let restored = fastctx_platform::task::spawn_blocking(move || {
                let _held = held;
                working.residents.restore(&working.world, &resident)
            })
            .await
            .map_err(std::io::Error::other)
            .and_then(|result| result);
            match restored {
                Ok(()) => step(
                    &mut result,
                    "records",
                    Outcome::Done,
                    "It is listed again where it was, and can be spoken to.".into(),
                ),
                Err(error) => {
                    step(&mut result, "records", Outcome::Failed, format!("Recording that it is back: {error}"))
                }
            }
            result.removed = node.residents.removed(id);
            crate::timeline::described(node, id);
        }
        Management::Sleep | Management::Wake => {
            let sleeping = matches!(action, Management::Sleep);
            if sleeping && busy(node, id) {
                return Err(Failure::new("this resident is busy or starting a turn and cannot sleep"));
            }
            let manageable = if about.host.agent.as_str() == "claude" {
                match &about.session {
                    Some(session) => {
                        match crate::claude::management::background_session(node, about.home.as_deref(), session).await
                        {
                            Ok(session) => session.is_some(),
                            Err(error) => {
                                step(&mut result, "host", Outcome::Failed, error.message);
                                return Ok(result);
                            }
                        }
                    }
                    None => false,
                }
            } else {
                about.world_started
            };
            if !manageable {
                step(
                    &mut result,
                    "host",
                    Outcome::Unsupported,
                    "The World cannot unload or restart this user-opened session; use the host where it is open."
                        .into(),
                );
            } else if about.session.is_some() {
                let effect: Result<bool, Failure> = match (about.host.agent.as_str(), sleeping) {
                    ("codex", true) => match node.codex.of(node, &about) {
                        Ok(_) => {
                            crate::lifecycle::release_locked(node, &about, crate::lifecycle::ReleaseReason::Sleep, None)
                                .await
                        }
                        Err(failure) => Err(failure),
                    },
                    ("codex", false) => {
                        match crate::lifecycle::wake::wake(node, id, crate::lifecycle::wake::Source::Management, None)
                            .await
                        {
                            Ok(missing) => {
                                if let Some(why) = missing {
                                    step(&mut result, "tools", Outcome::Failed, why);
                                }
                                Ok(true)
                            }
                            Err(error) => Err(error.failure),
                        }
                    }
                    ("claude", true) => {
                        crate::lifecycle::release_locked(node, &about, crate::lifecycle::ReleaseReason::Sleep, None)
                            .await
                    }
                    ("claude", false) => {
                        crate::lifecycle::wake::wake(node, id, crate::lifecycle::wake::Source::Management, None)
                            .await
                            .map(|_| true)
                            .map_err(|error| error.failure)
                    }
                    (crate::antigravity::HOST, true) => {
                        crate::lifecycle::release_locked(node, &about, crate::lifecycle::ReleaseReason::Sleep, None)
                            .await
                    }
                    (crate::antigravity::HOST, false) => {
                        crate::lifecycle::wake::wake(node, id, crate::lifecycle::wake::Source::Management, None)
                            .await
                            .map(|_| true)
                            .map_err(|error| error.failure)
                    }
                    _ => {
                        step(
                            &mut result,
                            "host",
                            Outcome::Unsupported,
                            "This host has no supported lifecycle entrance.".into(),
                        );
                        return Ok(result);
                    }
                };
                match effect {
                    Ok(true) => {
                        crate::lifecycle::observed(node, id, !sleeping, "user management");
                        step(&mut result, "host", Outcome::Done, if sleeping { "The host session is unloaded or stopped." } else { "The original session is present; no message was submitted." }.into());
                        completed(&mut result, "records", Ok(()), "Presence recorded.");
                    }
                    Ok(false) => step(&mut result, "host", Outcome::Pending, "Codex unsubscribed this connection. The thread is still loaded: its idle delay or another client's subscription prevents unloading. Presence changes only when Codex reports thread/closed; speaking or waking subscribes again.".into()),
                    Err(error) => step(&mut result, "host", Outcome::Failed, error.message),
                }
            } else {
                step(&mut result, "host", Outcome::Failed, "The host has not identified this session yet.".into());
            }
        }
        Management::Move { town } => {
            let brief = if let Some(town) = &town {
                crate::town::access::ready(node, &about.acting, town).await?;
                crate::town::map::brief(node, town, &crate::town::instructions::acting(node, id)).await?
            } else {
                "You are in no project now. `fastctx project list` lists the projects.".into()
            };
            let changed = match node.residents.relocate(&node.world, id, town.as_ref()) {
                Ok(changed) => changed,
                Err(error) => {
                    let current = node.residents.town_of(id).flatten();
                    result.town = current.clone();
                    step(
                        &mut result,
                        "records",
                        Outcome::Failed,
                        format!(
                            "Saving project membership failed: {error}; current project: {}",
                            current.as_ref().map_or("outside", TownName::as_str)
                        ),
                    );
                    return Ok(result);
                }
            };
            result.town = town.clone();
            if changed {
                crate::timeline::described(node, id);
            }
            completed(
                &mut result,
                "context",
                {
                    let (node, id) = (node.clone(), id.clone());
                    fastctx_platform::task::spawn_blocking(move || {
                        crate::town::instructions::hand_to_current(&node, &id)
                    })
                    .await
                    .map_err(|error| Failure::new(error.to_string()))?
                    .map_err(|error| Failure::new(error.to_string()))
                },
                "Project instructions refreshed.",
            );
            step(
                &mut result,
                "records",
                Outcome::Done,
                if changed { "Project membership changed." } else { "This is already its project." }.into(),
            );
            if about.world_started
                && about.host.agent.as_str() == "codex"
                && let Some(thread) = &about.session
            {
                match crate::colleagues::thread_spec(
                    node,
                    id,
                    &about.origin,
                    town.as_ref(),
                    &about.acting,
                    about.home.as_deref(),
                )
                .await
                {
                    Ok((spec, _)) => match node.codex.of(node, &about) {
                        Ok(codex) => codex.adopt(thread, spec),
                        Err(failure) => step(&mut result, "host", Outcome::Failed, failure.message),
                    },
                    Err(error) => step(
                        &mut result,
                        "host",
                        Outcome::Failed,
                        format!(
                            "Project membership changed, but preparing the next Codex resume instructions failed: {error}"
                        ),
                    ),
                }
            }
            // Delivered as the World's words, under a line saying so: it is
            // not repeated here.
            let moved = match &town {
                Some(town) => format!("The user moved you to the project {town}"),
                None => "The user took you out of your project".to_string(),
            };
            let text = format!("{moved}; this replaces what you were told before of where you work.\n\n{brief}");
            let delivery = Delivery {
                id: speech::new_id("project"),
                at: Timestamp::now(),
                notice: Notice::World { fact: WorldFact::Moved { to: town.clone() }, text },
            };
            match speech::tell_here_locked(node, id, delivery, speech::Owed::Nobody).await {
                Ok(landed) => {
                    result.notification = Some(landed);
                }
                Err(error) => step(&mut result, "notification", Outcome::Failed, error.message),
            }
        }
        Management::IdleCompaction { choice } => {
            if let Some(why) = choice.problem() {
                return Err(Failure::not_run(why));
            }
            node.residents
                .set_idle_compaction(&node.world, id, choice)
                .map_err(|error| Failure::new(error.to_string()))?;
            step(&mut result, "records", Outcome::Done, "Idle compaction choice saved.".into());
        }
        Management::Mcp { off } => {
            for name in &off {
                fastctx_types::profile::name_of(name).map_err(Failure::not_run)?;
            }
            crate::session_options::set_mcp(node, id, off).await?;
            if about.host.agent.as_str() == "claude" {
                crate::profile::session::load_claude(node, id, false).await?;
            } else {
                crate::codex::moved(node, id).await;
            }
            step(&mut result, "records", Outcome::Done, "MCP selection saved for the next session load.".into());
        }
        Management::Focus { focus } => {
            crate::focus::pointable(&about)?;
            let changed = match node.residents.set_focus(&node.world, id, focus.clone()) {
                Ok(changed) => changed,
                Err(error) => {
                    step(
                        &mut result,
                        "records",
                        Outcome::Failed,
                        format!("Saving its machines and folders failed: {error}"),
                    );
                    return Ok(result);
                }
            };
            step(
                &mut result,
                "records",
                Outcome::Done,
                if changed { "Machines and folders changed." } else { "These are already its machines and folders." }
                    .into(),
            );
            if changed {
                crate::timeline::described(node, id);
                match crate::focus::changed(node, id).await {
                    Ok(()) => {}
                    Err(error) => step(&mut result, "notification", Outcome::Failed, error.message),
                }
            }
        }
    }
    result.activity = node.residents.now(id).map(|now| now.activity);
    Ok(result)
}

fn step(result: &mut Managed, stage: &str, outcome: Outcome, detail: String) {
    result.steps.push(ManagementStep { stage: stage.into(), outcome, detail });
}

fn busy(node: &Node, id: &ResidentId) -> bool {
    node.residents.now(id).is_some_and(|now| now.activity == Activity::Busy || now.turn.is_some())
}

fn completed(result: &mut Managed, stage: &str, effect: Result<(), Failure>, detail: &str) {
    match effect {
        Ok(()) => step(result, stage, Outcome::Done, detail.into()),
        Err(error) => step(result, stage, Outcome::Failed, error.message),
    }
}
