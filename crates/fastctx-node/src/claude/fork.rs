//! A fork is a newly born resident, carrying its own World identity and
//! instructions, in the source resident's town on this machine.

use std::sync::Arc;

use fastctx_hosts::claude::{self, background};
use fastctx_types::ipc::Failure;
use fastctx_types::residents::{About, Host, Origin};
use fastctx_types::session::control::Controlled;
use fastctx_types::{Address, ResidentId};
use jiff::Timestamp;
use serde_json::json;

use crate::Node;

pub async fn fork(
    node: &Arc<Node>,
    resident: &ResidentId,
    through: Option<String>,
    side: bool,
) -> Result<Controlled, Failure> {
    if let Some(why) = super::fork_ready::pending(node, resident)? {
        return Err(Failure::new(why));
    }
    // The action gate keeps source mutations ordered. Host replies must be
    // consumed before taking the birth gate: their reader also registers sessions.
    node.residents.active(resident)?;
    let (source, town) = node.residents.about(resident).ok_or_else(|| Failure::new("unknown resident"))?;
    if let Some(town) = &town {
        crate::town::access::ready(node, &source.acting, town).await?;
    }
    let session =
        source.session.ok_or_else(|| Failure::new("Claude has not identified the source conversation yet"))?;
    super::history::wait_stored(node, &session).await.map_err(Failure::new)?;
    // Saved request choices, rather than a fallback's resolved model, belong
    // to the fork. The same selection is passed through the official CLI.
    let running = super::control::running(node, resident)?;
    let selection = super::control::selection(node, resident, running).await?;
    // It goes on with the source's model while its login offers it, else
    // with the one the login starts on (`world-gui.md`, 对话).
    crate::logins::claude_catalog::prepare(node, source.home.as_deref()).await;
    let offering = crate::logins::models::Offering::of(node, source.home.as_deref())?;
    let profile = crate::profile::session::get(node, &source.acting);
    let (model, effort) = offering.kept_or_starting(
        selection.model,
        selection.reasoning_effort,
        profile.claude.get("model").and_then(serde_json::Value::as_str),
    )?;
    let (model, effort) = (Some(model), effort);
    let mut checkpoints = if running {
        Some(super::control::invoke(node, resident, json!({"do":"checkpoint_export"})).await?)
    } else {
        let path = fastctx_hosts::claude::control::directory(node.world.path(), &session).join("checkpoints.json");
        fastctx_hosts::claude::control::read_message_if_present(&path).map_err(failure)?
    }
    .filter(|value| value["full"] == true);
    let checkpoint = match &through {
        Some(turn) if running => {
            Some(super::control::invoke(node, resident, json!({"do":"checkpoint", "through":turn})).await?)
        }
        Some(turn) => {
            let checkpoints = checkpoints
                .as_ref()
                .ok_or_else(|| Failure::new("this session has no complete saved message prefix"))?;
            let point = &checkpoints["turns"][turn];
            let count: usize = point["after"]
                .as_u64()
                .ok_or_else(|| Failure::new("this turn has no saved message checkpoint"))?
                .try_into()
                .map_err(|_| Failure::new("Claude checkpoint exceeds this platform"))?;
            let hashes = checkpoints["messages"]
                .as_array()
                .filter(|hashes| count > 0 && count <= hashes.len())
                .ok_or_else(|| Failure::new("this turn has no retained message prefix"))?;
            Some(json!({"hashes": &hashes[..count], "retained_until":point["after_uuid"]}))
        }
        None => None,
    };
    let (reading, parent, history_session, retained_through) =
        (node.clone(), resident.clone(), session.clone(), through.clone());
    let inherited = fastctx_platform::task::spawn_blocking(move || {
        super::fork_history::retained(&reading, &parent, &history_session, retained_through.as_deref())
    })
    .await
    .map_err(|error| Failure::new(error.to_string()))??;
    let id = node.residents.new_id(&source.host.agent)?;
    crate::record_migration::born(node, &id);
    let target_place = Arc::new(node.places.using(id.as_str()).await);
    let launching = super::command(node, source.home.as_deref())?;
    // It is born in the login it is started in, as it is started, given its
    // id before it is recorded, working for its source's accounts by the
    // right they have now.
    let (login, born_as) = {
        let (giving, env, working, agent, home) = (
            node.clone(),
            launching.env.clone(),
            source.acting.clone(),
            source.host.agent.clone(),
            source.home.clone(),
        );
        crate::assists::preparing(node, &source.acting, move || {
            let born_as = crate::assists::born_as(&giving, &working, &agent, home.as_deref())?;
            let login = crate::logins::ids::claude_started(&giving, &env);
            crate::assists::evidenced(&born_as, login.as_ref())?;
            Ok::<_, Failure>((login, born_as))
        })
        .await?
    };
    // Held until its session is started and recorded (`purges::permit`).
    let _permit = crate::purges::permit(node, &born_as)?;
    super::oldest::check(node, &launching).await?;
    let super::Command { program, env, .. } = launching;
    let (words, heard) = crate::colleagues::instructions(
        node,
        &id,
        town.as_ref(),
        &Origin::User,
        &source.acting,
        false,
        Default::default(),
    )
    .await?;
    let directory = node.world.conversation(&id);
    crate::focus::open(node, &directory, &source.acting, &source.focus).await?;
    super::fork_ready::begin(node, &id)?;
    crate::profile::session::ready(node, &source.acting).await?;
    let assisting = crate::assists::host::starting(node, &id, &source.acting)?;
    // Where its parent of the same login started, where Claude Code finds it.
    let cwd = super::start_dir(node, town.as_ref(), assisting, &env)?;
    let at = Timestamp::now();
    // Read again as Claude Code is about to be asked to fork.
    let (born_home, born) = (source.home.clone(), born_as.clone());
    let about = About {
        forked_from: Some(Address { machine: node.machine(), resident: resident.clone() }),
        side,
        private_chat: source.private_chat,
        mcp_off: source.mcp_off.clone(),
        idle_compaction: Default::default(),
        id: id.clone(),
        host: Host { agent: source.host.agent, client: "claude-code".into(), version: source.host.version },
        machine: node.machine(),
        born_at: at,
        origin: Origin::User,
        session: None,
        world_started: true,
        native_resumed: false,
        model: model.clone(),
        acting: source.acting.clone(),
        focus: source.focus,
        home: source.home,
        login,
        born_as: Some(born_as),
        callee: None,
        born_shared: crate::timeline::born_shared::now(node),
    };
    let mut now = crate::residents::idle(at);
    now.activity = fastctx_types::residents::Activity::Busy;
    if let Some(town) = &town {
        crate::town::access::check(node, &about.acting, town)?;
    }
    // A source sealed meanwhile is forked no more.
    node.residents.active(resident)?;
    node.residents.create(&node.world, about, town.clone(), now).map_err(failure)?;

    let completion = async {
        crate::context::instructed(node, &id, &heard).await.map_err(|error| Failure::new(error.to_string()))?;
        node.residents.set_instructed(&id, heard);
        crate::session_options::keep(
            node,
            &id,
            &fastctx_types::agents::SessionOptions {
                model: model.clone(),
                reasoning_effort: effort.clone(),
                private_chat: source.private_chat,
                mcp_off: source.mcp_off.clone(),
            },
        )
        .await?;
        let settings = directory.claude_settings();
        let instructions = directory.claude_instructions();
        fastctx_platform::disk::write(&settings, super::settings_json(&id))
            .and_then(|()| fastctx_platform::disk::write(&instructions, words))
            .map_err(failure)?;
        let mcp = crate::profile::session::load_claude(node, &id, true).await?;
        let plugin = claude::plugin_dir(node.world.path());
        let world = node.world.path().to_path_buf();
        node.residents.active(resident)?;
        // The source's prefix is copied and read off the runtime's threads:
        // a record of hundreds of MB takes a while.
        let snapshot = match checkpoint.clone() {
            Some(point) => {
                let (working, source, folder) = (node.clone(), session.clone(), directory.path().to_path_buf());
                let mut carried = checkpoints.take();
                let (made, carried) = fastctx_platform::task::spawn_blocking(move || {
                    let made = super::fork_source::prefix(&working, &source, &folder, &point, &mut carried);
                    (made, carried)
                })
                .await
                .map_err(|error| Failure::new(error.to_string()))?;
                checkpoints = carried;
                Some(made?)
            }
            None => None,
        };
        let source_session = match &snapshot {
            Some(path) => {
                path.to_str().ok_or_else(|| Failure::new("the fork source path is not valid Unicode"))?.to_owned()
            }
            None => session.clone(),
        };
        let expected = super::fork_carried::expected(node, &session, snapshot.as_deref()).await?;
        let selected_model = model.clone();
        let selected_effort = effort.clone();

        // The source's gate is tried under the births gate, and when busy
        // waited for outside it before the births gate is asked again: a
        // launch holding births waits on no conversation (`world-concurrency.md`).
        let gate = node.residents.management(resident)?;
        let (birth, source_guard) = loop {
            let birth = node.claude.births.read().await;
            match gate.try_read_owned() {
                Ok(source) => break (birth, std::sync::Arc::new(source)),
                Err(_) => {
                    drop(birth);
                    drop(crate::gate_waits::shared_owned(node, resident, &gate).await?);
                }
            }
        };
        if let Err(refusal) = node.residents.active(resident) {
            // Sealed meanwhile: nothing of it goes into the fork.
            if let Some(snapshot) = &snapshot {
                let removed = fastctx_platform::disk::remove_file(snapshot)
                    .and_then(|()| snapshot.parent().map_or(Ok(()), fastctx_platform::disk::remove_dir));
                if let Err(error) = removed {
                    node.log.line(format_args!("removing the copy {} of {resident}: {error}", snapshot.display()));
                }
            }
            return Err(refusal);
        }
        if let Some(town) = &town {
            crate::town::access::check(node, &source.acting, town)?;
        }
        // Still born by the right it was born by, as Claude Code is asked (codex-87c8bbd9).
        let claude = fastctx_types::AgentName::try_from("claude").expect("a valid agent name");
        crate::assists::still_born_as(node, &source.acting, &claude, born_home.as_deref(), &born)?;
        let printed = fastctx_platform::task::spawn_blocking(fastctx_platform::doing::carried(move || {
            let start = background::Start {
                plugin: &plugin,
                settings: &settings,
                mcp: &mcp,
                instructions: &instructions,
                first_words: "",
                model: selected_model.as_deref(),
                reasoning_effort: selected_effort.as_deref(),
                assisting,
            };
            super::trust(&[world.as_path(), cwd.as_path()], &env)?;
            background::claude(&program, &background::fork_args(&source_session, &start), &cwd, &env)
        }))
        .await
        .map_err(|error| Failure::new(error.to_string()))?
        .map_err(Failure::new)?;
        let short = background::started(&printed).ok_or_else(|| {
            Failure::new(format!("Claude Code did not identify the fork; its output was: {}", printed.trim()))
        })?;
        if session.starts_with(&short) {
            return Err(Failure::new("Claude Code returned the original session for a requested fork"));
        }
        node.residents.set_session(&node.world, &id, &short, model, None).map_err(failure)?;

        let finishing = async {
            drop(birth);
            super::fork_ready::wait(node, &id, false).await?;
            super::control::invoke(node, &id, json!({"do":"fork_prepare"})).await?;
            super::fork_ready::wait(node, &id, true).await?;
            let carried = super::fork_carried::confirm(node, &id, &expected).await?;
            drop(expected);
            let (seeding, child) = (node.clone(), id.clone());
            let carried = fastctx_platform::task::spawn_blocking(move || {
                super::fork_history::seed(&seeding, &child, inherited, &carried.copied)?;
                Ok::<_, Failure>(carried)
            })
            .await
            .map_err(|error| Failure::new(error.to_string()))??;
            crate::turns::apply(
                node,
                &id,
                fastctx_types::session::SessionEvent {
                    at,
                    happened: fastctx_types::session::Happened::Changed {
                        turn: None,
                        change: fastctx_types::session::SessionChange::Forked {
                            source: Address { machine: node.machine(), resident: resident.clone() },
                            thread: session,
                            through: through.clone(),
                        },
                    },
                },
            )
            .await
            .map_err(failure)?;
            if let Some(mut checkpoints) = checkpoints {
                super::fork_carried::without(&mut checkpoints, &carried.left_out);
                let imported =
                    super::control::invoke(node, &id, json!({"do":"checkpoint_import", "checkpoints":checkpoints}))
                        .await;
                imported?;
            }
            super::fork_attachments::inherit(
                node,
                resident,
                &id,
                carried,
                super::fork_attachments::Inheritance {
                    _source_gate: gate.clone(),
                    _source: source_guard.clone(),
                    _target: target_place.clone(),
                },
            )
            .await?;
            if let Some(snapshot) = snapshot {
                fastctx_platform::disk::remove_file(&snapshot).map_err(failure)?;
                fastctx_platform::disk::remove_dir(snapshot.parent().expect("fork source directory"))
                    .map_err(failure)?;
            }
            Ok::<_, Failure>(())
        }
        .await;
        if let Err(error) = finishing {
            super::fork_ready::failed(node, &id, &error.message)?;
            return Ok(Controlled::ForkIncomplete {
                resident: Address { machine: node.machine(), resident: id.clone() },
                why: error.message,
            });
        }
        drop(source_guard);
        super::fork_ready::finish(node, &id).await?;
        crate::focus::forked(node, &id).await?;
        Ok(Controlled::Forked { resident: Address { machine: node.machine(), resident: id.clone() } })
    }
    .await;
    if let Err(error) = &completion {
        super::fork_ready::failed(node, &id, &error.message)?;
    }
    completion
}

fn failure(error: std::io::Error) -> Failure {
    Failure::new(error.to_string())
}
