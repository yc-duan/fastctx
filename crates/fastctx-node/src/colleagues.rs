//! Asking for a colleague and speaking to one (`world-colleagues.md`, 两个
//! 工具).
//!
//! A colleague is a resident the World starts, on the asker's machine or
//! another, in the login its callee names: a thread of that machine's Codex
//! app-server, or a Claude Code session (`crate::claude::colleague`). The asker's words
//! become its first turn, and its goal where goals are offered; what it
//! tells with `message_colleague` and the end of each turn the asker's
//! words went into return to the asker, and so does its goal's report; it
//! answers the user with `message_user`. Asking is
//! recorded as one of the asker's actions: where the colleague lives, and
//! its id; speaking to it later starts from that record.

pub(crate) mod live;
mod native;
mod partial;
pub(crate) mod plan;
pub(crate) mod stopping;
pub(crate) mod tree;

use std::path::PathBuf;
use std::sync::Arc;

use fastctx_hosts::codex::{self, ThreadSpec};
use fastctx_net::link::CallFailure;
use fastctx_types::access::{Acting, Purpose, Written};
use fastctx_types::ipc::Failure;
use fastctx_types::remote::{Letter, RemoteCall, RemoteReply};
use fastctx_types::residents::{
    About, Action, Activity, Delivery, Host, Landed, MessageKind, MessageLine, Notice, Now, Origin, Pending,
    PendingState,
};
use fastctx_types::session::{Speaker, TurnHow};
use fastctx_types::{Address, MachineName, ResidentId, TownName};
use jiff::Timestamp;

use crate::Node;
use crate::collab::Whose;
use crate::residents::Heard;
use crate::speech::{self, Owed};

/// A colleague asked for: where it lives, and how many wait ahead of its
/// first turn when it waits for its callee or its login to have room.
pub struct Born {
    pub colleague: Address,
    pub waiting: Option<u32>,
}

/// Starts the named callee configured by an account the caller serves.
pub async fn ask(
    node: &Arc<Node>,
    requester: Requester,
    town: Option<TownName>,
    label: String,
    prompt: String,
    callee: Option<String>,
    login: Option<&fastctx_types::collab::Caller>,
) -> Result<Born, Failure> {
    let at = Timestamp::now();
    let Requester { address, turn } = requester;
    let asker = address.resident;
    let (about, _) =
        node.residents.about(&asker).ok_or_else(|| Failure::not_run(format!("no resident {asker} lives here")))?;
    let choices = crate::collab::require(node, &asker, login).await?;
    let mut matching: Vec<_> = choices
        .candidates
        .into_iter()
        .filter(|choice| callee.as_ref().is_none_or(|name| *name == choice.shown))
        .collect();
    let chosen = match matching.len() {
        1 => matching.pop().expect("one callee"),
        0 => {
            return Err(Failure::not_run(
                "the named callee is not configured for this caller; the user changes it on the Model collaboration page",
            ));
        }
        _ => {
            return Err(Failure::not_run(
                "choose a callee by its offered name; the user configures them on the Model collaboration page",
            ));
        }
    };
    crate::collab::room_for_ask(node, &asker).await?;
    let (born, account) = match chosen.whose {
        Whose::Account { link, account } => {
            let request =
                Request { about: &about, turn: turn.clone(), town: town.as_ref(), label: label.clone(), prompt };
            let born = ask_for_account(node, &link, &account, chosen.started, request).await?;
            (born, Some(fastctx_types::access::HubAccount { hub: link.membership().id.clone(), account }))
        }
        // This computer's own settings, in no network: no account would keep
        // the colleague, so none is asked here yet (`world-colleagues.md`).
        Whose::Computer => {
            return Err(Failure::not_run(fastctx_types::collab_prompt::needs_network(
                crate::goals::colleagues::offered(),
            )));
        }
    };
    let colleague = &born.colleague;
    let action = Action {
        turn,
        at,
        machine: colleague.machine.clone(),
        hand: "ask_colleague".to_string(),
        what: label,
        result: colleague.resident.to_string(),
    };
    if let Some(account) = &account {
        crate::collab::keep_asked(node, &asker, colleague, account).await?;
    }
    record(node, &asker, action).await;
    Ok(born)
}

/// What a resident asks of a colleague.
struct Request<'a> {
    about: &'a About,
    turn: Option<String>,
    town: Option<&'a TownName>,
    label: String,
    prompt: String,
}

/// Starts a callee an account configured, on whichever of its machines the
/// callee lives, once the account may still use its login and the project.
async fn ask_for_account(
    node: &Arc<Node>,
    link: &Arc<fastctx_net::link::Link>,
    account: &fastctx_types::AccountName,
    started: fastctx_types::collab::Started,
    request: Request<'_>,
) -> Result<Born, Failure> {
    let machine = started.callee.login.machine.clone();
    let view = link.view();
    let call_town = node.town_across(link, request.town)?;
    if let Some(town) = &call_town {
        let allowed = view
            .projects
            .iter()
            .find(|project| project.name == *town)
            .is_some_and(|project| view.in_project(account, &project.town));
        if !allowed {
            return Err(Failure::not_run(format!("the account {account} may not use the project {town}")));
        }
    }
    if !view.may_use_login(account, &machine, &started.callee.login.agent, started.callee.login.home.as_deref()) {
        return Err(Failure::not_run(format!(
            "the account {account} can no longer use this callee's login; the user changes it on the Model collaboration page"
        )));
    }
    let here = node.machine();
    if link.view().is_me(&machine) {
        let acting = Acting::one(link.membership().id.clone(), account.clone());
        let address = Address { machine: here.clone(), resident: request.about.id.clone() };
        let (id, waiting) = ask_here(
            node,
            Requester { address, turn: request.turn },
            acting,
            call_town,
            request.label,
            request.prompt,
            started,
            // Asked here at once: the right it works by is read as it is born.
            None,
        )
        .await?;
        return Ok(Born { colleague: Address { machine: here, resident: id }, waiting });
    }
    let lives_on = node.written(link, &machine);
    // A machine before the colleague goals answers Ask with a colleague of
    // one turn and no goal.
    match link.call(&lives_on.name, account, Purpose::Look, RemoteCall::Facts).await {
        // A machine before presets gives every colleague the reviewer's
        // rules, and would start a scout as one.
        Ok(Ok(RemoteReply::Facts(facts))) if facts.goal_colleagues => {
            if !facts.colleague_presets && !started.callee.plain() {
                return Err(Failure::not_run(fastctx_types::collab_prompt::preset_host_old(
                    &lives_on,
                    &started.callee.name,
                )));
            }
        }
        Ok(Ok(_)) => return Err(Failure::not_run(fastctx_types::collab_prompt::colleague_host_old(&lives_on))),
        Ok(Err(failure)) => return Err(Failure { message: format!("on {lives_on}: {}", failure.message), ..failure }),
        // Not reached: the ask below says how, offline included.
        Err(_) => {}
    }
    let call = RemoteCall::Ask {
        asker: request.about.id.clone(),
        requester_turn: request.turn,
        town: call_town,
        label: request.label,
        prompt: request.prompt,
        started,
    };
    let asking = crate::submitted::Asking::begin();
    let reply = loop {
        match link.call(&lives_on.name, account, Purpose::Agents, call.clone()).await {
            Ok(reply) => {
                if let Some(reply) = asking.settled(reply).await {
                    break Ok(reply);
                }
            }
            Err(failure) => break Err(failure),
        }
    };
    match reply {
        Ok(Ok(RemoteReply::Asked { colleague, waiting })) => {
            Ok(Born { colleague: Address { machine: lives_on.name.clone(), resident: colleague }, waiting })
        }
        Ok(Ok(_)) => Err(Failure::new(format!("{lives_on} answered something other than a colleague"))),
        // The far side says where it is changed when that is what to do.
        Ok(Err(failure)) => Err(Failure { message: format!("on {lives_on}: {}", failure.message), ..failure }),
        Err(CallFailure::Offline { last_seen, .. }) => Err(Failure::not_run(format!(
            "{lives_on}, where this callee lives, is offline{}; the user changes it on the Model collaboration page",
            last_seen.map(|at| format!(" (since {at})")).unwrap_or_default()
        ))),
        Err(failure) => Err(Failure::new(format!(
            "asking {lives_on}: {failure}; the user changes it on the Model collaboration page"
        ))),
    }
}

/// A request keeps its sender's turn while another host is being started.
pub(crate) struct Requester {
    pub address: Address,
    pub turn: Option<String>,
}

/// Starts a colleague on this machine for `asker`, which may live on
/// another, with `prompt` as its first words. Returns its id once its
/// thread exists; the words go in after, as its tools may take a while to
/// start.
/// How a colleague's session began: a thread in its Codex login's
/// app-server, or an Antigravity process of its own.
enum Begun {
    Codex { thread: String, model: Option<String> },
    Antigravity(Box<crate::antigravity::open::Begun>),
}

/// Leaves a colleague whose start failed idle, with the reason it shows.
async fn troubled(node: &Arc<Node>, id: &ResidentId, text: String) -> Result<(), Failure> {
    let (node, id) = (node.clone(), id.clone());
    fastctx_platform::task::spawn_blocking(move || {
        node.residents.change_now(&node.world, &id, |now| {
            now.activity = Activity::Idle;
            now.trouble = Some(fastctx_types::residents::Trouble { at: Timestamp::now(), text });
        })
    })
    .await
    .map_err(std::io::Error::other)
    .and_then(|result| result)
    .map_err(|error| Failure::new(error.to_string()))
}

#[allow(clippy::too_many_arguments)]
pub async fn ask_here(
    node: &Arc<Node>,
    requester: Requester,
    acting: Acting,
    town: Option<TownName>,
    label: String,
    prompt: String,
    started: fastctx_types::collab::Started,
    admitted: Option<Vec<fastctx_types::residents::BornAs>>,
) -> Result<(ResidentId, Option<u32>), Failure> {
    let goal = crate::goals::colleagues::offered();
    if goal {
        crate::goals::colleagues::ready(node)?;
    }
    let Requester { address: asker, turn: requester_turn } = requester;
    // One whose work stopped for good asks no colleague here.
    if node.risk.stopped_source(node, &asker) {
        return Err(Failure::refused(format!("{asker} {}", crate::risk::STOPPED)));
    }
    node.residents
        .set_departed(&node.world, &asker, false, None)
        .map_err(|error| Failure::not_run(format!("recording that {asker} returned: {error}")))?;
    if let Some(town) = &town {
        crate::town::access::ready(node, &acting, town).await?;
    }
    // The login it is born in must be one this machine has, so the account
    // the user chose is the one that answers.
    if !node.is_me(&started.callee.login.machine) {
        return Err(Failure::not_run("the configured callee lives on another machine"));
    }
    let agent = started.callee.login.agent.clone();
    match agent.as_str() {
        "claude" => {
            let asked = crate::claude::colleague::Asked { asker, requester_turn, acting, town, label, prompt };
            return crate::claude::colleague::born(node, asked, started, admitted).await;
        }
        "codex" | crate::antigravity::HOST => {}
        other => return Err(Failure::not_run(format!("a {other} login cannot be asked in as a colleague"))),
    }
    // An Antigravity colleague has a process of its own; a Codex one a
    // thread in its login's app-server.
    let antigravity = agent.as_str() == crate::antigravity::HOST;
    let home = crate::homes::listed(node, agent.as_str(), started.callee.login.home.as_deref()).map_err(|failure| {
        Failure::not_run(format!("{}; the user changes it on the Model collaboration page", failure.message))
    })?;
    // Asked before anything of the colleague is kept or its login started.
    crate::logins::workbench::may_start(node, &acting, agent.as_str(), home.as_deref())?;
    // Given its id, and whom it works for and by what right read, before the
    // colleague is kept or its login started.
    let (login, born_as) = {
        let (giving, home, working, agent) = (node.clone(), home.clone(), acting.clone(), agent.clone());
        fastctx_platform::task::blocking(move || {
            let born_as = crate::assists::born_as(&giving, &working, &agent, home.as_deref())?;
            if antigravity {
                return Ok::<_, Failure>((None, born_as));
            }
            let login = crate::logins::ids::codex_born(&giving, home.as_deref());
            crate::assists::evidenced(&born_as, login.as_ref())?;
            Ok::<_, Failure>((login, born_as))
        })
        .await?
    };
    // Let in by one right, it is not born by another (codex-87c8bbd9).
    if admitted.as_ref().is_some_and(|admitted| *admitted != born_as) {
        return Err(Failure::refused(
            "the right the colleague was asked by no longer stands: the assistance or the account it was asked under has changed since",
        ));
    }
    // Held until its record is written (`purges::permit`).
    let _permit = crate::purges::permit(node, &born_as)?;
    let id = node.residents.new_id(&agent)?;
    crate::record_migration::born(node, &id);
    if !antigravity {
        node.codex.home(home.as_deref())?.require_login().await.map_err(|error| {
            Failure::not_run(format!(
                "this callee's Codex login is unavailable: {error}; the user changes it on the Model collaboration page"
            ))
        })?;
    }
    crate::collab::keep(node, &id, &started).await?;
    let options = fastctx_types::agents::SessionOptions {
        mcp_off: Default::default(),
        model: started.callee.model.clone(),
        reasoning_effort: started.callee.effort.clone(),
    };
    crate::session_options::keep(node, &id, &options).await?;
    // Where the requester works is only a first guess at where the colleague
    // speaks from; without it the colleague still chooses its own place.
    if let Err(error) = crate::placement::location::inherit(node, &id, &acting, &asker).await {
        node.log.line(format_args!("starting {id} where its requester works: {}", error.message));
    }
    let origin = Origin::Colleague { asked_by: asker.clone(), label };
    let _birth = crate::here::born(node, &id, acting.clone(), origin.clone(), agent.as_str(), home.as_deref());
    // Until it is claimed below, reports of threads nobody claims are kept;
    // an Antigravity colleague is held still until its process is.
    let _starting = (!antigravity).then(|| crate::codex::starting(node));
    let starting = node.antigravity.starting(&id);
    let _held = if antigravity { Some(starting.lock().await) } else { None };
    let (heard, begun) = if antigravity {
        crate::profile::session::ready(node, &acting).await?;
        let (mut words, context, heard) =
            instructions_parts(node, &id, town.as_ref(), &origin, &acting, true, started.callee.kind()).await?;
        words.push_str(&added_rules(&started));
        let cwd = {
            let (node, town) = (node.clone(), town.clone());
            fastctx_platform::task::blocking(move || standing(&node, town.as_ref())).await?
        };
        let instructions = crate::antigravity::open::Instructions { words, context };
        let begun = crate::antigravity::open::begin(node, &id, &acting, home.as_deref(), cwd, instructions, &options)
            .await
            .map_err(|failure| {
                Failure::new(format!(
                    "starting Antigravity on {}, where colleagues live: {}",
                    node.machine(),
                    failure.message
                ))
            })?;
        (heard, Begun::Antigravity(Box::new(begun)))
    } else {
        let (spec, heard) = thread_spec(node, &id, &origin, town.as_ref(), &acting, home.as_deref()).await?;
        // Still born by that right as the thread is asked for.
        let still = crate::assists::still(node, &acting, &agent, home.as_deref(), &born_as);
        let (thread, model) = node
            .codex
            .session(home.as_deref(), crate::assists::host::kept(node, &id)?.unwrap_or(false))?
            .start_thread(spec, still.ask())
            .await
            .map_err(|error| {
                still.refused().unwrap_or_else(|| {
                    Failure::new(format!("starting Codex on {}, where colleagues live: {error}", node.machine()))
                })
            })?;
        (heard, Begun::Codex { thread, model })
    };
    let (session, model, client, version) = match &begun {
        Begun::Codex { thread, model } => (thread.clone(), model.clone(), "codex app-server", String::new()),
        Begun::Antigravity(begun) => (
            begun.session.clone(),
            begun.model.clone(),
            "agy acp",
            begun.conversation.version().unwrap_or_default(),
        ),
    };
    let born_at = Timestamp::now();
    let about = About {
        side: false,
        forked_from: None,
        mcp_off: Default::default(),
        idle_compaction: Default::default(),
        id: id.clone(),
        host: Host { agent, client: client.to_string(), version },
        machine: node.machine(),
        born_at,
        origin,
        session: Some(session.clone()),
        world_started: true,
        native_resumed: false,
        model,
        acting,
        focus: Default::default(),
        home,
        login,
        born_as: Some(born_as),
        callee: Some(started.callee.name.clone()),
        born_shared: crate::timeline::born_shared::now(node),
    };
    let now = Now {
        activity: Activity::Busy,
        since: born_at,
        turn: None,
        last_turn: None,
        owed: Default::default(),
        answering: Vec::new(),
        trouble: None,
        desk: false,
        desk_since: None,
        waiting_for_user: false,
        waiting_since: None,
        title: None,
        last_tool_at: None,
        first_words: None,
        last_said: None,
        last_compacted: false,
        last_heard_user: None,
        asked: None,
        told: None,
    };
    if let Some(town) = &town {
        crate::town::access::check(node, &about.acting, town)?;
    }
    let (creating, born, at) = (node.clone(), about.clone(), town.clone());
    let created = fastctx_platform::task::spawn_blocking(move || creating.residents.create(&creating.world, born, at, now))
        .await
        .map_err(std::io::Error::other)
        .and_then(|result| result)
        .map_err(|error| Failure::new(format!("recording the colleague: {error}")));
    if let Err(failure) = created {
        if let Begun::Antigravity(begun) = &begun {
            begun.conversation.kill();
        }
        return Err(failure);
    }
    // An Antigravity colleague's process is held for it at once, so nothing
    // that fails after leaves it behind.
    let thread = match begun {
        Begun::Antigravity(begun) => {
            begun.keep(node, &id, &options)?;
            None
        }
        Begun::Codex { thread, .. } => Some(thread),
    };
    // Its asker's work stopped for good as it was being born: it stops too.
    crate::risk::born_for(node, &id, &asker).await?;
    crate::context::instructed(node, &id, &heard).await.map_err(|error| Failure::new(error.to_string()))?;
    if goal && let Err(failure) = crate::goals::colleagues::open(node, &id, &asker, &prompt).await {
        troubled(node, &id, failure.message.clone()).await?;
        return Err(Failure::new(fastctx_types::collab_prompt::goal_failed(&id, failure)));
    }
    node.residents.set_instructed(&id, heard);
    if let Some(thread) = &thread {
        crate::codex::claim(node, thread, &id).await;
    }
    let directory = node.world.conversation(&id);
    let asked = MessageLine {
        at: born_at,
        what: MessageKind::Asked { from: asker.clone(), text: prompt.clone(), requester_turn },
    };
    // The request is kept before the asker hears of the colleague: a node
    // that stops before it goes in finds it, and puts it in then.
    let first = Pending {
        delivery: Delivery {
            id: speech::new_id("words"),
            at: born_at,
            notice: Notice::Words {
                from: Speaker::Resident { address: asker.clone() },
                text: prompt,
                goal_report: None,
                goal_question: None,
                told: None,
            },
        },
        // Working toward a goal, the colleague hands back its conclusion,
        // and the turns it goes on with on its own wake no one; without
        // one, the end of the turn these words start is its answer.
        readers: if goal { Vec::new() } else { vec![asker.clone()] },
        state: PendingState::Waiting,
        working: false,
        session: None,
        since: None,
    };
    let (recording, kept_directory, kept_first) = (node.clone(), directory.clone(), first.clone());
    let kept = fastctx_platform::task::spawn_blocking(move || {
        if let Err(error) = crate::residents::append_message(&kept_directory, &asked) {
            recording.log.line(format_args!("recording the colleague's first request: {error}"));
        }
        crate::inbox::keep(&kept_directory, &kept_first)
    })
    .await
    .map_err(std::io::Error::other)
    .and_then(|result| result);
    if let Err(error) = kept {
        troubled(node, &id, error.to_string()).await?;
        return Err(Failure::new(fastctx_types::collab_prompt::first_request_failed(&id, error)));
    }
    // Whether its first turn may begin now, or waits for its callee or its
    // login to have room, the asker hears at once; the words go in as they
    // may either way.
    let waiting = crate::turn_slots::admit(node, &id, &about).err().map(|queued| queued.ahead);
    let (node, colleague) = (node.clone(), id.clone());
    let answering = node.handoff.call();
    fastctx_platform::task::spawn(async move {
        let Some(_answering) = answering else { return };
        let why = match speech::hand_over(&node, &colleague, &about, &directory, first.clone()).await {
            Ok(
                Landed::NewTurn { .. }
                | Landed::JoinedTurn { .. }
                | Landed::Sent
                | Landed::Handed { .. }
                | Landed::Uncertain { .. },
            ) => return,
            // Kept on its way, as for room in its login or a release being
            // put in: it goes in when it may.
            Ok(Landed::Waiting { answered: true, .. }) => return,
            Ok(Landed::Waiting { why, .. }) => why.unwrap_or_else(|| "its session could not be reached".to_string()),
            Err(failure) => failure.message,
        };
        // Its first turn never began; the goal classifies this failure and decides what follows.
        crate::turns::unsettled(&node, &colleague, &directory, first, TurnHow::Failed, why.clone()).await;
        crate::turns::ended(
            &node,
            &colleague,
            "",
            fastctx_types::session::TurnEnd {
                facts: None,
                error: None,
                how: TurnHow::Failed,
                reason: Some(why),
                duration_ms: None,
                last_message: None,
            },
        )
        .await;
    });
    Ok((id, waiting))
}

/// What a thread the World holds is started and resumed with: where it is,
/// with its town's map, and whom it works for, and the World's tools under
/// its own name. Also what it is told of its town by that. `home` is the
/// Codex login it is of, none for the default one here; a login assisting
/// another account goes without the hands that work this machine's screen
/// and browser, and has its own instruction and extension home.
pub async fn thread_spec(
    node: &Arc<Node>,
    id: &ResidentId,
    origin: &Origin,
    town: Option<&TownName>,
    acting: &Acting,
    home: Option<&std::path::Path>,
) -> Result<(ThreadSpec, Heard), Failure> {
    crate::profile::session::ready(node, acting).await?;
    thread_spec_settled(node, id, origin, town, acting, home).await
}

/// `thread_spec` once the hubs of `acting` gave their word on it
/// (`crate::profile::session::ready`): nothing of it waits for a hub, so
/// one holding the conversation's gate holds it over no wait outside.
pub(crate) async fn thread_spec_settled(
    node: &Arc<Node>,
    id: &ResidentId,
    origin: &Origin,
    town: Option<&TownName>,
    acting: &Acting,
    home: Option<&std::path::Path>,
) -> Result<(ThreadSpec, Heard), Failure> {
    let here = node.machine();
    let (preparing, resident, scope, login, project) =
        (node.clone(), id.clone(), acting.clone(), home.map(std::path::Path::to_path_buf), town.cloned());
    let (assisting, cwd) = fastctx_platform::task::spawn_blocking(move || {
        let assisting = crate::assists::host::starting(&preparing, &resident, &scope)?;
        let host = preparing.codex.session(login.as_deref(), assisting)?;
        let cwd = match host.assisted_cwd() {
            Some(cwd) => cwd.to_path_buf(),
            None => standing(&preparing, project.as_ref())?,
        };
        Ok::<_, Failure>((assisting, cwd))
    })
    .await
    .map_err(|error| Failure::new(error.to_string()))??;
    let binary = node.fastctx.clone();
    let address = Address { machine: here.clone(), resident: id.clone() };
    let env = vec![
        ("FASTCTX_HOME".to_string(), node.root.to_string_lossy().into_owned()),
        ("FASTCTX_RESIDENT".to_string(), address.tag()),
        ("FASTCTX_AGENT_HOME".to_string(), home.map(|home| home.to_string_lossy().into_owned()).unwrap_or_default()),
    ];
    // A colleague's last words go to the agent that asked it, so it answers
    // the user with message_user; a session the user opened answers in its
    // own last words, and only it asks colleagues.
    let mut tools = vec!["run", "message_colleague"];
    // A colleague's thread is listed under its task; a session the user
    // opens is named by whichever client shows it first, as Codex does.
    let name = match origin {
        Origin::Colleague { label, .. } => {
            tools.push(fastctx_types::voice::TOOL);
            Some(label.clone()).filter(|label| !label.trim().is_empty())
        }
        Origin::User => {
            tools.push("ask_colleague");
            None
        }
    };
    let config = codex::world_tools(&binary, &env, &tools, fastctx_hands::run::window::BUDGET);
    let (preparing, resident, scope, login) =
        (node.clone(), id.clone(), acting.clone(), home.map(std::path::Path::to_path_buf));
    let (config, user_mcp, started) = fastctx_platform::task::spawn_blocking(move || {
        let mut config = config;
        let started = crate::collab::started(&preparing, &resident)?;
        if !assisting && started.as_ref().is_some_and(|started| !started.callee.screen) {
            let config_home = login.as_deref().unwrap_or_else(|| preparing.codex.default().config_home());
            let (servers, plugins) = codex::desktop_hands(config_home).map_err(Failure::new)?;
            codex::without_desktop(&mut config, &servers, &plugins);
        }
        let user_mcp = crate::profile::session::codex(&preparing, &resident, &scope, &mut config)?;
        crate::session_options::configure(&mut config, crate::session_options::read(&preparing, &resident)?);
        if assisting {
            codex::assisted::configure_thread(&mut config);
        }
        // Codex's memories are its login's, kept only for threads of this
        // computer's own accounts (`crate::assists::own_accounts`).
        if !crate::assists::own_accounts(&preparing, &scope) {
            config["features"]["memories"] = false.into();
            config["memories"] = serde_json::json!({"generate_memories": false, "use_memories": false});
        }
        Ok::<_, Failure>((config, user_mcp, started))
    })
    .await
    .map_err(|error| Failure::new(error.to_string()))??;
    let kind = started.as_ref().map(|started| started.callee.kind()).unwrap_or_default();
    let (mut developer_instructions, heard) = instructions(node, id, town, origin, acting, true, kind).await?;

    if let Some(started) = &started {
        developer_instructions.push_str(&added_rules(started));
    }
    // What Code Mode needs before a long answer is seen whole, last, as in
    // the guidance file: a thread started here may have no such file.
    developer_instructions.push('\n');
    developer_instructions.push_str(fastctx_install::briefing::CODEX_EXEC);
    Ok((
        ThreadSpec {
            native_resume: false,
            user_mcp,
            owner: Address { machine: node.machine(), resident: id.clone() },
            cwd,
            developer_instructions,
            config,
            name,
            choices: node.world.conversation(id).choices(),
        },
        heard,
    ))
}

/// What the account adds to the World's rules for a colleague born of
/// `started`: for its preset, then for every callee; each after an empty
/// line, nothing where it adds nothing.
pub(crate) fn added_rules(started: &fastctx_types::collab::Started) -> String {
    [started.callee.rules(), started.rules.as_str()]
        .into_iter()
        .filter(|added| !added.trim().is_empty())
        .map(|added| format!("\n\n{added}"))
        .collect()
}

/// How far into its town's ledger a resident is told of it, as of now.
pub fn heard_now(node: &Node, town: Option<&TownName>) -> std::io::Result<Heard> {
    let ledger = match town {
        Some(town) => crate::ledger::seq(&node.world, town)?,
        None => 0,
    };
    Ok(Heard { scratch: None, context: None, user_prompt: None, town: town.cloned(), ledger })
}

/// The town's bookkeeping directory, where a resident the World starts
/// stands: it means nothing to the resident, but groups a town's sessions
/// together in the hosts' own lists (`world-town.md`).
pub(crate) fn standing(node: &Node, town: Option<&TownName>) -> Result<PathBuf, Failure> {
    let directory = node.world.standing(town);
    fastctx_platform::ensure_private_dir(&directory)
        .map_err(|error| Failure::new(format!("making {}: {error}", directory.display())))?;
    Ok(directory)
}

/// What a resident the World starts is told of itself, as Codex's developer
/// instructions or Claude's system prompt, which outlive compaction: who it
/// is, its hands, and its town's record. Also what it is told of its town by
/// that: how far into the ledger, read before the record so nothing written
/// meanwhile goes unsaid.
///
/// A Claude session's plugin gives it its town's record, as it is each time
/// Claude Code reads its context (`town::instructions`); for it, `record`
/// is false and the instructions leave the record out. `kind` is the preset
/// a colleague was asked as, whose rules it is given.
pub(crate) async fn instructions(
    node: &Arc<Node>,
    id: &ResidentId,
    town: Option<&TownName>,
    origin: &Origin,
    acting: &Acting,
    record: bool,
    kind: fastctx_types::collab_presets::Kind,
) -> Result<(String, Heard), Failure> {
    let (words, context, heard) = instructions_parts(node, id, town, origin, acting, record, kind).await?;
    Ok((joined(&words, &context), heard))
}

/// The two parts of what `instructions` tells: who it is and its hands, and
/// its town's record and the rest of its context, none where `record` is
/// false; and what it is told of its town by that.
pub(crate) async fn instructions_parts(
    node: &Arc<Node>,
    id: &ResidentId,
    town: Option<&TownName>,
    origin: &Origin,
    acting: &Acting,
    record: bool,
    kind: fastctx_types::collab_presets::Kind,
) -> Result<(String, String, Heard), Failure> {
    let mut heard = ledger_heard(node, town).await?;
    let words = words(id, town, origin, record, kind);
    let (context, receipt) = crate::context::prepare(node, id, town, origin, acting).await?;
    heard.context = record.then_some(receipt);
    Ok((words, if record { context } else { String::new() }, heard))
}

/// What a resident the World holds is told as its host takes it up again
/// with instructions given anew (Antigravity's `systemPrompt.append` holds on
/// resume): `words`, then its context as it stands now, read without asking
/// anyone; and what it is told of its town by that.
pub(crate) async fn instructions_again(
    node: &Arc<Node>,
    id: &ResidentId,
    town: Option<&TownName>,
    words: &str,
) -> Result<(String, Heard), Failure> {
    let mut heard = ledger_heard(node, town).await?;
    let (context, receipt) = crate::context::current(node, id).await?;
    heard.context = Some(receipt);
    Ok((joined(words, &context), heard))
}

/// Instructions as their words, then their context where there is any.
pub(crate) fn joined(words: &str, context: &str) -> String {
    if context.is_empty() { words.to_string() } else { format!("{words}\n\n{context}") }
}

async fn ledger_heard(node: &Arc<Node>, town: Option<&TownName>) -> Result<Heard, Failure> {
    let (reading, town) = (node.clone(), town.cloned());
    fastctx_platform::task::blocking(move || heard_now(&reading, town.as_ref()))
        .await
        .map_err(|error| Failure::new(format!("reading the town's ledger: {error}")))
}

pub(crate) fn words(
    id: &ResidentId,
    town: Option<&TownName>,
    origin: &Origin,
    record: bool,
    kind: fastctx_types::collab_presets::Kind,
) -> String {
    let given = if record { "Its record follows" } else { "Its record comes with your context" };
    let place = match (town, origin) {
        (Some(town), _) => format!(
            " You work in the user's project {town}: a fastctx project, which is not a folder or a repository but a named piece of work that can span several machines. {given}: the user's instructions for all work in it, which you follow, its machines, and where its code and data are on each."
        ),
        (None, Origin::User) => " When the user names the project to work on, enter it with `fastctx project enter NAME` (`fastctx project list` lists them).".to_string(),
        (None, Origin::Colleague { .. }) => String::new(),
    };
    let working = match origin {
        Origin::Colleague { asked_by, .. } => {
            format!("{} asked you to do this work.\n\n{}", asked_by.resident, kind.rules())
        }
        // Who the session is to the user: an agent whose last words in a
        // turn are its answer, whoever began the turn (`world-voice.md`,
        // 交给模型的话).
        Origin::User => "The user started this conversation from fastctx and gave you the work in it. Do it for them the way a capable colleague does work handed over. They read this conversation: what you write at the end of a turn is your answer to them. Some turns start without them: a job you left running ends, a sentinel you left reports, a colleague hands back its answer. Carry the work on; what you end such a turn with is what they find when they come back.".to_string(),
    };
    // Where scripts run is said by the machines `run`'s description lists,
    // never by where the session lives (`world-run.md`, 脚本在哪台机器上跑).
    let runs =
        "It runs a bash script on one of the machines its description lists, the script written as one `on MACHINE`";
    format!(
        "You are {id}, an agent session.{place}\n\n{working}\n\nWork through the `run` tool; it is your only shell, editor and image viewer. {runs}; `fastctx view` shows files, images and documents, and `edit` and `write` change files. Its description says how. Paths are absolute, each the path on its own machine, written like C:/Users/me on Windows. A script still running when its call stops waiting (15 seconds by default) goes on by itself in the background; when it ends you are told automatically, with its exit status and last lines, while you work or after you end your turn."
    )
}

/// Words from `from`, a resident of this machine, to `to`, on any machine.
/// A colleague's go to the agent that asked it alone, and owe nothing back
/// (`crate::voice::tell_asker`).
pub async fn message(
    node: &Arc<Node>,
    from: ResidentId,
    to: ResidentId,
    to_machine: Option<Written>,
    text: String,
    login: Option<&fastctx_types::collab::Caller>,
) -> Result<(Address, Landed), Failure> {
    if let Some((asker, _)) = crate::voice::asker_of(node, &from) {
        // Its asker's machine under any name it had or has: renamed since the
        // colleague was asked for, it is named as it is now.
        let elsewhere = |machine: &Written| !node.every_name(&asker.machine).contains(&machine.name);
        if to != asker.resident || to_machine.as_ref().is_some_and(elsewhere) {
            return Err(Failure::not_run(fastctx_types::collab_prompt::only_asker(&asker.resident)));
        }
        let at = Timestamp::now();
        let turn = node.residents.now(&from).and_then(|now| now.turn);
        let asker = crate::voice::tell_asker(node, &from, &text, &[]).await?;
        let action = Action {
            turn,
            at,
            machine: asker.machine.clone(),
            hand: "message_colleague".to_string(),
            what: asker.resident.to_string(),
            result: "sent".to_string(),
        };
        record(node, &from, action).await;
        return Ok((asker, Landed::Sent));
    }
    let choices = crate::collab::require(node, &from, login).await?;
    let at = Timestamp::now();
    let turn = node.residents.now(&from).and_then(|now| now.turn);
    let machine = match to_machine {
        Some(machine) => machine,
        None => locate(node, &from, &to).await?,
    };
    let to = Address { machine: machine.name.clone(), resident: to };
    let acting = match crate::collab::asked_account(node, &from, &to).await? {
        Some(account) if node.serves(&choices.acting, &account.hub, &account.account) => {
            Acting::one(account.hub, account.account)
        }
        Some(_) => {
            return Err(Failure::not_run(
                "model collaboration no longer enables this caller for the colleague's account; the user changes it on the Model collaboration page",
            ));
        }
        None => choices.acting,
    };
    if node.is_here(&machine) {
        let (recipient, _) = node
            .residents
            .about(&to.resident)
            .ok_or_else(|| Failure::not_run(format!("no resident {} lives here", to.resident)))?;
        // A colleague this computer's own settings started works for its
        // user, as the sessions those settings let ask do.
        let own = matches!((&acting, &recipient.acting), (Acting::Here, Acting::Here));
        let shares = own
            || node.links().iter().any(|link| {
                node.accounts_on(link, &acting)
                    .iter()
                    .any(|account| node.serves(&recipient.acting, &link.membership().id, account))
            });
        if !shares {
            return Err(Failure::not_run(
                "this colleague works for none of the accounts that enable collaboration for this caller",
            ));
        }
    }
    deliver(node, from, to, machine, text, acting, turn, at, "message_colleague").await
}

/// `fastctx talk` from `from`, a conversation of this machine that is no
/// colleague: its words to another it may act on (`town::voice`), owed the
/// end of the turn they go into.
pub async fn talk_from(
    node: &Arc<Node>,
    from: ResidentId,
    to: ResidentId,
    to_machine: Option<Written>,
    text: String,
) -> Result<(Address, Landed), Failure> {
    let acting =
        crate::here::acting(node, &from).ok_or_else(|| Failure::not_run(format!("no resident {from} lives here")))?;
    let at = Timestamp::now();
    let turn = node.residents.now(&from).and_then(|now| now.turn);
    let machine = match to_machine {
        Some(machine) => machine,
        None => locate(node, &from, &to).await?,
    };
    let to = Address { machine: machine.name.clone(), resident: to };
    deliver(node, from, to, machine, text, acting, turn, at, "talk").await
}

/// Words of `from`, of this machine, to `to` on `machine`, said as `acting`
/// and recorded among `from`'s actions as done by `hand`.
#[allow(clippy::too_many_arguments)]
async fn deliver(
    node: &Arc<Node>,
    from: ResidentId,
    to: Address,
    machine: Written,
    text: String,
    acting: Acting,
    turn: Option<String>,
    at: Timestamp,
    hand: &str,
) -> Result<(Address, Landed), Failure> {
    let sender = Address { machine: node.machine(), resident: from.clone() };
    let notice = Notice::Words {
        from: Speaker::Resident { address: sender.clone() },
        text,
        goal_report: None,
        goal_question: None,
        told: None,
    };
    let landed =
        speech::tell_at(node, &acting, &to, &machine, speech::new_id("words"), notice, Owed::Speaker(sender)).await?;
    let result = match &landed {
        Landed::NewTurn { .. } => "started a turn".to_string(),
        Landed::JoinedTurn { .. } => "joined its turn".to_string(),
        Landed::Waiting { .. } => "waiting for it".to_string(),
        Landed::Sent => "sent".to_string(),
        Landed::Handed { .. } => "handed to its session".to_string(),
        Landed::Uncertain { why } => format!("acceptance unknown: {why}"),
    };
    let action =
        Action { turn, at, machine: to.machine.clone(), hand: hand.to_string(), what: to.resident.to_string(), result };
    record(node, &from, action).await;
    Ok((to, landed))
}

/// Which machine the resident `to` lives on, for words from `from`: the
/// machine `from` asked it on, when it did; this machine, when it lives
/// here; otherwise whichever machine says it lives there.
async fn locate(node: &Arc<Node>, from: &ResidentId, to: &ResidentId) -> Result<Written, Failure> {
    let here = node.machine();
    let actions = node.world.conversation(from).actions();
    let asked = fastctx_platform::task::spawn_blocking({
        let to = to.to_string();
        move || asked_on(&actions, &to)
    })
    .await
    .map_err(|error| Failure::new(format!("reading what was asked: {error}")))?;
    if let Some(machine) = asked {
        return Ok(machine.into());
    }
    if node.residents.about(to).is_some() {
        return Ok(here.into());
    }
    find(node, from, to).await
}

/// Which other machine says the resident `to` lives there, of those
/// `from`, a resident here, may look at. One id on several machines is said
/// as it is, never chosen between.
pub async fn find(node: &Arc<Node>, from: &ResidentId, to: &ResidentId) -> Result<Written, Failure> {
    let here = node.machine();
    let acting = node.residents.about(from).map(|(about, _)| about.acting).unwrap_or_default();
    find_for(node, &acting, to).await.map_err(|failure| {
        if node.connected_anywhere() { failure } else { Failure::new(format!("no resident {to} lives on {here}")) }
    })
}

/// Which machine `acting` may look at says the resident `to` lives there.
pub async fn find_for(node: &Arc<Node>, acting: &Acting, to: &ResidentId) -> Result<Written, Failure> {
    let machines = crate::around::reachable_each(node, acting, Purpose::Look);
    let heard =
        crate::around::ask_known(machines, |_| RemoteCall::Find { resident: to.clone() }, crate::around::SEARCHED)
            .await;
    let mut found = Vec::new();
    let mut unanswered = Vec::new();
    for answers in fastctx_net::around::answers::collect(heard) {
        let (source, lives_here, missing) = answers.find();
        if lives_here {
            found.push(source.written);
        }
        unanswered.extend(missing);
    }
    // One machine says it lives there: that is where it is, whoever else did
    // not answer. A resident's id is its own; a second one of the same id
    // behind an account that did not answer is not a reason to refuse the
    // one found. Only when none is found does who did not answer matter.
    let names = found.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ");
    match found.as_slice() {
        [machine] => Ok(machine.clone()),
        [] if unanswered.is_empty() => Err(Failure::new(format!("no machine that answered has a resident {to}"))),
        [] => Err(Failure::new(format!(
            "no machine that answered has a resident {to}; not answered: {}",
            unanswered.join("; ")
        ))),
        _ => Err(Failure::new(format!(
            "{to} lives on more than one machine ({names}); name the one you mean as {to}@<machine>"
        ))),
    }
}

/// A resident of this machine that the user opened left. Its colleagues
/// here that are idle go to sleep, and those working sleep once their turn
/// ends; machines it asked colleagues on are told by letter.
pub fn left(node: &Arc<Node>, resident: ResidentId) {
    let node = node.clone();
    fastctx_platform::task::spawn(async move {
        let address = Address { machine: node.machine(), resident: resident.clone() };
        // Its colleagues were asked for under the name this machine had then.
        for machine in node.every_name(&address.machine) {
            let named = Address { machine, resident: resident.clone() };
            if let Err(error) = node.residents.sleep_colleagues(&node.world, &named) {
                node.log.line(format_args!("putting {named}'s idle colleagues to sleep: {error}"));
            }
        }
        let Some((about, _)) = node.residents.about(&resident) else { return };
        let acting = about.acting;
        let actions = node.world.conversation(&resident).actions();
        let machines =
            fastctx_platform::task::spawn_blocking(move || asked_machines(&actions)).await.unwrap_or_default();
        for machine in machines.into_iter().filter(|machine| *machine != address.machine) {
            let id = speech::fixed_id("left", &[resident.as_str(), &Timestamp::now().as_millisecond().to_string()]);
            let letter = Letter::Left { resident: resident.clone() };
            let (sending, acting, to) = (node.clone(), acting.clone(), Written::from(&machine));
            let sent =
                fastctx_platform::task::blocking(move || crate::letters::send(&sending, &acting, &to, id, letter))
                    .await;
            if let Err(error) = sent {
                node.log.line(format_args!("telling {machine} that {resident} left: {error}"));
            }
        }
    });
}

/// A resident of another machine that asked for colleagues here left.
pub fn departed(node: &Node, asker: Address, letter: (&str, &crate::letters::Identity)) -> std::io::Result<()> {
    node.residents.set_departed(&node.world, &asker, true, Some(letter))
}

/// The machines a resident asked colleagues on, from its `actions`.
fn asked_machines(actions: &std::path::Path) -> Vec<MachineName> {
    let mut machines: Vec<_> = crate::residents::activity::asked(actions, None)
        .unwrap_or_default()
        .into_iter()
        .map(|action| action.machine)
        .collect();
    machines.sort();
    machines.dedup();
    machines
}
fn asked_on(actions: &std::path::Path, to: &str) -> Option<MachineName> {
    crate::residents::activity::asked(actions, Some(to)).ok()?.into_iter().next().map(|action| action.machine)
}

async fn record(node: &Arc<Node>, resident: &ResidentId, action: Action) {
    let (world, resident) = (node.world.clone(), resident.clone());
    let recorded =
        fastctx_platform::task::spawn_blocking(move || crate::residents::record_action(&world, &resident, &action))
            .await;
    if let Ok(Err(error)) | Err(error) = recorded.map_err(std::io::Error::other) {
        node.log.line(format_args!("recording an action: {error}"));
    }
    node.shown_changed();
}
