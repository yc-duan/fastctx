//! One client's connection: the welcome, then its calls one at a time.

mod list_requests;
mod watching;

use std::sync::Arc;

use fastctx_platform::ipc::Connection;
use fastctx_types::ipc::{ClientFrame, Failure, Hello, NodeFrame, PROTOCOL, Peer, Welcome};
use fastctx_types::remote::RemoteCall;
use fastctx_types::residents::{Activity, PendingState};
use fastctx_types::run::{RunReply, RunRequest};
use fastctx_types::town::{MachineWho, WhoReply, WhoScope, WorldWho};
use fastctx_types::world::{Node as NodeView, NodesReply};
use fastctx_types::write::{WriteOp, WriteOutcome};
use fastctx_types::{Address, Call, MachineName, NoticeId, Reply, ResidentId, TownName};

use crate::Node;
use crate::town::caller::{self, Caller};

/// How long a new connection may wait before it says hello.
const HELLO: std::time::Duration = std::time::Duration::from_secs(60);

pub async fn serve(node: Arc<Node>, connection: Connection) {
    if let Err(error) = converse(&node, connection).await {
        node.log.line(format_args!("a connection ended in error: {error}"));
    }
}

async fn converse(node: &Arc<Node>, connection: Connection) -> std::io::Result<()> {
    let real = crate::real::connection();
    let (mut reader, mut writer) = connection.split();
    // A client that connects and says nothing holds a descriptor for as long
    // as it is let: it has a minute to say who it is.
    let hello = tokio::time::timeout(HELLO, reader.recv())
        .await
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "the client said nothing for a minute"))?;
    let Some(hello) = hello? else {
        return Ok(());
    };
    let envelope: serde_json::Value = parse(&hello)?;
    if envelope.get("maintenance").is_some() {
        let Some(_answering) = node.handoff.call() else { return Ok(()) };
        let response = crate::renewal::answer(node, parse(&hello)?)?;
        writer.send(&json(&response)).await?;
        return writer.drain().await;
    }
    let hello: Hello = parse(&hello)?;
    let legacy = crate::renewal_legacy::enabled(hello.protocol, &hello.peer);
    if hello.protocol != PROTOCOL && !legacy {
        let reason = format!(
            "this node is fastctx {} and speaks protocol {PROTOCOL}; the client is fastctx {} and speaks protocol {}",
            env!("CARGO_PKG_VERSION"),
            hello.version,
            hello.protocol
        );
        let mismatch = Some(fastctx_types::renewal::Mismatch {
            node_version: env!("CARGO_PKG_VERSION").into(),
            node_protocol: PROTOCOL,
            client_version: hello.version,
            client_protocol: hello.protocol,
        });
        writer.send(&json(&Welcome::Refused { reason, mismatch })).await?;
        return Ok(());
    }
    let _window = node.windows.connected(&hello.peer);
    let welcome = Welcome::Accepted {
        goal_runtime: node.goals.available(),
        watch_many: true,
        composer_documents: true,
        sentinels: false,
        goal_commands: true,
        goal_set: true,
        profiles: true,
        account_records: true,
        conversation_plans: true,
        timeline_reads: true,
        watch_live: true,
        topics: true,
        remote_topics: true,
        scratch_locations: true,
        collaboration_watch: true,
        timer_pages: true,
        file_changes: true,
        timeline_usage: true,
        computer_use: true,
        prepare_media: true,
        machine: node.machine(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        node_lifetime: Some(Box::new(node.lifetime.clone())),
    };
    writer.send(&json(&welcome)).await?;
    // The residents that arrived on this connection are here until it
    // closes, however it closes; what was collected for them and not taken
    // is free to be handed over again then.
    let mut arrived = Arrived {
        node,
        subagent: None,
        collected_for: None,
        residents: Vec::new(),
        collected: Vec::new(),
        notes: Vec::new(),
        completed: None,
    };
    let caller = calling(&hello.peer);
    while let Some(frame) = reader.recv().await? {
        let requested = tokio::time::Instant::now();
        let _doing = fastctx_platform::doing::doing(format!("{} from {caller}", crate::labels::call_in(&frame)));
        let ClientFrame::Call { id, call, submission } = (match parse(&frame) {
            Ok(call) => call,
            Err(error) => {
                let envelope: serde_json::Value = parse(&frame)?;
                let Some(id) = envelope.get("id").and_then(serde_json::Value::as_u64) else {
                    return Err(error);
                };
                let reply = Err(Failure::new(format!("the request was not executed: {error}")));
                writer.send(&crate::renewal_legacy::frame(hello.protocol, id, &reply)).await?;
                writer.drain().await?;
                continue;
            }
        }) else {
            return Err(std::io::Error::other("an MCP frame requires its own relay connection"));
        };
        if frame.len() > call.max_request_bytes() {
            let failure =
                Failure::not_run(format!("this request exceeds its {}-byte input budget", call.max_request_bytes()));
            writer.send(&json(&NodeFrame::Reply { id, reply: Err(failure) })).await?;
            writer.drain().await?;
            continue;
        }
        if let Err(failure) = list_requests::check(&call) {
            writer.send(&json(&NodeFrame::Reply { id, reply: Err(failure) })).await?;
            writer.drain().await?;
            continue;
        }
        // A name is checked at the door, and is this computer's own clients'
        // from here on (`fastctx_net::submission`).
        let submission = match submission.map(|named| named.check().map(|()| named)).transpose() {
            Ok(submission) => submission.map(|named| fastctx_net::submission::bound(&["here"], &named)),
            Err(reason) => {
                writer.send(&json(&NodeFrame::Reply { id, reply: Err(Failure::not_run(reason)) })).await?;
                writer.drain().await?;
                continue;
            }
        };
        if legacy && !crate::renewal_legacy::call(hello.protocol, &hello.peer, &call) {
            writer
                .send(&json(&NodeFrame::Reply {
                    id,
                    reply: Err(Failure::new("this call is outside the frozen protocol-5/6/7 tool and job contract")),
                }))
                .await?;
            return writer.drain().await;
        }
        let mut call = call;
        if matches!(&hello.peer, Peer::Command { resident: None, session: None })
            && let Err(failure) = crate::relocation::user_call(node, &mut call).await
        {
            writer.send(&json(&NodeFrame::Reply { id, reply: Err(failure) })).await?;
            writer.drain().await?;
            continue;
        }
        // A conversation of this machine is reached only by whom it works
        // for, as from another machine (`admission::local`).
        let (call, admission) = if matches!(
            &call,
            Call::Machines { probe: true, .. }
                | Call::Run { .. }
                | Call::Collect { .. }
                | Call::Taken { .. }
                | Call::StoreRunFacts { .. }
                | Call::JobChanged { .. }
        ) {
            // These local tool and supervisor envelopes have no attachment
            // inheritance or caller lookup. Keep the same admission check.
            let admission = crate::admission::local::admit(node, &hello.peer, &call);
            (call, admission)
        } else {
            let (working, peer) = (node.clone(), hello.peer.clone());
            fastctx_platform::task::spawn_blocking(move || {
                let admission = crate::admission::local::admit(&working, &peer, &call);
                (call, admission)
            })
            .await
            .map_err(std::io::Error::other)?
        };
        if let Err(failure) = admission {
            writer.send(&json(&NodeFrame::Reply { id, reply: Err(failure) })).await?;
            writer.drain().await?;
            continue;
        }
        let kind = crate::labels::kind_of(&call);
        crate::real::asked(real, id, &kind, &call);
        let processing = fastctx_platform::call_timing::ResponseTime::start(call.response());
        let _subscription = crate::local_subscriptions::observe(node.machine(), &caller, &call);
        if let Call::McpRelay { name } = call {
            return crate::mcp::local::serve(node, &hello.peer, name, id, reader, writer).await;
        }
        if let Call::WatchMany = call {
            // Each subscription is judged as it comes (`watching::watcher`).
            let watching = match caller::of(node, &hello.peer) {
                Ok(Caller::User | Caller::Resident(_)) => Ok(()),
                _ => users_voice(node, &hello.peer),
            };
            if let Err(failure) = watching {
                writer.send(&json(&NodeFrame::Reply { id, reply: Err(failure) })).await?;
                return Ok(());
            }
            return watching::serve(node.clone(), hello.peer, reader, writer).await;
        }
        if let Call::Watch { resident, machine, composer, held, now, live_only, goal, collaboration } = call.clone() {
            // A conversation's history and what it does are watched where it
            // may be acted on; its shared draft by the person at a screen.
            let (watched, watched_on, drafting) = (resident.clone(), machine.clone(), composer.is_some());
            let watcher = |node: &Node| {
                let of = if drafting {
                    crate::town::voice::Of::Person("a conversation's shared draft is typed by a person")
                } else {
                    crate::town::voice::Of::Conversation { resident: &watched, machine: watched_on.as_ref() }
                };
                crate::town::voice::may(node, &hello.peer, of).map(drop)
            };
            if let Err(failure) = watcher(node) {
                writer.send(&json(&NodeFrame::Reply { id, reply: Err(failure) })).await?;
                continue;
            }
            // Who passed the gate just above is whom the watch is opened as.
            let acting = match caller::of(node, &hello.peer) {
                Ok(caller) => crate::around::acting_of(node, &caller),
                Err(failure) => {
                    writer.send(&json(&NodeFrame::Reply { id, reply: Err(failure) })).await?;
                    continue;
                }
            };
            // Admitted as it opens, and again whenever what this computer's
            // accounts may see changes: one logged out of meanwhile sees
            // nothing more of it, as with `WatchMany`.
            let mut views = node.views.subscribe();
            // A watch keeps the connection until one end leaves.
            let opening = async {
                if collaboration {
                    crate::colleagues::live::watch(node, &acting, resident, machine).await
                } else {
                    crate::talk::watch(node, &acting, resident, machine, composer, held, now, live_only, goal).await
                }
            };
            let opening = tokio::select! {
                result = opening => result,
                _ = reader.recv() => return Ok(()),
            };
            let ended = match opening {
                Err(failure) => Err(failure),
                Ok(mut watched) => loop {
                    tokio::select! {
                        piece = watched.recv() => match piece {
                            Ok(Some(Ok(piece))) => writer.send(&json(&NodeFrame::Watched { id, watched: piece })).await?,
                            Ok(Some(Err(failure))) => break Err(failure),
                            Err(error) => break Err(Failure::new(error.to_string())),
                            Ok(None) => break Ok(Reply::Done),
                        },
                        changed = views.changed() => {
                            if changed.is_err() { return Ok(()); }
                            let admitted = watcher(node)
                                .and_then(|()| crate::admission::local::admit(node, &hello.peer, &call));
                            if let Err(failure) = admitted.and(Ok(())).err().filter(crate::obligations::permanent).map_or(Ok(()), Err) {
                                break Err(failure);
                            }
                        }
                        // The client says nothing more on a watch; whatever
                        // comes, or the end, is it leaving.
                        _ = reader.recv() => return Ok(()),
                    }
                },
            };
            writer.send(&json(&NodeFrame::Reply { id, reply: ended })).await?;
            continue;
        }
        if let Call::HoldHost { resident } = call {
            let lease = match users_voice(node, &hello.peer) {
                Ok(()) => {
                    crate::gate_waits::asked_since(requested, crate::lifecycle::attached::hold(node, &resident)).await
                }
                Err(error) => Err(error),
            };
            match lease {
                Ok(_lease) => {
                    writer.send(&json(&NodeFrame::Reply { id, reply: Ok(Reply::Done) })).await?;
                    writer.drain().await?;
                    let _ = reader.recv().await;
                    node.log.line(format_args!("lifecycle {resident}: official interface detached"));
                    return Ok(());
                }
                Err(error) => {
                    writer.send(&json(&NodeFrame::Reply { id, reply: Err(error) })).await?;
                    continue;
                }
            }
        }
        if let Call::WatchTools { resident: watched } = call {
            // A session's MCP server lists its tools again when told; it
            // keeps this connection for as long as it serves.
            let mut changes = node.tools.subscribe();
            loop {
                tokio::select! {
                    change = changes.recv() => {
                        let tell = match change {
                            Ok(Some(resident)) => watched.as_ref() == Some(&resident),
                            Ok(None) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => true,
                            Err(tokio::sync::broadcast::error::RecvError::Closed) => return Ok(()),
                        };
                        if tell {
                            writer.send(&json(&NodeFrame::ToolsChanged { id })).await?;
                        }
                    }
                    _ = reader.recv() => return Ok(()),
                }
            }
        }
        if let Call::WatchAccountRecords { hub, account, kind, owner } = call {
            return crate::account_records::watch(
                node,
                &hello.peer,
                hub,
                account,
                kind,
                owner,
                hello.shapes,
                id,
                reader,
                writer,
            )
            .await;
        }
        if let Call::WatchHistory { scope } = &call {
            if let Err(failure) = users_voice(node, &hello.peer) {
                writer.send(&json(&NodeFrame::Reply { id, reply: Err(failure) })).await?;
                return writer.drain().await;
            }
            let mut views = node.views.subscribe();
            let mut told = None;
            loop {
                views.borrow_and_update();
                let selection = crate::history::watch::readers(node, scope);
                let network = match crate::history::api::network(node, &Caller::User, scope).await {
                    Ok(network) => network,
                    Err(failure) => {
                        writer.send(&json(&NodeFrame::Reply { id, reply: Err(failure) })).await?;
                        return writer.drain().await;
                    }
                };
                let mut changes = match &network {
                    Some((link, account)) => match link.history_catalog_changes(account, scope) {
                        Ok(changes) => changes,
                        Err(error) => {
                            writer.send(&json(&NodeFrame::Reply { id, reply: Err(Failure::new(error)) })).await?;
                            return writer.drain().await;
                        }
                    },
                    None => node.contexts.history_changes.subscribe(scope),
                };
                let mut status = network.as_ref().map(|(link, _)| link.subscribe());
                match crate::history::api::call(
                    node,
                    &Caller::User,
                    fastctx_types::history::HistoryCall::List { scope: scope.clone() },
                )
                .await
                {
                    Ok(fastctx_types::history::HistoryReply::Catalog { catalog })
                        if told.as_ref() != Some(&catalog) =>
                    {
                        let reply =
                            Reply::History(fastctx_types::history::HistoryReply::Catalog { catalog: catalog.clone() });
                        writer.send(&json(&NodeFrame::Reply { id, reply: Ok(reply) })).await?;
                        told = Some(catalog);
                    }
                    Ok(_) => {}
                    Err(failure) => {
                        writer.send(&json(&NodeFrame::Reply { id, reply: Err(failure) })).await?;
                        return writer.drain().await;
                    }
                }
                tokio::select! {
                    changed = changes.changed() => if changed.is_err() { return Ok(()) },
                    _ = async {
                        match &mut status {
                            Some(status) => { let _ = status.changed().await; }
                            None => std::future::pending().await,
                        }
                    } => {},
                    _ = async {
                        loop {
                            if views.changed().await.is_err() || crate::history::watch::readers(node, scope) != selection { break; }
                        }
                    } => {},
                    _ = reader.recv() => return Ok(()),
                }
            }
        }
        if matches!(call, Call::WatchMemory { .. }) {
            writer
                .send(&json(&NodeFrame::Reply {
                    id,
                    reply: Err(Failure::not_run("project memory was replaced by history; update the app")),
                }))
                .await?;
            writer.drain().await?;
            if let Some(processing) = processing {
                processing.answered("local", &kind);
            }
            return Ok(());
        }
        if let Call::WatchFeatures = call {
            // An interface follows the switches for as long as it is open:
            // as they are first, then after each change.
            let mut changes = node.features.subscribe();
            let mut told = None;
            loop {
                match crate::features::read(&node.world) {
                    Ok(features) if told.as_ref() != Some(&features) => {
                        writer.send(&json(&NodeFrame::Features { id, features: features.clone() })).await?;
                        told = Some(features);
                    }
                    Ok(_) => {}
                    Err(failure) => {
                        writer.send(&json(&NodeFrame::Reply { id, reply: Err(failure) })).await?;
                        return writer.drain().await;
                    }
                }
                tokio::select! {
                    changed = changes.changed() => if changed.is_err() { return Ok(()) },
                    _ = reader.recv() => return Ok(()),
                }
            }
        }
        if let Call::WatchWorld { known } = &call {
            let mut known = known.clone();
            if let Err(failure) = users_voice(node, &hello.peer) {
                writer.send(&json(&NodeFrame::Reply { id, reply: Err(failure) })).await?;
                return writer.drain().await;
            }
            // An interface follows the World for as long as it is open: as
            // it is first, then after each change (`world-network.md`, 近况).
            let _open = crate::updates::Open::new(node);
            // The World is worked out once for every interface watching it
            // (`crate::shown::Shown`); each is told what it does not hold
            // yet: what changed, when it reads that, else the whole.
            let mut world = crate::shown::watch(node);
            let mut held = None;
            let mut told = None;
            loop {
                let current = world.borrow_and_update().clone();
                if let Some(current) = current {
                    let mut now = fastctx_types::world::WorldNow::clone(&current);
                    now.machine_presence = fastctx_net::machine_presence::of(&node.links(), &now.who, &known);
                    known = now.machine_presence.iter().map(|machine| machine.machine.clone()).collect();
                    crate::renewal_legacy::world(hello.shapes, &mut now);
                    if hello.shapes >= 3 {
                        let value = serde_json::to_value(&now).map_err(std::io::Error::other)?;
                        match fastctx_types::world_delta::tell(&mut held, value) {
                            Some(fastctx_types::world_delta::Told::Whole(_)) => {
                                writer.send(&json(&NodeFrame::World { id, world: Box::new(now) })).await?;
                            }
                            Some(fastctx_types::world_delta::Told::Changed(change)) => {
                                writer.send(&json(&NodeFrame::WorldChanged { id, change })).await?;
                            }
                            None => {}
                        }
                    } else {
                        let frame = json(&NodeFrame::World { id, world: Box::new(now) });
                        if told.as_ref() != Some(&frame) {
                            writer.send(&frame).await?;
                            told = Some(frame);
                        }
                    }
                }
                tokio::select! {
                    changed = world.changed() => if changed.is_err() { return Ok(()) },
                    _ = reader.recv() => return Ok(()),
                }
            }
        }
        if let Call::Reopened { machine } = call {
            // An interface pausing before it tries again waits here for a
            // way to open; its leaving ends the wait.
            let reply = tokio::select! {
                reply = reopened(node, machine) => reply,
                _ = reader.recv() => return Ok(()),
            };
            writer.send(&json(&NodeFrame::Reply { id, reply })).await?;
            continue;
        }
        if let Call::Wait { jobs, receipt, parent } = call {
            // A wait keeps the connection until the jobs end; its leaving
            // hands back the ends the wait held (`waiting`).
            let (caller, acting, here) = match caller::of(node, &hello.peer) {
                Ok(caller) => {
                    let acting = crate::around::acting_of(node, &caller);
                    let here = crate::around::works_here(node, &acting);
                    (if let Caller::Resident(resident) = caller { Some(resident) } else { None }, acting, here)
                }
                Err(error) => {
                    writer.send(&json(&NodeFrame::Reply { id, reply: Err(error) })).await?;
                    continue;
                }
            };
            // The jobs waited for here are this machine's: only whoever works
            // on it waits for them, as only they start them here.
            let allowed = if here { Ok(()) } else { node.works_here(&acting).map_err(Failure::new) };
            if let Err(error) = allowed.and_then(|()| crate::managed::refuse(node)) {
                writer.send(&json(&NodeFrame::Reply { id, reply: Err(error) })).await?;
                continue;
            }
            let waited = tokio::select! {
                waited = crate::waiting::wait(node, caller, jobs, parent) => waited,
                // The client says nothing more on a wait.
                _ = reader.recv() => return Ok(()),
            };
            match waited {
                Err(error) => writer.send(&json(&NodeFrame::Reply { id, reply: Err(error) })).await?,
                Ok(ready) => {
                    writer.send(&json(&NodeFrame::Reply { id, reply: Ok(ready.reply.clone()) })).await?;
                    writer.drain().await?;
                    if receipt {
                        let Some(frame) = reader.recv().await? else { return Ok(()) };
                        let word: String = parse(&frame)?;
                        if word != fastctx_types::on::TAKEN {
                            return Err(std::io::Error::other("the wait client did not acknowledge its end"));
                        }
                    }
                    let taken = ready.take(receipt).await.map(|()| Reply::Done);
                    if receipt {
                        writer.send(&json(&NodeFrame::Reply { id, reply: taken })).await?;
                    } else if let Err(error) = taken {
                        return Err(std::io::Error::other(error.message));
                    }
                }
            }
            continue;
        }
        if let Call::FindFiles { machine, request: fastctx_types::file_search::FileSearchRequest::Open { scope } } =
            call
        {
            let checked = active_caller(node, &hello.peer).and_then(|()| {
                for resident in &arrived.residents {
                    node.residents.active(resident)?;
                }
                Ok(())
            });
            if let Err(error) = checked {
                writer.send(&json(&NodeFrame::Reply { id, reply: Err(error) })).await?;
                return writer.drain().await;
            }
            let acting = match caller::of(node, &hello.peer) {
                Ok(caller) => crate::around::acting_of(node, &caller),
                Err(error) => {
                    writer.send(&json(&NodeFrame::Reply { id, reply: Err(error) })).await?;
                    return writer.drain().await;
                }
            };
            let opening = crate::file_search::open(node, &acting, node.machine(), machine, scope);
            tokio::pin!(opening);
            let opened = tokio::select! {
                result = &mut opening => result,
                _ = reader.recv() => {
                    drop(opening.await);
                    return Ok(());
                },
            };
            match opened {
                Ok((reply, mut lease)) => {
                    writer.send(&json(&NodeFrame::Reply { id, reply: Ok(Reply::FilesFound(reply)) })).await?;
                    writer.drain().await?;
                    tokio::select! { _ = reader.recv() => {}, () = lease.closed() => {} }
                    return Ok(());
                }
                Err(error) => {
                    writer.send(&json(&NodeFrame::Reply { id, reply: Err(error) })).await?;
                    return writer.drain().await;
                }
            }
        }
        if let Call::On { resident, town, request } = call {
            let receipt = request.receipt;
            let process = request.process.clone();
            // Only the World's shell of that resident sends its `on`s: the
            // command speaks as the resident its job belongs to.
            let ended = match &hello.peer {
                Peer::Command { resident: Some(speaker), .. } if *speaker == resident => {
                    // A script another machine sent here goes on for the
                    // account it was sent for.
                    let account = if node.is_me(&resident.machine) {
                        None
                    } else {
                        // The job it came from is found on disk.
                        let (finding, job) = (node.clone(), request.job.clone());
                        fastctx_platform::task::blocking(move || crate::on::sent_for(&finding, job.as_ref())).await
                    };
                    let origin = fastctx_types::on::OnOrigin {
                        turn: None,
                        call_id: None,
                        resident,
                        town,
                        request: None,
                        follower: None,
                        account,
                    };
                    match crate::on::send(node, origin, request).await {
                        Err(failure) => Err(failure),
                        Ok(mut following) => loop {
                            tokio::select! {
                                piece = following.pieces.recv() => match piece {
                                    Some(crate::on::Piece::Value(Ok(piece))) => {
                                        let written = writer.send(&json(&NodeFrame::On { id, piece })).await;
                                        written.or_else(|error| on_unwritten(&following.stop, process.as_ref(), error))?;
                                    }
                                    Some(crate::on::Piece::Value(Err(failure))) => break Err(failure),
                                    Some(crate::on::Piece::End { end, taken }) => {
                                        let piece = fastctx_types::on::OnPiece::Ended { end };
                                        let written = match writer.send(&json(&NodeFrame::On { id, piece })).await {
                                            Ok(()) => writer.drain().await,
                                            Err(error) => Err(error),
                                        };
                                        written.or_else(|error| on_unwritten(&following.stop, process.as_ref(), error))?;
                                        if receipt {
                                            let frame = match reader.recv().await {
                                                Ok(Some(frame)) => frame,
                                                left => {
                                                    on_departed(&following.stop, process.as_ref(), &left)?;
                                                    return Ok(());
                                                }
                                            };
                                            let word: String = parse(&frame)?;
                                            if word == fastctx_types::on::STOP {
                                                let _ = following.stop.send(true);
                                                return Ok(());
                                            }
                                            if word != fastctx_types::on::TAKEN {
                                                return Err(std::io::Error::other("the on client did not acknowledge its end"));
                                            }
                                        }
                                        taken.send(()).map_err(|_| std::io::Error::other("the on completion handover stopped before its receipt"))?;
                                    }
                                    None => break Ok(Reply::Done),
                                },
                                left = reader.recv() => {
                                    on_departed(&following.stop, process.as_ref(), &left)?;
                                    return Ok(());
                                },
                            }
                        },
                    }
                }
                _ => Err(Failure::new("on works only inside a script run by the run tool")),
            };
            writer.send(&json(&NodeFrame::Reply { id, reply: ended })).await?;
            continue;
        }
        // A call is answered whole or not taken on: a node handing the
        // World to its successor answers what it has begun, then goes.
        let Some(answering) = node.handoff.call() else {
            let reply = Err(Failure::new(format!(
                "the node on {} is handing over to its successor; ask again in a moment",
                node.machine()
            )));
            writer.send(&json(&NodeFrame::Reply { id, reply })).await?;
            if let Some(processing) = processing {
                processing.answered("local", &kind);
            }
            continue;
        };
        let _answering = call.holds_handover().then_some(answering);
        if let Call::ReadFile { machine, request } = call {
            if let Err(failure) = users_voice(node, &hello.peer) {
                writer.send(&json(&NodeFrame::Reply { id, reply: Err(failure) })).await?;
                return writer.drain().await;
            }
            // Only the user reads files this way, for this computer's logins.
            let acting = fastctx_types::access::Acting::Here;
            return crate::file_read::serve_local(node, acting, machine, request, id, &mut reader, &mut writer).await;
        }
        if let Call::ReadAttachment { attachment, range } = call {
            if let Err(failure) = users_voice(node, &hello.peer) {
                writer.send(&json(&NodeFrame::Reply { id, reply: Err(failure) })).await?;
                return writer.drain().await;
            }
            return crate::file_read::serve_attachment_local(node, attachment, range, id, &mut reader, &mut writer)
                .await;
        }
        let only_notes = matches!(call, Call::ReadLineNotes { .. });
        if let Call::ReadLines { machine, request } | Call::ReadLineNotes { machine, request } = call {
            if let Err(error) = users_voice(node, &hello.peer) {
                writer.send(&json(&NodeFrame::Reply { id, reply: Err(error) })).await?;
                return writer.drain().await;
            }
            return crate::lines::reading::local(node, machine, request, only_notes, id, &mut reader, &mut writer)
                .await;
        }
        if let Call::Lines { machine, request: fastctx_types::lines::Request::Open { path, decoding } } = call {
            if let Err(error) = users_voice(node, &hello.peer) {
                writer.send(&json(&NodeFrame::Reply { id, reply: Err(error) })).await?;
                return writer.drain().await;
            }
            let opening = crate::lines::open(node, node.machine(), machine, path, decoding);
            tokio::pin!(opening);
            let opened = tokio::select! {
                result = &mut opening => result,
                _ = reader.recv() => {
                    drop(opening.await);
                    return Ok(());
                },
            };
            match opened {
                Ok((reply, mut lease)) => {
                    writer.send(&json(&NodeFrame::Reply { id, reply: Ok(Reply::Lines(reply)) })).await?;
                    writer.drain().await?;
                    tokio::select! { _ = reader.recv() => {}, () = lease.closed() => {} }
                    return Ok(());
                }
                Err(error) => {
                    writer.send(&json(&NodeFrame::Reply { id, reply: Err(error) })).await?;
                    return writer.drain().await;
                }
            }
        }
        if let Call::Upload { target, node: machine, file, composer } = call {
            let reply = match users_voice(node, &hello.peer) {
                Ok(()) => crate::gate_waits::asked_since(
                    requested,
                    crate::attachments::upload(node, target, machine, file, composer, reader),
                )
                .await
                .map(crate::attachments::reply),
                Err(error) => Err(error),
            };
            writer.send(&json(&NodeFrame::Reply { id, reply })).await?;
            writer.drain().await?;
            return Ok(());
        }
        if let Some(removed) = arrived.residents.iter().find(|id| node.residents.removed(id).is_some()) {
            let reply = Err::<Reply, _>(node.residents.active(removed).expect_err("removed resident"));
            writer.send(&json(&NodeFrame::Reply { id, reply })).await?;
            writer.drain().await?;
            if let Some(processing) = processing {
                processing.answered("local", &kind);
            }
            continue;
        }
        // A conversation sealed, or whose work stopped, is told nothing new
        // through its tools: what it was handed before still settles.
        if let Call::Collect { resident, .. } = &call
            && let Err(refusal) = node.residents.active(resident)
            && refusal.is_refused()
        {
            writer.send(&json(&NodeFrame::Reply { id, reply: Err::<Reply, _>(refusal) })).await?;
            writer.drain().await?;
            if let Some(processing) = processing {
                processing.answered("local", &kind);
            }
            continue;
        }
        let arriving = matches!(&call, Call::Arrive { host, hints } if host.agent.as_str() != "claude" && hints.tool_use_id.is_none());
        // From the door to the answer written, under the call's kind; what
        // answering it costs, under its kind and who asked.
        let timed = fastctx_platform::readings::timing_of("call", &kind);
        let account = fastctx_platform::cost::account(&format!("{kind} by {}", asking(&hello.peer)));
        // What only reads or waits stops once its client is gone; a change
        // is done whole (`Call::on_leaving`). A copy goes on through every
        // break while its caller waits for it, and stops once it is gone.
        let cancellable = call.on_leaving() == fastctx_types::contract::Leaving::Stop;
        let run_resident = match &call {
            Call::Run { resident, .. } => Some(resident.clone()),
            _ => None,
        };
        if run_resident.is_some() {
            arrived.completed = None;
        }
        let collecting = match &call {
            Call::Collect { resident, .. } => Some(resident.clone()),
            _ => None,
        };
        let whose = match &call {
            Call::Run { subagent, .. } => *subagent,
            Call::Collect { subagent, .. } => Some(*subagent),
            Call::Taken { .. } => arrived.collected_for,
            _ => arrived.subagent,
        };
        if let Call::Collect { subagent, .. } = &call {
            arrived.collected_for = Some(*subagent);
        }
        let answer = async {
            match call {
                Call::Collect { resident, answering, subagent } => {
                    collect(node, resident, answering, subagent, &mut arrived.collected, &mut arrived.notes).await
                }
                Call::Taken { resident, ids, shown, completed } => {
                    let pending = arrived.completed.take().filter(|(owner, _)| *owner == resident).map(|(_, job)| job);
                    let completed = completed.or(pending);
                    taken(node, resident, ids, shown, completed, &mut arrived.collected, &mut arrived.notes).await
                }
                call => {
                    let internal = matches!(
                        call,
                        Call::Arrive { .. }
                            | Call::ClaudeContext { .. }
                            | Call::ClaudeSessionDirectory { .. }
                            | Call::JobChanged { .. }
                            | Call::Stepped { .. }
                            | Call::Saw { .. }
                            | Call::TurnEvidence { .. }
                            | Call::StoreRunFacts { .. }
                            | Call::RecordRunFailure { .. }
                    );
                    let handling = fastctx_net::submission::scope(submission, handled(node, &hello.peer, call));
                    let handling: std::pin::Pin<Box<dyn Future<Output = Result<Reply, Failure>> + Send + '_>> =
                        match &processing {
                            Some(processing) => Box::pin(processing.handling(handling)),
                            None => Box::pin(handling),
                        };
                    if internal { handling.await } else { crate::gate_waits::asked_since(requested, handling).await }
                }
            }
        };
        let answer = SUBAGENT.scope(whose, fastctx_platform::cost::charged(account, answer));
        let mut reply = if cancellable {
            tokio::select! { reply = answer => reply, _ = reader.recv() => return Ok(()) }
        } else {
            answer.await
        };
        unsealed(node, collecting.as_ref(), &mut arrived.collected, &mut arrived.notes, &mut reply).await;
        if let Ok(Reply::Run(run)) = &reply
            && !matches!(run.state, fastctx_types::run::RunState::Running | fastctx_types::run::RunState::Exited { .. })
            && let Some(owner) = run_resident
        {
            arrived.completed = Some((
                owner,
                fastctx_types::run::CompletedJob {
                    machine: run.machine.clone(),
                    job: run.job.clone(),
                    output: run.output.log.clone(),
                },
            ));
        }
        if let Ok(reply) = &mut reply {
            if legacy {
                crate::renewal_legacy::reply(hello.protocol, reply);
            }
            crate::renewal_legacy::notices(hello.notices, reply);
        }
        crate::renewal_legacy::shapes(hello.shapes, &mut reply);
        if let Ok(Reply::Arrived(whereabouts)) = &reply {
            arrived.subagent = Some(whereabouts.subagent);
            if arriving {
                arrived.residents.push(whereabouts.resident.clone());
            }
        }
        crate::real::answered(real, id, &kind, &reply);
        writer.send(&crate::renewal_legacy::frame(hello.protocol, id, &reply)).await?;
        writer.drain().await?;
        if let Some(processing) = processing {
            processing.answered("local", &kind);
        }
        timed.record(requested.elapsed());
    }
    Ok(())
}

/// The `on` client said something more, or its connection ended: a stop is
/// on purpose when it says so, or when the client is gone.
fn on_departed(
    stop: &tokio::sync::watch::Sender<bool>,
    process: Option<&fastctx_types::ProcessIdentity>,
    frame: &std::io::Result<Option<Vec<u8>>>,
) -> std::io::Result<()> {
    let deliberate = match frame {
        Ok(Some(frame)) => parse::<String>(frame)? == fastctx_types::on::STOP,
        _ => on_gone(process)?,
    };
    if deliberate {
        let _ = stop.send(true);
    }
    Ok(())
}

/// Writing to the `on` client failed: because it is gone, which is a stop
/// on purpose, or because this end broke, after which the job's end is
/// still owed to the resident. Returns the write's error either way.
fn on_unwritten(
    stop: &tokio::sync::watch::Sender<bool>,
    process: Option<&fastctx_types::ProcessIdentity>,
    error: std::io::Error,
) -> std::io::Result<()> {
    if on_gone(process)? {
        let _ = stop.send(true);
    }
    Err(error)
}

/// Whether the `on` client is gone. A client leaves without a word only
/// when it is stopped with the shell it ran in, and it is gone or going by
/// the time its connection closes (`fastctx_platform::has_ended`). One that
/// sent no identity is taken as gone.
fn on_gone(process: Option<&fastctx_types::ProcessIdentity>) -> std::io::Result<bool> {
    Ok(process.map(fastctx_platform::has_ended).transpose()?.unwrap_or(true))
}

tokio::task_local! {
    /// Whose call is being answered: one of a conversation's own subagents'
    /// (`Some(true)`), its own agent's (`Some(false)`), or not said, as by an
    /// older program (`None`). A `run` says so itself; `Taken` is of the
    /// `Collect` before it on its connection; any other call is as its
    /// connection arrived.
    static SUBAGENT: Option<bool>;
}

/// Whether the call being answered is known to be the conversation's own
/// agent's: words that came for the conversation go in with its answers.
pub(crate) fn from_own_agent() -> bool {
    SUBAGENT.try_with(|subagent| *subagent == Some(false)).unwrap_or(false)
}

struct Arrived<'a> {
    node: &'a Arc<Node>,
    /// Whether the connection arrived for one of a conversation's own
    /// subagents; None until it arrived.
    subagent: Option<bool>,
    /// Whether the last `Collect` on the connection was for one of them.
    collected_for: Option<bool>,
    residents: Vec<ResidentId>,
    collected: Vec<(ResidentId, NoticeId, Option<String>)>,
    notes: Vec<(ResidentId, crate::residents::Heard)>,
    completed: Option<(ResidentId, fastctx_types::run::CompletedJob)>,
}

impl Drop for Arrived<'_> {
    fn drop(&mut self) {
        let mut taking = self.node.taking.lock();
        for (resident, id, _) in &self.collected {
            taking.remove(&(resident.clone(), id.clone()));
        }
        drop(taking);
        for (resident, _, _) in &self.collected {
            if self.node.residents.sealed(resident).is_some() || self.node.residents.stopped(resident).is_some() {
                self.node.risk.sweep_again(resident);
            }
        }
        for (resident, heard) in &self.notes {
            crate::context::release(self.node, resident, heard);
            crate::scratch::release(self.node, resident, heard);
        }
        for resident in self.node.residents.left(&self.residents) {
            crate::codex::native_context::forget(self.node, &resident);
            crate::colleagues::left(self.node, resident);
        }
        for resident in &self.residents {
            crate::codex::native::left(self.node, resident);
        }
    }
}

/// What waits for a resident with no other way in, for the answer of one
/// of its World tools, and what it is to be told of where it lives. An
/// answer to one of its subagents takes none of it: what is handed over is
/// the conversation's own agent's to hear (`collect_notes`).
async fn collect(
    node: &Arc<Node>,
    resident: ResidentId,
    answering: Option<fastctx_types::JobId>,
    subagent: bool,
    collected: &mut Vec<(ResidentId, NoticeId, Option<String>)>,
    collected_notes: &mut Vec<(ResidentId, crate::residents::Heard)>,
) -> Result<Reply, Failure> {
    if subagent {
        return collect_notes(node, resident, answering, Vec::new(), None).await;
    }
    collect_own(node, resident, answering, collected, collected_notes).await
}

/// `collect` for the conversation's own agent.
async fn collect_own(
    node: &Arc<Node>,
    resident: ResidentId,
    answering: Option<fastctx_types::JobId>,
    collected: &mut Vec<(ResidentId, NoticeId, Option<String>)>,
    collected_notes: &mut Vec<(ResidentId, crate::residents::Heard)>,
) -> Result<Reply, Failure> {
    let gate = node.residents.management(&resident)?;
    // As before where `earlier-ways.json` asks (`collect_held`), alone: what
    // an answer tells of the context is read, reserved and acknowledged in
    // the order the answers go, and a new turn's context, told with its
    // words, is acknowledged before an answer in that turn reads it. Else
    // shared, as each use of the conversation is: an answer leaves out what
    // another answer or a turn's first words hold (`context::reserve`,
    // `context::reserve_opening`), and waits for nothing a hand-over, a wake
    // or a refresh of the context waits for.
    let held = node.earlier.collect_held();
    let (_alone, _shared) = if held { (Some(gate.write().await), None) } else { (None, Some(gate.read().await)) };
    // Its context is brought up to date holding the gate alone, by design.
    let _through = held.then(|| fastctx_platform::doing::held_through("context"));
    // What the host did to its context, and the blocks kept for it, are read
    // from elsewhere; when that fails, the blocks wait for a later answer, and
    // what waits for the conversation still goes with this one.
    if let Err(failure) = crate::codex::native_context::observe(node, &resident).await {
        node.log.line(format_args!("{resident}: reading its host's context: {}", failure.message));
    }
    if node.residents.about(&resident).is_some_and(|(about, _)| about.host.agent.as_str() == "claude") {
        // Only the Claude plugin has a context receipt to read from disk.
        let collecting = (!held).then(|| crate::context::collecting(node, &resident));
        let _collecting = match &collecting {
            Some(collecting) => Some(collecting.lock().await),
            None => None,
        };
        let (working, id) = (node.clone(), resident.clone());
        blocking("reading the host's context receipt", move || crate::context::plugin_heard(&working, &id)).await?;
    }
    if held {
        let refreshed = crate::context::refresh(node, &resident).await;
        crate::context::told(node, &resident, refreshed.as_ref().err().map(|failure| failure.message.as_str()));
    } else {
        // What changed is read afresh in the background and goes with a
        // later answer; the background tells how its reading went, and the
        // answer goes on whatever comes of asking for it.
        let _ = crate::context::refresh_later(node, &resident);
    }
    if native_delivery(node, &resident) {
        return collect_notes(node, resident, answering, Vec::new(), Some(collected_notes)).await;
    }
    let speaking = node.residents.speaking(&resident).ok_or_else(|| Failure::new("unknown resident"))?;
    let _speaking = speaking.lock().await;
    if native_delivery(node, &resident) {
        return collect_notes(node, resident, answering, Vec::new(), Some(collected_notes)).await;
    }
    present(node, &resident)?;
    // A paused subject's words wait: none goes with an answer while the
    // pause stands.
    if node.residents.about(&resident).is_some_and(|(about, _)| crate::risk::refusal(node, &about).is_some()) {
        return collect_notes(node, resident, answering, Vec::new(), Some(collected_notes)).await;
    }
    let directory = node.world.conversation(&resident);
    // What waits, as much as one handover holds: the rest goes with a later
    // answer. The turn it joins is found where finding its host may block.
    let (reading, whose) = (node.clone(), resident.clone());
    let (kept, turn) = blocking("reading what waits", move || {
        let kept = waiting_batch(&directory)?;
        let turn = if kept.is_empty() { None } else { collecting_turn(&reading, &whose) };
        Ok((kept, turn))
    })
    .await?;
    present(node, &resident)?;
    let mut notices = Vec::new();
    {
        let mut taking = node.taking.lock();
        for pending in kept {
            let key = (resident.clone(), pending.delivery.id.clone());
            if taking.insert(key.clone()) {
                collected.push((key.0, key.1, turn.clone()));
                notices.push(pending.delivery);
            }
        }
    }
    collect_notes(node, resident, answering, notices, Some(collected_notes)).await
}

/// Takes out of an answer the words it collected for a conversation sealed,
/// or whose work stopped, since they were chosen, refusing them as what
/// waits for it is refused (`seals::sweep`): once written out to the session
/// they are its host's.
async fn unsealed(
    node: &Arc<Node>,
    collecting: Option<&ResidentId>,
    collected: &mut Vec<(ResidentId, NoticeId, Option<String>)>,
    reserved: &mut Vec<(ResidentId, crate::residents::Heard)>,
    reply: &mut Result<Reply, Failure>,
) {
    let Ok(Reply::Notices { notices, notes, leading_notes }) = reply else { return };
    // What its context was to be told goes no further either, and what was
    // set aside for it is let go, so no receipt takes it as heard.
    if let Some(resident) = collecting
        && node.residents.active(resident).is_err_and(|failure| failure.is_refused())
    {
        notes.clear();
        *leading_notes = 0;
        reserved.retain(|(of, heard)| {
            if of != resident {
                return true;
            }
            crate::context::release(node, of, heard);
            crate::scratch::release(node, of, heard);
            false
        });
    }
    let sealed: Vec<(ResidentId, NoticeId)> = collected
        .iter()
        .filter(|(resident, id, _)| {
            notices.iter().any(|notice| &notice.id == id)
                && node.residents.active(resident).is_err_and(|failure| failure.is_refused())
        })
        .map(|(resident, id, _)| (resident.clone(), id.clone()))
        .collect();
    if sealed.is_empty() {
        return;
    }
    notices.retain(|notice| !sealed.iter().any(|(_, id)| *id == notice.id));
    collected.retain(|(resident, id, _)| !sealed.iter().any(|(sealed, kept)| sealed == resident && kept == id));
    {
        let mut taking = node.taking.lock();
        for key in &sealed {
            taking.remove(key);
        }
    }
    for (resident, id) in sealed {
        let Err(refusal) = node.residents.active(&resident) else { continue };
        if let Err(failure) = crate::lifecycle::refused::reject_unsure(node, &resident, &id, refusal).await {
            node.log
                .line(format_args!("refusing {id}, collected for {resident}: {}; refused again soon", failure.message));
            node.risk.refuse_again(&resident, &id);
        }
    }
}

/// What waits to be collected, in the order it came, as much as one
/// handover holds.
fn waiting_batch(
    directory: &fastctx_types::layout::ConversationDir,
) -> std::io::Result<Vec<fastctx_types::residents::Pending>> {
    use crate::delivery::handovers::{BYTES, INPUTS};
    let (mut kept, mut bytes) = (Vec::new(), 0);
    crate::inbox::pages(directory, |page| {
        for pending in page.into_iter().filter(|pending| pending.state == PendingState::Waiting) {
            let size = fastctx_types::json_size(&pending).unwrap_or(0);
            if !kept.is_empty() && (kept.len() == INPUTS || bytes + size > BYTES / 10 * 9) {
                return Ok(std::ops::ControlFlow::Break(()));
            }
            bytes += size;
            kept.push(pending);
        }
        Ok(std::ops::ControlFlow::Continue(()))
    })?;
    Ok(kept)
}

/// The turn what is collected for `resident` goes into: the one running.
fn collecting_turn(node: &Node, resident: &ResidentId) -> Option<String> {
    node.residents.now(resident).filter(|now| now.activity == Activity::Busy).and_then(|now| now.turn).or_else(|| {
        node.residents.about(resident).and_then(|(about, _)| {
            if about.world_managed() && about.host.agent.as_str() == "codex" {
                let codex = node.codex.of(node, &about).ok()?;
                about.session.and_then(|thread| codex.running_turn(&thread))
            } else {
                None
            }
        })
    })
}

fn native_delivery(node: &Node, resident: &ResidentId) -> bool {
    // Native subagents inherit their parent's MCP configuration. A tool
    // response cannot deliver the parent's words to the intended thread;
    // sessions with a native channel exclusively use that channel.
    node.residents.about(resident).is_some_and(|(about, _)| {
        (about.host.agent.as_str() == "codex"
            && (about.world_started
                || about
                    .session
                    .as_ref()
                    .is_some_and(|thread| node.codex.of(node, &about).is_ok_and(|host| host.loaded(thread)))))
            || crate::claude::paired(node, resident)
    })
}

/// The notes that go with an answer. Who it is, its named context and
/// where its scratch is are told to the conversation's own agent, and held
/// as heard once the answer went out (`collected_notes`); an answer to a
/// subagent, given none, is told only what still runs.
async fn collect_notes(
    node: &Arc<Node>,
    resident: ResidentId,
    answering: Option<fastctx_types::JobId>,
    notices: Vec<fastctx_types::residents::Delivery>,
    collected_notes: Option<&mut Vec<(ResidentId, crate::residents::Heard)>>,
) -> Result<Reply, Failure> {
    let (reading, id, own) = (node.clone(), resident.clone(), collected_notes.is_some());
    // What an answer tells of the context is read and held for it under the
    // lock each answer and each turn's words read it under, so that none is
    // told what is older than what another told and acknowledged meanwhile
    // (needless where answers hold their conversation alone, `collect_held`).
    let collecting = (own && !node.earlier.collect_held()).then(|| crate::context::collecting(node, &resident));
    let _collecting = match &collecting {
        Some(collecting) => Some(collecting.lock().await),
        None => None,
    };
    let (mut notes, mut leading_notes, heard) = blocking("reading the town", move || {
        let node = &reading;
        let (mut notes, mut heard) = if own { crate::town::notes::notes(node, &id)? } else { (Vec::new(), None) };
        if own {
            let (paths, scratch) = crate::scratch::collect(node, &id, notes.len())?;
            notes.extend(paths);
            if let Some(heard) = &mut heard {
                heard.scratch = Some(scratch);
            }
        }
        let leading_notes = notes.len();
        if let Some(warning) = node.lifetime.warning() {
            notes.push(format!("=== {warning} ==="));
        }
        // Those it left running where it works, too.
        let elsewhere = crate::here::running_elsewhere(node, &id)?
            .into_iter()
            .filter(|job| Some(&job.job) != answering.as_ref())
            .map(|job| (format!("{} on {}", job.job, job.machine), job.started_at, job.command))
            .collect();
        notes.extend(crate::jobs::still_running(&node.world, &node.names(), &id, answering.as_ref(), elsewhere)?);
        Ok((notes, leading_notes, heard))
    })
    .await?;
    if let Some(mut heard) = heard {
        if let Some(omitted) = crate::scratch::reserve(node, &resident, &mut heard) {
            leading_notes -= omitted.len();
            notes.drain(omitted);
        }
        if let Some(omitted) = crate::context::reserve(node, &resident, &mut heard) {
            leading_notes -= omitted.len();
            notes.drain(omitted);
        }
        if let Some(collected_notes) = collected_notes {
            collected_notes.push((resident, heard));
        }
    }
    Ok(Reply::Notices { notices, notes, leading_notes })
}

/// What `collect` gave went out with an answer: it went into the turn the
/// resident runs, when the World sees its turns.
async fn taken(
    node: &Arc<Node>,
    resident: ResidentId,
    ids: Vec<NoticeId>,
    shown: Option<fastctx_types::JobId>,
    completed: Option<fastctx_types::run::CompletedJob>,
    collected: &mut Vec<(ResidentId, NoticeId, Option<String>)>,
    collected_notes: &mut Vec<(ResidentId, crate::residents::Heard)>,
) -> Result<Reply, Failure> {
    // Where a job an older program ran for it was put: in its project then.
    // What it took settles though its conversation was sealed since.
    let town = settling_town_of(node, &resident)?;
    let directory = node.world.conversation(&resident);
    let speaking = node.residents.speaking(&resident).ok_or_else(|| Failure::new("unknown resident"))?;
    // Binding the words an answer took to their turn is the speech lock's
    // work; an answer that took none waits for no turn being started, so
    // that the host's next answers are not held up behind it (as before
    // where answers hold their conversation alone, `collect_held`).
    let _speaking = if ids.is_empty() && !node.earlier.collect_held() { None } else { Some(speaking.lock().await) };
    let mut by_turn: std::collections::BTreeMap<Option<String>, Vec<fastctx_types::residents::Pending>> =
        std::collections::BTreeMap::new();
    for id in &ids {
        let reserved = collected
            .iter()
            .find(|(owner, notice, _)| *owner == resident && notice == id)
            .ok_or_else(|| Failure::new("this connection did not collect that delivery"))?;
        if let Some(mut pending) =
            crate::inbox::read(&directory, id).map_err(|error| Failure::new(error.to_string()))?
        {
            if pending.working {
                pending.readers = if crate::goals::replies::inherits(node, &resident)
                    .await
                    .map_err(|error| Failure::new(error.to_string()))?
                {
                    node.residents.working_for(&resident)
                } else {
                    Vec::new()
                };
                pending.working = false;
            }
            by_turn.entry(reserved.2.clone()).or_default().push(pending);
        }
    }
    for (turn, inputs) in by_turn {
        if let Some(turn) = turn {
            let mut handover = crate::delivery::begin_held(node, &resident, &directory, inputs)
                .await
                .map_err(|error| Failure::new(error.to_string()))?;
            crate::speech::bind(node, &resident, &directory, &mut handover, &turn).await?;
        } else {
            // A host that exposes no turn identity can acknowledge transport
            // delivery, but cannot establish an answer obligation for a turn.
            // How its delivery to the host went is kept no longer, as for one
            // bound to a turn.
            for input in inputs {
                crate::speech::settle(node, &directory, &input.delivery.id).await?;
                if let Err(error) = crate::lifecycle::retry::clear(node, &resident, &input.delivery.id).await {
                    node.log.line(format_args!("letting go of how {} went to its host: {error}", input.delivery.id));
                }
            }
        }
    }
    // What this answer took went in with it.
    let here = fastctx_types::Address { machine: node.machine(), resident: resident.clone() };
    node.words.gone_in(&here, ids.iter().map(NoticeId::as_str));
    for id in ids {
        collected.retain(|(owner, notice, _)| *owner != resident || *notice != id);
        node.taking.lock().remove(&(resident.clone(), id));
    }
    for (owner, heard) in collected_notes.iter_mut().filter(|(owner, _)| *owner == resident) {
        // What it held of the context is let go of under the lock answers and
        // turns' words read it under: one that read it before it was
        // acknowledged holds none of it after (`context::reserve`).
        let collecting = (!node.earlier.collect_held()).then(|| crate::context::collecting(node, owner));
        let _collecting = match &collecting {
            Some(collecting) => Some(collecting.lock().await),
            None => None,
        };
        let (working, owner, mut receipt) = (node.clone(), owner.clone(), heard.clone());
        let (result, updated) = fastctx_platform::task::spawn_blocking(move || {
            let result = (|| -> std::io::Result<()> {
                crate::context::acknowledge(&working, &owner, &mut receipt)?;
                crate::scratch::acknowledge(&working, &owner, &mut receipt)?;
                working.residents.acknowledge_heard(&owner, receipt.clone());
                Ok(())
            })();
            (result, receipt)
        })
        .await
        .map_err(|error| Failure::new(error.to_string()))?;
        *heard = updated;
        result.map_err(|error| Failure::new(error.to_string()))?;
    }
    collected_notes.retain(|(owner, _)| *owner != resident);
    if let Some(completed) = completed {
        let owner = fastctx_types::Address { machine: node.machine(), resident: resident.clone() };
        let (working, directory) = (node.clone(), directory.clone());
        // Each record of the confirmation is written without waiting for the
        // disk, and all of them are taken to it at once before it is told
        // confirmed; what goes to another machine waits as before
        // (`"wait_for_disk": ["receipts"]` in `earlier-ways.json` has each wait).
        let at_once = !node.earlier.waits_for_disk("receipts");
        fastctx_platform::task::spawn_blocking(move || {
            let confirm = || {
                crate::retention::confirmed(
                    &working,
                    owner,
                    completed.machine,
                    fastctx_types::run::JobDelivery {
                        shown_whole: shown.as_ref() == Some(&completed.job),
                        job: completed.job,
                        output: completed.output,
                        at: jiff::Timestamp::now(),
                    },
                    None,
                )
            };
            if !at_once {
                return confirm().map(drop);
            }
            if !fastctx_storage::unwaited(confirm)? {
                crate::records::settle(&directory)?;
            }
            Ok(())
        })
        .await
        .map_err(|error| Failure::new(error.to_string()))?
        .map_err(|error| Failure::new(format!("recording job delivery: {error}")))?;
    } else if let Some(job) = shown
        && !crate::here::forget(node, &resident, &job).await?
    {
        let (node, owner) = (node.clone(), fastctx_types::Address { machine: node.machine(), resident });
        fastctx_platform::task::spawn(async move { crate::jobs::forget(&node, town, owner, job).await });
    }
    Ok(Reply::Done)
}

fn active_caller(node: &Node, peer: &Peer) -> Result<(), Failure> {
    if matches!(peer, Peer::Command { .. }) {
        let caller = caller::of(node, peer)?;
        if let Caller::Resident(address) = caller
            && node.is_me(&address.machine)
        {
            node.residents.active(&address.resident)?;
        }
    }
    Ok(())
}

/// `handle`, its future made in a frame of its own: an unoptimized build
/// keeps a slot as large as that future in every frame that makes it inline.
fn handled<'a>(
    node: &'a Arc<Node>,
    peer: &'a Peer,
    call: Call,
) -> std::pin::Pin<Box<dyn Future<Output = Result<Reply, Failure>> + Send + 'a>> {
    Box::pin(handle(node, peer, call))
}

/// What was last seen of a World's uninstall marker, and when.
struct Looked {
    uninstalling: bool,
    at: std::time::Instant,
    looking: bool,
}

/// Whether this World is being uninstalled, as the marker its uninstaller
/// writes says: looked at where that may block, at most once a second, a
/// call meanwhile taking the last answer, so that none waits on the disk for
/// it. A node does not start in a World being uninstalled.
fn uninstalling(node: &Node) -> bool {
    static LOOKED: std::sync::LazyLock<
        fastctx_platform::sync::Mutex<std::collections::HashMap<std::path::PathBuf, Looked>>,
    > = std::sync::LazyLock::new(Default::default);
    let mut looked = LOOKED.lock();
    let seen = looked.entry(node.root.clone()).or_insert_with(|| Looked {
        uninstalling: false,
        at: std::time::Instant::now(),
        looking: false,
    });
    if !seen.looking && seen.at.elapsed() >= std::time::Duration::from_secs(1) {
        seen.looking = true;
        let root = node.root.clone();
        fastctx_platform::task::spawn_blocking(move || {
            let uninstalling = fastctx_platform::disk::is_there(root.join("uninstalled.json"));
            let mut looked = LOOKED.lock();
            looked.insert(root, Looked { uninstalling, at: std::time::Instant::now(), looking: false });
        });
    }
    seen.uninstalling
}

pub(crate) async fn handle(node: &Arc<Node>, peer: &Peer, call: Call) -> Result<Reply, Failure> {
    list_requests::check(&call)?;
    if uninstalling(node) && !matches!(call, Call::UninstallPrepare | Call::HandOver) {
        return Err(Failure::not_run("this World is being uninstalled"));
    }
    if matches!(peer, Peer::Command { resident: Some(address), .. } if !node.is_me(&address.machine)) {
        // A command of another machine's job is found among the jobs kept on disk.
        let (asking, peer) = (node.clone(), peer.clone());
        fastctx_platform::task::blocking(move || active_caller(&asking, &peer)).await?;
    } else {
        active_caller(node, peer)?;
    }
    match call {
        call if crate::record_changes::handles(&call) => crate::record_changes::local(node, peer, call).await,
        call if crate::record_writes::handles(&call) => crate::record_writes::local(node, peer, call).await,
        Call::Desktop { resident, machine, request } => {
            users_voice(node, peer)?;
            crate::desktop::user(node, resident, machine, request).await.map(|answer| Reply::Desktop(Box::new(answer)))
        }
        Call::UseDesktop { resident, turn, machine, action } => {
            present(node, &resident)?;
            crate::desktop::perform(node, peer, resident, turn, machine, action)
                .await
                .map(|answer| Reply::Desktop(Box::new(answer)))
        }
        Call::Goal { resident, machine, account, request } => {
            use crate::town::voice::{Of, may};
            // A goal is read where its conversation may be acted on, and set
            // by the user alone (`goals`).
            let of = match &request {
                fastctx_types::goals::Request::Read
                | fastctx_types::goals::Request::Past
                | fastctx_types::goals::Request::History { .. } => {
                    Of::Conversation { resident: &resident, machine: machine.as_ref() }
                }
                _ => Of::Person("a goal is set by the user; a conversation marks its own with fastctx goal"),
            };
            let acting = crate::around::acting_of(node, &may(node, peer, of)?);
            crate::goals::calls::user(node, &acting, resident, machine, account, request)
                .await
                .map(|updated| Reply::Goal { updated: Box::new(updated) })
        }
        Call::GoalCommand { hub, account, job, request } => {
            crate::goals::calls::command(node, peer, hub, account, job, request)
                .await
                .map(|updated| Reply::Goal { updated: Box::new(updated) })
        }
        Call::TurnEvidence { resident, turn, refresh_limits } => {
            crate::town::voice::may(
                node,
                peer,
                crate::town::voice::Of::Conversation { resident: &resident, machine: None },
            )?;
            let evidence = crate::turn_evidence::snapshot(node, &resident, turn, refresh_limits).await?;
            let text = crate::turn_evidence::words::render(&evidence);
            Ok(Reply::TurnEvidence { evidence: Box::new(evidence), text })
        }
        Call::CompactBetweenTurns { resident } => {
            crate::town::voice::may(
                node,
                peer,
                crate::town::voice::Of::Conversation { resident: &resident, machine: None },
            )?;
            crate::turn_evidence::submitted::compact(node, resident).await.map(|result| Reply::Compacted { result })
        }
        Call::Timer { timer } => crate::timers::call(node, peer, timer).await,
        Call::ClaudeSessionDirectory { session, previous, cwd, process, conversation, home, background } => {
            if !matches!(peer, Peer::Session { host } if host.agent.as_str() == "claude") {
                users_voice(node, peer)?;
            }
            crate::claude::pairing::directory(node, session, previous, cwd, conversation, process, home, background)
                .await
                .map(|path| Reply::ClaudeSessionDirectory { path })
        }
        Call::Arrive { host, hints } => {
            // A managed machine takes no session of its own agents.
            crate::managed::refuse(node)?;
            // A call proven by the World's mod names its session; a Claude
            // session of the user's own carries no mod and arrives by its
            // connection, as any other (`world-layers.md`).
            if hints.tool_use_id.is_some() {
                let id = hints.tool_use_id.as_deref().filter(|id| !id.is_empty()).ok_or_else(|| {
                    Failure::new("Claude did not supply a tool use id; its session cannot be identified")
                })?;
                if let Some(resident) = &hints.resident {
                    node.residents.active(resident)?;
                }
                let mut whereabouts = crate::claude::identify(node, id).await?;
                whereabouts.machine = Some(node.machine());
                if hints.resident.is_some_and(|resident| resident != whereabouts.resident) {
                    return Err(fastctx_types::authorization::Denial::new(
                        fastctx_types::authorization::DenialReason::NoSubject,
                        "the Claude call belongs to a different conversation",
                    )
                    .into());
                }
                return Ok(Reply::Arrived(whereabouts));
            }
            let codex = host.agent.as_str() == "codex";
            let process = hints.host_process.clone();
            // A session the World does not know is the owner's own when the
            // user's own program runs it; one the World's Codex host runs,
            // under a login that assists other accounts, may be a thread one
            // of their conversations spawned (`crate::adoption`).
            let unknown = hints.resident.is_none()
                && hints.was.is_none()
                && hints.thread.as_deref().is_none_or(|thread| node.residents.resident_of_thread(thread).is_none());
            let own = hints
                .host_process
                .as_ref()
                .is_some_and(|started| !node.codex.all().iter().any(|world| world.process().as_ref() == Some(started)));
            let arrival = crate::adoption::Arrival { login: crate::adoption::Login::Named(hints.home.clone()), own };
            if unknown && let Err(error) = crate::adoption::owners_own(node, host.agent.as_str(), &arrival) {
                node.log.line(format_args!("refused a {} session the World did not start: {error}", host.agent));
                return Err(Failure::new(error.to_string()));
            }
            let mut whereabouts = node.residents.arrive(&node.world, &node.machine(), host, hints)?;
            whereabouts.machine = Some(node.machine());
            if let Err(error) = crate::codex::native_context::observe(node, &whereabouts.resident).await {
                node.log.line(format_args!("initializing {}'s context observation: {error}", whereabouts.resident));
            }
            if codex
                && node.residents.about(&whereabouts.resident).is_some_and(|(about, _)| !about.world_started)
                && let Err(error) = crate::codex::native_lifetime::record(&node.world, &whereabouts.resident, process)
            {
                node.log.line(format_args!("recording the native host of {}: {error}", whereabouts.resident));
            }
            Ok(Reply::Arrived(whereabouts))
        }
        Call::PrepareMedia { resident, turn, reference } => {
            present(node, &resident)?;
            crate::media::prepare::file(node, peer, resident, turn, reference).await.map(Reply::MediaPrepared)
        }
        Call::ReadMedia { resident, item, source, selection } => {
            present(node, &resident)?;
            let page = crate::media::read(node, peer, resident.clone(), source, *selection).await?;
            let page = match item {
                Some(item) => crate::attachments::frames::retain(node, &resident, &item, page).await,
                None => page,
            };
            Ok(Reply::Media(page))
        }
        Call::Run { resident, request, node: target, call_id, .. } => {
            let town = town_of(node, &resident)?;
            // Antigravity names no call; its conversation's own does.
            let call_id = match call_id {
                Some(id) => Some(id),
                None => crate::antigravity::calls::run_call(node, &resident, &request).await?,
            };
            let reply = run(node, resident.clone(), town, request, target, call_id.as_deref()).await?;
            crate::attachment_files::job_picture::remember(
                &Address { machine: node.machine(), resident },
                call_id.as_deref(),
                &reply,
            );
            Ok(Reply::Run(reply))
        }
        Call::StoreRunFacts { resident, call_id, facts } => {
            if !matches!(peer, Peer::Session { .. }) {
                return Err(Failure::new("tool call facts come from a session's adapter"));
            }
            crate::run_facts::keep_for(node, &resident, &call_id, &facts)
                .await
                .map_err(|error| Failure::new(format!("recording tool call facts: {error}")))?;
            Ok(Reply::Done)
        }
        Call::RecordRunFailure { resident, call_id, error } => {
            if !matches!(peer, Peer::Session { .. }) {
                return Err(Failure::new("tool call facts come from a session's adapter"));
            }
            crate::run_facts::record_failure(node, &resident, &call_id, &error)
                .await
                .map_err(|error| Failure::new(format!("recording tool call facts: {error}")))?;
            Ok(Reply::Done)
        }
        Call::Write { resident: Some(resident), op, node: target, .. } => {
            let town = town_of(node, &resident)?;
            write(node, resident, town, op, target).await.map(|outcome| Reply::Written { outcome })
        }
        Call::Write { resident: None, op, node: target, town, job } => {
            if target.is_some() {
                return Err(Failure::new(
                    "write commands run on this machine; run the command on the destination machine",
                ));
            }
            crate::write_command::write(node, peer, town, op, job).await.map(|outcome| Reply::Written { outcome })
        }
        Call::JobChanged { job, owner, town } => node.jobs.changed(node, job, owner, town).await.map(|()| Reply::Done),
        Call::Stepped { job, town, id, began, ended, did } => {
            let told = crate::step_command::Told { job, town, id, began, ended, did };
            crate::step_command::stepped(node, peer, told).await.map(|()| Reply::Done)
        }
        Call::FetchAttachment { id } => {
            let caller = caller::of(node, peer)?;
            let Caller::Resident(owner) = &caller else {
                return Err(Failure::refused("fetch an attachment inside a conversation's script"));
            };
            let acting = crate::around::acting_of(node, &caller);
            let path = crate::attachments::requested::fetch(node, owner, &acting, id).await?;
            Ok(Reply::AttachmentFetched { path })
        }
        Call::PrepareCopies { paths } => {
            let caller = caller::of(node, peer)?;
            node.authorize_here(&crate::around::acting_of(node, &caller))?;
            crate::replicas::sync::repair_paths(node, &paths).await.map_err(Failure::new)?;
            Ok(Reply::Done)
        }
        Call::Saw { owner, town: _, seen } => {
            crate::replicas::writing::saw(node, &owner, &seen).await?;
            let (world, here) = (node.world.clone(), node.names());
            blocking("recording what was seen", move || crate::residents::record_seen(&world, &here, &owner, &seen))
                .await
                .map(|()| Reply::Done)
        }
        Call::Who { all, town, since } => {
            let caller = caller::of(node, peer)?;
            let town = town.or_else(|| caller.town(node));
            let acting = crate::around::acting_of(node, &caller);
            let here_too = crate::around::works_here(node, &acting);
            let you = match caller {
                caller::Caller::Resident(address) => Some(address),
                _ => None,
            };
            let since = match since {
                Some(at) => Some(at),
                None => match &you {
                    Some(address) if node.is_me(&address.machine) => {
                        let world = node.world.clone();
                        let id = address.resident.clone();
                        blocking("reading the previous turn", move || {
                            crate::activity::last_turn(&world.conversation(&id))
                        })
                        .await?
                    }
                    _ => None,
                },
            };
            let mut reply = who(node, &acting, here_too, all, town, since).await?;
            // The machines the asking conversation involves, named in the head
            // of `w` however many there are.
            if let Some(address) = &you
                && node.is_me(&address.machine)
                && let Some((about, _)) = node.residents.about(&address.resident)
            {
                reply.involved = about.focus.machines.iter().map(|focused| focused.machine.name.clone()).collect();
            }
            reply.you = you;
            Ok(Reply::Who(reply))
        }
        Call::Since { since, town, recent } => {
            let caller = caller::of(node, peer)?;
            let acting = crate::around::acting_of(node, &caller);
            let here_too = crate::around::works_here(node, &acting);
            crate::since::query(node, &acting, here_too, since, town, recent.as_ref()).await.map(Reply::Since)
        }
        Call::Look { ids, machine } => {
            let caller = caller::of(node, peer)?;
            let acting = crate::around::acting_of(node, &caller);
            let here_too = crate::around::works_here(node, &acting);
            Ok(Reply::Looked { looked: crate::look::look(node, &acting, here_too, ids, machine.as_ref()).await })
        }
        Call::StopJob { job, machine, hub } => {
            let caller = caller::of(node, peer)?;
            let acting = crate::around::acting_of(node, &caller);
            let here_too = crate::around::works_here(node, &acting);
            let by = match caller {
                Caller::Resident(address) => address.tag(),
                Caller::User => fastctx_types::residents::STOPPED_BY_USER.to_string(),
                Caller::Session(agent) => format!("a {agent} session"),
            };
            let machine = machine.map(|name| crate::reach::Written { name, hub });
            crate::stop::stop(node, &acting, here_too, by, job, machine).await
        }
        Call::Talk { to, machine, text, attachments, files_on, id } => {
            if let Caller::Resident(address) = caller::of(node, peer)? {
                crate::town::voice::may(
                    node,
                    peer,
                    crate::town::voice::Of::Conversation { resident: &to, machine: machine.as_ref() },
                )?;
                if to == address.resident {
                    return Err(Failure::not_run("a conversation does not speak to itself"));
                }
                if !attachments.is_empty() {
                    return Err(Failure::not_run(
                        "a conversation's words to another carry no attachments; say in them which files to read and where",
                    ));
                }
                return crate::colleagues::talk_from(node, address.resident, to, machine, text)
                    .await
                    .map(|(to, landed)| Reply::Spoken { to, landed, delivery: None });
            }
            users_voice(node, peer)?;
            // Named as the machine they go to names them: by the machine
            // they were typed on and the device's own id for them.
            let delivery = id.as_deref().map(|id| crate::speech::talk_id(node, None, &node.machine(), id));
            crate::talk::talk(node, to, machine, text, attachments, files_on, id)
                .await
                .map(|(to, landed)| Reply::Spoken { to, landed, delivery })
        }
        Call::Agents { machine, at_once } => {
            let acting = crate::around::acting_of(node, &caller::of(node, peer)?);
            crate::agents::query(node, &acting, machine, at_once).await.map(Reply::Agents)
        }
        Call::ClaudeConsent { machine, accept, home } => {
            // The flag opening the workbench writes: asked as that is.
            let caller = crate::town::voice::may(node, peer, crate::town::voice::Of::Machine(Some(&machine)))?;
            crate::managed::refuse(node)?;
            let acting = crate::around::acting_of(node, &caller);
            let by = match &caller {
                Caller::Resident(address) => format!("{address} on {machine}"),
                _ => format!("the user on {machine}"),
            };
            crate::consent::call(node, &acting, machine.clone(), accept, home, by)
                .await
                .map(|(accepted, changed)| Reply::ClaudeConsent { machine: machine.name, accepted, changed })
        }
        Call::Homes { machine, change } => {
            let acting = crate::town::voice::acting(node, peer, crate::town::voice::Of::Machine(Some(&machine)))?;
            crate::homes::call(node, &acting, machine, change).await.map(|()| Reply::Done)
        }
        Call::AgentLogins { machine, at_once } => {
            let acting = crate::around::acting_of(node, &caller::of(node, peer)?);
            crate::logins::query(node, &acting, machine, at_once).await.map(Reply::AgentLogins)
        }
        Call::ScanAgents { machine, stop } => {
            let acting = crate::town::voice::acting(node, peer, crate::town::voice::Of::Machine(Some(&machine)))?;
            crate::managed::refuse(node)?;

            let here = node.is_here(&machine);
            crate::logins::remote::scan(node, &acting, machine, stop)
                .await
                .map(|logins| logins_seen(node, here, logins))
        }
        Call::AddAgentLogin { machine, agent, dir } => {
            let acting = crate::town::voice::acting(node, peer, crate::town::voice::Of::Machine(Some(&machine)))?;
            crate::managed::refuse(node)?;

            let here = node.is_here(&machine);
            crate::logins::remote::add(node, &acting, machine, agent, dir)
                .await
                .map(|logins| logins_seen(node, here, logins))
        }
        Call::AgentFolder { machine, dir, change } => {
            let acting = crate::town::voice::acting(node, peer, crate::town::voice::Of::Machine(Some(&machine)))?;
            crate::managed::refuse(node)?;

            let here = node.is_here(&machine);
            crate::logins::remote::folder(node, &acting, machine, dir, change)
                .await
                .map(|logins| logins_seen(node, here, logins))
        }
        Call::SetAgentTitle { machine, agent, dir, on } => {
            let acting = crate::town::voice::acting(node, peer, crate::town::voice::Of::Machine(Some(&machine)))?;
            crate::managed::refuse(node)?;

            let here = node.is_here(&machine);
            crate::logins::remote::set_title(node, &acting, machine, agent, dir, on)
                .await
                .map(|logins| logins_seen(node, here, logins))
        }
        Call::SetAgentResetInPlace { machine, agent, dir, on } => {
            let acting = crate::town::voice::acting(node, peer, crate::town::voice::Of::Machine(Some(&machine)))?;
            crate::managed::refuse(node)?;

            let here = node.is_here(&machine);
            crate::logins::remote::set_resets_in_place(node, &acting, machine, agent, dir, on)
                .await
                .map(|logins| logins_seen(node, here, logins))
        }
        Call::SetAgentWeek { machine, agent, dir, week, swing } => {
            let acting = crate::town::voice::acting(node, peer, crate::town::voice::Of::Machine(Some(&machine)))?;
            crate::managed::refuse(node)?;

            let here = node.is_here(&machine);
            crate::logins::remote::set_week(node, &acting, machine, agent, dir, week, swing)
                .await
                .map(|logins| logins_seen(node, here, logins))
        }
        Call::ResetAgentUsage { machine, agent, dir, id, to_tenths, week_end, holder } => {
            let acting = crate::town::voice::acting(node, peer, crate::town::voice::Of::Machine(Some(&machine)))?;
            crate::managed::refuse(node)?;

            let looked = crate::logins::remote::Looked { week_end, holder };
            let here = node.is_here(&machine);
            crate::logins::remote::reset_usage(node, &acting, machine, agent, dir, id, to_tenths, looked)
                .await
                .map(|logins| logins_seen(node, here, logins))
        }
        Call::RiskPause { machine, agent, dir, by, ask } => {
            // Asked as the holder named, which must be one the caller works for.
            crate::town::voice::may(node, peer, crate::town::voice::Of::Machine(Some(&machine)))?;
            crate::town::voice::may(node, peer, crate::town::voice::Of::Serving(&by))?;
            crate::managed::refuse(node)?;

            crate::risk::ask(node, machine, agent, dir, by, ask).await.map(|pauses| Reply::RiskPauses { pauses })
        }
        Call::RiskAuto { machine, agent, dir, by, off } => {
            // Asked as the holder named, which must be one the caller works for.
            crate::town::voice::may(node, peer, crate::town::voice::Of::Machine(Some(&machine)))?;
            crate::town::voice::may(node, peer, crate::town::voice::Of::Serving(&by))?;
            crate::managed::refuse(node)?;
            crate::risk::ask_auto(node, machine, agent, dir, by, off).await.map(|pauses| Reply::RiskPauses { pauses })
        }
        Call::RiskArchive { machine, resident, by } => {
            crate::town::voice::may(
                node,
                peer,
                crate::town::voice::Of::Person(
                    "a sealed conversation's archive is read by a person, never into a model",
                ),
            )?;
            crate::risk::read_archive(node, machine, resident, by).await.map(|read| Reply::RiskArchive(Box::new(read)))
        }
        Call::RiskEvents { machine, agent, dir, by } => {
            // Asked as the holder named, which must be one the caller works for.
            crate::town::voice::may(node, peer, crate::town::voice::Of::Machine(Some(&machine)))?;
            crate::town::voice::may(node, peer, crate::town::voice::Of::Serving(&by))?;
            crate::risk::read_events(node, machine, agent, dir, by).await.map(|events| Reply::RiskEvents { events })
        }
        Call::ChangeAgentModels { machine, agent, dir, change } => {
            let acting = crate::town::voice::acting(node, peer, crate::town::voice::Of::Machine(Some(&machine)))?;
            crate::managed::refuse(node)?;

            let here = node.is_here(&machine);
            crate::logins::remote::change_models(node, &acting, machine, agent, dir, change)
                .await
                .map(|logins| logins_seen(node, here, logins))
        }
        Call::SetIdleCompaction { machine, agent, dir, setting } => {
            let acting = crate::town::voice::acting(node, peer, crate::town::voice::Of::Machine(Some(&machine)))?;
            crate::managed::refuse(node)?;

            let here = node.is_here(&machine);
            crate::logins::remote::set_idle_compaction(node, &acting, machine, agent, dir, setting)
                .await
                .map(|logins| logins_seen(node, here, logins))
        }
        Call::PreviewAgentChange { machine, agent, dir, into, take_back, workbench } => {
            let acting = crate::town::voice::acting(node, peer, crate::town::voice::Of::Machine(Some(&machine)))?;
            crate::managed::refuse(node)?;

            crate::logins::remote::preview(node, &acting, machine, agent, dir, into, take_back, workbench)
                .await
                .map(|preview| Reply::AgentChangePreview(Box::new(preview)))
        }
        Call::ChangeAgentLogin { machine, agent, dir, into, raise_output_limit, take_back, expected, workbench } => {
            let acting = crate::town::voice::acting(node, peer, crate::town::voice::Of::Machine(Some(&machine)))?;
            crate::managed::refuse(node)?;

            crate::logins::remote::change(
                node,
                &acting,
                machine,
                agent,
                dir,
                into,
                raise_output_limit,
                take_back,
                expected,
                workbench,
            )
            .await
            .map(|change| Reply::AgentLoginChanged(Box::new(change)))
        }
        Call::SignInAgentLogin { machine, agent, dir, step } => {
            let acting = crate::town::voice::acting(node, peer, crate::town::voice::Of::Machine(Some(&machine)))?;
            crate::managed::refuse(node)?;

            crate::logins::remote::sign_in(node, &acting, machine, agent, dir, step).await.map(Reply::AgentSignIn)
        }
        Call::ReadAgentLimits { machine, agent, dir } => {
            let acting = crate::town::voice::acting(node, peer, crate::town::voice::Of::Machine(Some(&machine)))?;
            let here = node.is_here(&machine);
            crate::logins::remote::read_limits(node, &acting, machine, agent, dir)
                .await
                .map(|logins| logins_seen(node, here, logins))
        }
        Call::AgentCalls { machine, agent, dir, query } => {
            let acting = crate::town::voice::acting(node, peer, crate::town::voice::Of::Machine(Some(&machine)))?;
            crate::logins::remote::calls(node, &acting, machine, agent, dir, query)
                .await
                .map(|page| Reply::AgentCalls(Box::new(page)))
        }
        Call::AgentUsage { machine, agent, dir, lean, history } => {
            let acting = crate::town::voice::acting(node, peer, crate::town::voice::Of::Machine(Some(&machine)))?;
            crate::logins::remote::usage(node, &acting, machine, agent, dir, lean, history)
                .await
                .map(|report| Reply::AgentUsage(Box::new(report)))
        }
        Call::FindFiles { machine, request } => {
            let acting = crate::around::acting_of(node, &caller::of(node, peer)?);
            crate::file_search::call(node, &acting, machine, request).await.map(Reply::FilesFound)
        }
        Call::Folders { machine, path, cursor, include_files } => {
            crate::town::voice::may(node, peer, crate::town::voice::Of::Work(machine.as_ref()))?;
            let acting = crate::around::acting_of(node, &caller::of(node, peer)?);
            crate::focus::folders(node, &acting, machine, path, cursor, include_files).await.map(Reply::Folders)
        }
        Call::DoctorCalls { after } => {
            crate::town::voice::may(node, peer, crate::town::voice::Of::Machine(None))?;
            let snapshot = fastctx_platform::task::spawn_blocking(move || crate::intake::snapshot_bounded(after))
                .await
                .map_err(|error| Failure::new(error.to_string()))?;
            Ok(Reply::DoctorCalls { calls: snapshot.calls, partial: snapshot.partial, next: snapshot.next })
        }
        Call::MigrateLogin { machine, request } => {
            let acting = crate::town::voice::acting(node, peer, crate::town::voice::Of::Machine(Some(&machine)))?;
            crate::migration_control::forward(node, &acting, machine, request).await.map(Reply::LoginMigration)
        }
        Call::AcceptLogin { operation } => {
            crate::town::voice::may(
                node,
                peer,
                crate::town::voice::Of::Person("only the operator may accept a login"),
            )?;
            #[cfg(target_os = "linux")]
            {
                crate::login_transfer::activate(node, &operation).await.map_err(Failure::new)?;
                Ok(Reply::Done)
            }
            #[cfg(not(target_os = "linux"))]
            {
                let _ = operation;
                Err(Failure::refused("login transfer requires Linux"))
            }
        }
        Call::AdoptConversation { resident } => {
            crate::town::voice::may(node, peer, crate::town::voice::Of::Machine(None))?;
            crate::assets::takeover::adopt(node, &resident).map_err(Failure::new)?;
            Ok(Reply::Done)
        }
        Call::SyncStatus { hub, account, hours, machine } => {
            let whose = fastctx_types::access::HubAccount { hub: hub.clone(), account: account.clone() };
            crate::town::voice::may(node, peer, crate::town::voice::Of::Serving(&whose))?;
            let assets =
                node.assets.as_ref().ok_or_else(|| Failure::new("the asset library is unavailable".to_string()))?;
            let link = node
                .links()
                .into_iter()
                .find(|link| link.membership().id == hub)
                .ok_or_else(|| Failure::new(format!("this machine is not on {hub}")))?;
            let (local, hub, unreached) = crate::assets::standing::status(assets, &link, account, hours, machine).await;
            Ok(Reply::SyncStatus { local, hub, unreached })
        }
        Call::DoctorReadings => {
            crate::town::voice::may(node, peer, crate::town::voice::Of::Machine(None))?;
            let working = node.clone();
            let scenes = fastctx_platform::task::spawn_blocking(move || {
                crate::asset_preservation::report(&working);
                fastctx_platform::scene::kept()
            })
            .await
            .map_err(|error| Failure::new(error.to_string()))?;
            // What the queue's table holds is counted when it is asked after.
            if let Err(error) = node.durable_jobs.measure().await {
                node.log.line(format_args!("measuring the job queue: {error}"));
            }
            Ok(Reply::DoctorReadings {
                readings: Box::new(fastctx_platform::readings::snapshot()),
                health: fastctx_platform::health::summary(),
                scenes: scenes.into_iter().map(|scene| scene.display().to_string()).collect(),
            })
        }
        Call::DoctorChecks { machine } => {
            // As work on the machine asked: a conversation reads the checks of
            // one its accounts may work on, this one judged here, another by
            // that machine (`Purpose::Hands`).
            let caller = caller::of(node, peer)?;
            let acting = crate::around::acting_of(node, &caller);
            let here = machine.as_ref().is_none_or(|machine| node.is_here(machine));
            let user = matches!(caller, Caller::User);
            if here && !user && !crate::around::works_here(node, &acting) {
                return Err(Failure::refused("only who may work on this machine reads its checks"));
            }
            crate::checks::query(node, &acting, machine).await.map(|checks| Reply::DoctorChecks {
                checks: Box::new(if user { checks } else { crate::checks::for_others(checks) }),
            })
        }
        Call::Stats { machine, after, seen } => {
            crate::town::voice::may(node, peer, crate::town::voice::Of::Work(machine.as_ref()))?;
            let acting = crate::around::acting_of(node, &caller::of(node, peer)?);
            crate::stats::query(node, &acting, machine, after, seen).await.map(|stats| Reply::Stats(Box::new(stats)))
        }
        Call::MemoryRoom { machine, bytes } => {
            crate::town::voice::may(node, peer, crate::town::voice::Of::Machine(machine.as_ref()))?;
            let acting = crate::around::acting_of(node, &caller::of(node, peer)?);
            crate::memory_room::query(node, &acting, machine, bytes).await.map(|bytes| Reply::MemoryRoom { bytes })
        }
        Call::Open { agent, town, node: target, text, model, reasoning_effort, attachments, mut choices } => {
            let caller = caller::of(node, peer)?;
            let text = match &caller {
                // Opened by a conversation for the account it works for, its
                // first words say whose they are.
                Caller::Resident(address) => {
                    // On a computer in no network, for its user, as they do.
                    let of = if node.links().is_empty() {
                        crate::town::voice::Of::Machine(None)
                    } else {
                        crate::town::voice::Of::Account { hub: None, account: None }
                    };
                    crate::town::voice::may(node, peer, of)?;
                    choices.account = crate::town::voice::opening(node, &caller, choices.account.take())?;
                    let (source, _) = node
                        .residents
                        .about(&address.resident)
                        .ok_or_else(|| crate::forget::gone(node, &address.resident))?;
                    choices.private_chat |= source.private_chat;
                    format!(
                        "These words are from the conversation {} on {}, which opened this one; the user did not type them.\n\n{text}",
                        address.resident, address.machine
                    )
                }
                _ => {
                    users_voice(node, peer)?;
                    text
                }
            };
            crate::managed::refuse(node)?;

            let options = fastctx_types::agents::SessionOptions { model, reasoning_effort, ..Default::default() };
            let acting = crate::around::acting_of(node, &caller);
            crate::talk::submission::open(node, &acting, agent, town, target, text, options, attachments, choices)
                .await
                .map(|(resident, landed)| Reply::Opened { resident, landed })
        }
        Call::Collaboration { resident, machine } => {
            let acting = crate::town::voice::acting(
                node,
                peer,
                crate::town::voice::Of::Conversation { resident: &resident, machine: machine.as_ref() },
            )?;
            crate::colleagues::tree::query(node, &acting, resident, machine)
                .await
                .map(|tree| Reply::Collaboration(Box::new(tree)))
        }
        Call::Stop { resident, machine, turn, words } => {
            // A colleague its parent asked for, as the parent's; any other a
            // conversation may act on, as the user stops it.
            if let Caller::Resident(parent) = caller::of(node, peer)?
                && crate::voice::asker_of(node, &resident).is_some_and(|(asker, _)| asker.resident == parent.resident)
            {
                crate::town::voice::residing(node, &parent)?;
                return crate::colleagues::stopping::stop(node, parent, resident, machine).await;
            }
            let acting = crate::town::voice::acting(
                node,
                peer,
                crate::town::voice::Of::Conversation { resident: &resident, machine: machine.as_ref() },
            )?;
            crate::talk::stop_as(node, &acting, resident, machine, turn, words)
                .await
                .map(|(resident, stopped)| Reply::Stopped { resident, stopped })
        }
        Call::Data(call) => {
            // What this machine keeps is its owner's to read and change; that
            // the application came to its front, the person's alone to say.
            let of = match &call {
                fastctx_types::data::DataCall::LocateFile { .. }
                | fastctx_types::data::DataCall::Storage { .. }
                | fastctx_types::data::DataCall::Histories { .. } => {
                    crate::town::voice::Of::Person("the signed-in person manages storage")
                }
                fastctx_types::data::DataCall::AppOpened { .. } => {
                    crate::town::voice::Of::Person("the application says it came to the front")
                }
                _ => crate::town::voice::Of::Machine(None),
            };
            crate::town::voice::may(node, peer, of)?;
            crate::data::answer(node, call).await.map(Reply::Data)
        }
        Call::Update(call) => {
            // Which versions this machine runs is the user's to choose.
            crate::town::voice::may(node, peer, crate::town::voice::Of::Machine(None))?;
            Box::pin(crate::updates::submission::local(node, call)).await.map(|state| Reply::Update(Box::new(state)))
        }
        Call::UpdateMachine { machine } => {
            crate::town::voice::may(node, peer, crate::town::voice::Of::Work(Some(&machine)))?;
            let acting = crate::around::acting_of(node, &caller::of(node, peer)?);
            let update = fastctx_types::update::UpdateCall::Kernel { version: None };
            Box::pin(crate::updates::submission::machine(node, &acting, machine, update))
                .await
                .map(|state| Reply::Update(Box::new(state)))
        }
        Call::MachineCopies { machine, ask } => {
            let acting = crate::town::voice::acting(node, peer, crate::town::voice::Of::Machine(Some(&machine)))?;
            crate::assets::copies::machine(node, &acting, machine, ask).await.map(Reply::MachineCopies)
        }
        Call::ConversationRetention { machine, ask, account } => {
            // The owner's rule is the machine's; an assisted account's own,
            // and what it may read of the rule, its own.
            let of = match (&ask, &account) {
                (fastctx_types::conversation_retention::RetentionAsk::Owner { .. }, _) | (_, None) => {
                    crate::town::voice::Of::Machine(Some(&machine))
                }
                (_, Some(account)) => crate::town::voice::Of::Serving(account),
            };
            let caller = crate::town::voice::may(node, peer, of)?;
            // An account named is one the caller works for, whatever is asked.
            if let Some(account) = &account {
                crate::town::voice::may(node, peer, crate::town::voice::Of::Serving(account))?;
            }
            let acting = crate::around::acting_of(node, &caller);
            crate::conversation_retention::machine(node, &acting, machine, account, ask)
                .await
                .map(Reply::ConversationRetention)
        }
        Call::MachineUpdates { machine, update } => {
            crate::town::voice::may(node, peer, crate::town::voice::Of::Work(Some(&machine)))?;
            let acting = crate::around::acting_of(node, &caller::of(node, peer)?);
            Box::pin(crate::updates::submission::machine(node, &acting, machine, update))
                .await
                .map(|state| Reply::Update(Box::new(state)))
        }
        Call::Manage { resident, machine, action } => {
            let acting = crate::town::voice::acting(
                node,
                peer,
                crate::town::voice::Of::Conversation { resident: &resident, machine: machine.as_ref() },
            )?;
            crate::management::manage(node, &acting, resident, machine, action)
                .await
                .map(|(resident, managed)| Reply::Managed { resident, managed })
        }
        Call::Forget { resident, machine } => {
            let acting = crate::town::voice::acting(
                node,
                peer,
                crate::town::voice::Of::Conversation { resident: &resident, machine: Some(&machine) },
            )?;
            let address = fastctx_types::Address { machine: machine.name.clone(), resident: resident.clone() };
            crate::forget::ask(node, &acting, resident, machine)
                .await
                .map(|how| Reply::Forgetting { resident: address, how })
        }
        Call::Control { resident, machine, control } => {
            crate::town::voice::control_allowed(node, peer, &control)?;
            let acting = crate::town::voice::acting(
                node,
                peer,
                crate::town::voice::Of::Conversation { resident: &resident, machine: machine.as_ref() },
            )?;
            crate::control::control(node, &acting, resident, machine, control)
                .await
                .map(|(resident, controlled)| Reply::Controlled { resident, controlled })
        }
        Call::Composer { resident, machine, request } => {
            users_voice(node, peer)?;
            crate::composer::request(node, resident, machine, request)
                .await
                .map(|updated| Reply::Composer(Box::new(updated)))
        }
        // What an interface shows of a conversation anywhere, read with this
        // computer's logins: the user's alone.
        Call::ItemDetail { resident, machine, turn, item } => {
            users_voice(node, peer)?;
            crate::held_history::item_detail(node, resident, machine, turn, item)
                .await
                .map(|(resident, detail)| Reply::ItemDetail { resident, detail })
        }
        Call::AgentActivity { resident, machine, agent, window } => {
            users_voice(node, peer)?;
            crate::agent_activity::read(node, resident, machine, agent, window)
                .await
                .map(|(resident, activity)| Reply::AgentActivity { resident, activity: Box::new(activity) })
        }
        Call::Offers { resident, machine } => {
            users_voice(node, peer)?;
            crate::control::offers(node, &fastctx_types::access::Acting::Here, resident, machine).await.map(
                |(resident, mut offers)| {
                    offers.control_reply_envelope = false;
                    Reply::Offers { resident, offers: Box::new(offers) }
                },
            )
        }
        Call::Attach { resident } => {
            users_voice(node, peer)?;
            crate::attach::command(node, &resident).await.map(Reply::Attachable)
        }
        Call::HoldHost { .. } => Err(Failure::new("a host lease uses its own connection")),
        Call::WatchMany | Call::Watch { .. } => Err(Failure::new("a watch is answered as it goes, not at once")),
        Call::On { .. } => Err(Failure::new("an on is answered as it goes, not at once")),
        Call::ReadFile { .. } => Err(Failure::new("a file read is answered as a byte stream")),
        Call::ReadAttachment { .. } => Err(Failure::new("an attachment read is answered as a byte stream")),
        Call::ReadLines { .. } | Call::ReadLineNotes { .. } => {
            Err(Failure::new("logical rows are answered as a text stream"))
        }
        Call::Thumbnail { machine, request } => {
            users_voice(node, peer)?;
            crate::thumbnail::call(node, machine, request).await.map(Reply::Thumbnail)
        }
        Call::AttachmentThumbnail { attachment, max } => {
            users_voice(node, peer)?;
            crate::thumbnail::attachment(node, attachment, max).await.map(Reply::Thumbnail)
        }
        Call::Lines { machine, request } => {
            users_voice(node, peer)?;
            crate::lines::call(node, node.machine(), machine, request).await.map(Reply::Lines)
        }
        Call::AttachmentPlaces { target, machine, account, preferred } => {
            users_voice(node, peer)?;
            crate::attachments::destinations::query(node, target, machine, account, preferred)
                .await
                .map(Reply::AttachmentPlaces)
        }
        Call::Upload { .. } => Err(Failure::new("an upload requires its byte stream on a dedicated connection")),
        Call::Collect { .. } | Call::Taken { .. } => Err(Failure::new("this is asked on a session's own connection")),
        Call::Wait { .. } => Err(Failure::new("a wait is asked on a command's own connection")),
        Call::Ask { resident, label, prompt, callee, login } => {
            if matches!(peer, Peer::Command { .. })
                && let Caller::Resident(caller) = caller::of(node, peer)?
                && (!node.is_me(&caller.machine) || caller.resident != resident)
            {
                return Err(Failure::refused("a conversation cannot request work on behalf of another conversation"));
            }
            present(node, &resident)?;
            crate::talk::submission::ask(node, resident, label, prompt, callee, login)
                .await
                .map(|born| Reply::Asked { colleague: born.colleague, waiting: born.waiting })
        }
        Call::Message { resident, to, machine, text, login } => {
            present(node, &resident)?;
            crate::colleagues::message(node, resident, to, machine, text, login.as_ref())
                .await
                .map(|(to, landed)| Reply::Spoken { to, landed, delivery: None })
        }
        Call::Say { resident, message, status, attachments } => {
            present(node, &resident)?;
            crate::voice::say(node, &resident, &message, status, &attachments).await.map(|()| Reply::Told)
        }
        Call::MemorySettings { .. } => Err(Failure::not_run("history has no per-account switch; update the app")),
        Call::Layer { hub, account, layer } => {
            users_voice(node, peer)?;
            crate::layers::call(node, hub, account, layer).await.map(Reply::Layer)
        }
        Call::Book { machine, query } => {
            // What the book answers is what the caller's accounts may see.
            crate::town::voice::may(node, peer, crate::town::voice::Of::Account { hub: None, account: None })?;
            let acting = crate::around::acting_of(node, &caller::of(node, peer)?);
            crate::activity_book::answer(node, &acting, machine, query)
                .await
                .map(|answer| Reply::Book(Box::new(answer)))
        }
        Call::BringIn { resident } => {
            crate::town::voice::may(
                node,
                peer,
                crate::town::voice::Of::Conversation { resident: &resident, machine: None },
            )?;
            crate::layers::bring_in(node, &resident).map(|()| Reply::Told)
        }
        Call::WatchHistory { .. } => Err(Failure::new("a history watch is answered as it changes")),
        Call::History(request) => {
            // What it reaches of a project's history is judged by the
            // accounts the caller works for.
            let caller =
                crate::town::voice::may(node, peer, crate::town::voice::Of::Account { hub: None, account: None })?;
            crate::history::api::call(node, &caller, request).await.map(Reply::History)
        }
        Call::HistoryDelete { path } => crate::history::delete::command(node, peer, path).await.map(Reply::History),
        Call::TimelinePreview { machine, resident } => {
            users_voice(node, peer)?;
            let page = crate::timeline::last_page::get(node, machine, resident).await;
            Ok(Reply::Timeline(page.unwrap_or(fastctx_types::timeline_pages::TimelineTold::Reread)))
        }
        Call::Timeline { machine, request } => {
            let admitted = Call::Timeline { machine: machine.clone(), request: request.clone() };
            users_voice(node, peer)?;
            let resident = request.resident().clone();
            let viewed_at = *node.views.borrow();
            let captured = if let Some(machine) = machine.as_ref() {
                tokio::time::timeout(
                    std::time::Duration::from_millis(5),
                    crate::timeline::last_page::capture(node, machine, &request),
                )
                .await
                .ok()
                .flatten()
            } else {
                None
            };
            let page =
                crate::timeline::api::checked(node, crate::timeline::api::call(node, machine.clone(), request), || {
                    users_voice(node, peer).and_then(|()| crate::admission::local::admit(node, peer, &admitted))
                })
                .await;
            if let (Ok(page), Some(source)) = (&page, &machine) {
                crate::attachment_files::viewed::note(node, source, &resident, viewed_at, page).await;
            }
            match (&page, machine, captured) {
                (Ok(page), Some(machine), Some(captured)) => {
                    crate::timeline::last_page::keep(node, machine, captured, page.clone());
                }
                (Err(error), Some(machine), _) if error.is_deleted() || error.is_refused() => {
                    crate::timeline::last_page::discard(node, machine, resident);
                }
                _ => {}
            }
            page.map(Reply::Timeline)
        }
        Call::Topics { request } => {
            // The state the topics name is read by the user's interfaces.
            users_voice(node, peer)?;
            request.validate().map_err(Failure::not_run)?;
            Ok(Reply::Topics(node.topics.told(&request, crate::topics::WAITS).await))
        }
        Call::RemoteTopics { machine, request } => {
            users_voice(node, peer)?;
            let acting = crate::around::acting_of(node, &caller::of(node, peer)?);
            crate::remote_topics::wait(node, &acting, machine, request).await.map(Reply::RemoteTopics)
        }
        Call::WatchMemory { .. } => Err(Failure::new("a memory watch is answered as it changes")),
        Call::ArchiveTool { grant, tool, input } => {
            crate::memories::tool(node, grant, tool, input).await.map(|text| Reply::Recalled { text })
        }
        Call::MemoryNote { text } => {
            let caller = caller::of(node, peer)?;
            crate::memories::note(node, &caller, &text).await.map(|text| Reply::Recalled { text })
        }
        Call::Recall { query, project, page, source, folder } => {
            let caller = caller::of(node, peer)?;
            if let Some(folder) = folder {
                return crate::memories::files::lookup(node, &caller, folder, project.as_ref())
                    .await
                    .map(|text| Reply::Recalled { text });
            }
            if source.is_some() {
                return Err(Failure::not_run("memory articles no longer store conversation references"));
            }
            crate::memories::search(node, &caller, &query, project.as_ref(), page.unwrap_or(std::num::NonZeroU32::MIN))
                .await
                .map(|text| Reply::Recalled { text })
        }
        Call::Memory(_) => Err(Failure::not_run("project memory was replaced by history; update the app")),
        Call::Project(call) => {
            let caller = caller::of(node, peer)?;
            if !matches!(call, fastctx_types::ProjectCall::Enter { .. }) {
                named_town(node, &caller, call.town()).await?;
            }
            crate::town::project::call(node, &caller, call).await
        }
        Call::Journal(_) => Err(Failure::not_run(fastctx_types::memory::LEGACY)),
        // Logins and accounts are the user's alone: a resident that could
        // log this computer in, grant a machine or make a token could hand
        // the user's machines to anyone.
        Call::Login { hub, account, password, register, name } => {
            crate::town::voice::may(node, peer, crate::town::voice::Of::Machine(None))?;
            crate::world::login(node, hub, account, password, register, name).await
        }
        Call::LoginWithToken { token, name } => {
            crate::town::voice::may(node, peer, crate::town::voice::Of::Machine(None))?;
            crate::world::login_with_token(node, &token, name).await
        }
        Call::PeekToken { token } => {
            crate::town::voice::may(node, peer, crate::town::voice::Of::Machine(None))?;
            crate::world::peek_token(node, &token).await.map(|peeked| Reply::TokenPeek { peeked })
        }
        Call::OpenAccount { hub, account, password, register, name } => {
            crate::town::voice::may(node, peer, crate::town::voice::Of::Machine(None))?;
            crate::world::open_account(node, hub, account, password, register, name).await
        }
        Call::Account { hub, account, change } => {
            crate::town::voice::may(
                node,
                peer,
                crate::town::voice::Of::Account { hub: hub.as_ref(), account: Some(&account) },
            )?;
            // Logging an account out of this computer is this computer's owner's.
            if matches!(change, fastctx_types::accounts::AccountChange::Logout) {
                crate::town::voice::may(node, peer, crate::town::voice::Of::Machine(None))?;
            }
            let token = if crate::network_changes::takes(&change) {
                crate::network_changes::change(node, hub, account, change).await?
            } else {
                crate::world::change(node, hub.as_ref(), &account, change).await?
            };
            Ok(Reply::Changed { token })
        }
        Call::Accounts => {
            // Its owner reads all of it; a conversation of another account,
            // what is that account's own (`crate::accounts_narrowed`).
            let (caller, narrowed) = match crate::town::voice::may(node, peer, crate::town::voice::Of::Machine(None)) {
                Ok(caller) => (caller, false),
                Err(_) => (
                    crate::town::voice::may(node, peer, crate::town::voice::Of::Account { hub: None, account: None })?,
                    true,
                ),
            };
            // The networks this computer dissolved are read from disk.
            let listing = node.clone();
            let mut reply = fastctx_platform::task::blocking(move || crate::world::accounts(&listing)).await;
            if narrowed {
                crate::accounts_narrowed::narrow(&mut reply, &crate::around::acting_of(node, &caller));
            }
            Ok(Reply::Accounts(reply))
        }
        Call::RenameHere { to } => {
            let acting = crate::town::voice::acting(node, peer, crate::town::voice::Of::Machine(None))?;
            // Its name is one on every network it is in: a conversation
            // renames it only for an account that owns it on each.
            if !matches!(acting, fastctx_types::access::Acting::Here)
                && !crate::town::voice::owns_everywhere(node, &acting)
            {
                return Err(Failure::refused(
                    "this computer is in a network where another account owns it; its owners rename it",
                ));
            }
            crate::network_changes::rename(node, to).await.map(|()| Reply::Done)
        }
        Call::HubProxy { url, change } => {
            crate::town::voice::may(node, peer, crate::town::voice::Of::Machine(None))?;
            if change {
                crate::proxy_setting::set(node, url).await.map(|url| Reply::HubProxy { url })
            } else {
                crate::proxy_setting::kept(&node.world)
                    .map(|url| Reply::HubProxy { url })
                    .map_err(|error| Failure::new(format!("reading the proxy kept: {error}")))
            }
        }
        Call::NetworkUpdates { hub, account, request } => {
            crate::town::voice::may(
                node,
                peer,
                crate::town::voice::Of::Account { hub: Some(&hub), account: Some(&account) },
            )?;
            Box::pin(crate::updates::submission::network(node, hub, account, request)).await.map(Reply::NetworkUpdates)
        }
        Call::MachineLog { hub, account, before, asset_seals } => {
            crate::town::voice::may(
                node,
                peer,
                crate::town::voice::Of::Account { hub: Some(&hub), account: Some(&account) },
            )?;
            // What the asker reads of the page, as the hub gives this
            // machine only what it reads: the records of the hub's assets
            // sealed and opened are not a local tool's of an earlier release.
            let readable = move |mut page: fastctx_types::machine_log::Page| {
                if !asset_seals {
                    page.records
                        .retain(|record| record.action.needs() != fastctx_types::machine_log::Needs::AssetSeals);
                }
                page
            };
            let link = crate::world::hub_link(node, Some(&hub))?;
            let mut before = before;
            // A page left with nothing the asker reads goes on to the next,
            // as long as the next is older: an earlier release takes an
            // empty page for the last, and would never ask past it.
            loop {
                let page = match link.machine_log(&account, before).await {
                    Ok(page) => readable(page),
                    // The hub not reached: the changes as the account's
                    // records here hold them (plan 3-5).
                    Err(error) if !matches!(link.status(), fastctx_net::link::Status::Online { .. }) => {
                        let (asking, link, account) = (node.clone(), link.clone(), account.clone());
                        fastctx_platform::task::spawn_blocking(move || {
                            crate::timeline::copied_changes::page(&asking, &link, &account, before)
                        })
                        .await
                        .ok()
                        .flatten()
                        .map(readable)
                        .ok_or_else(|| Failure::new(error))?
                    }
                    Err(error) => return Err(Failure::new(error)),
                };
                match page.next_before {
                    Some(next) if page.records.is_empty() && before.is_none_or(|before| next < before) => {
                        before = Some(next)
                    }
                    _ => return Ok(Reply::MachineLog(page)),
                }
            }
        }
        Call::ServerCommand { hub, account, name, expires, managed, uses, label, windows, mac } => {
            crate::town::voice::may(
                node,
                peer,
                crate::town::voice::Of::Account { hub: hub.as_ref(), account: Some(&account) },
            )?;
            let code = crate::server_invitation::Code { name, expires, managed, uses, label, windows, mac };
            crate::server_invitation::command(node, hub.as_ref(), &account, code)
                .await
                .map(|command| Reply::ServerInvitation { command })
        }
        Call::HubMove { hub, account, request } => {
            crate::town::voice::may(
                node,
                peer,
                crate::town::voice::Of::Account { hub: hub.as_ref(), account: Some(&account) },
            )?;
            Box::pin(crate::updates::submission::moving(node, hub, account, request)).await.map(Reply::HubMove)
        }
        Call::HubArrived { hub } => {
            crate::town::voice::may(node, peer, crate::town::voice::Of::Machine(None))?;
            Box::pin(crate::updates::submission::arrived(node, hub)).await.map(|()| Reply::Done)
        }
        Call::HandOver => {
            users_voice(node, peer)?;
            crate::handoff::hand_over(node.clone());
            Ok(Reply::Done)
        }
        Call::SeenDissolved => {
            crate::town::voice::may(node, peer, crate::town::voice::Of::Machine(None))?;
            crate::world::seen_dissolved(node).map(|()| Reply::Done)
        }
        Call::UninstallPrepare => {
            crate::town::voice::may(node, peer, crate::town::voice::Of::Machine(None))?;
            Box::pin(crate::updates::submission::prepare_uninstall(node)).await?;
            Ok(Reply::Done)
        }
        Call::Copy { from, to } => {
            let acting = crate::around::acting_of(node, &caller::of(node, peer)?);
            crate::copy::copy(node, &acting, from, to).await.map(Reply::Copied)
        }
        Call::Sentinel { .. } | Call::SentinelSettings { .. } | Call::SentinelKey { .. } | Call::SentinelTry { .. } => {
            Err(Failure::not_run(crate::retired::CLOSED))
        }
        Call::HistorySwitchRead { hub, account } => {
            let (caller, hub, account) = crate::town::voice::account(node, peer, hub, account)?;
            crate::history::switch::read(node, hub.as_ref(), account.as_ref(), matches!(caller, Caller::Resident(_)))
                .map(Reply::HistorySwitch)
        }
        Call::HistorySwitchWrite { hub, account, on } => {
            let (_, hub, account) = crate::town::voice::account(node, peer, hub, account)?;
            crate::history::switch::write(node, hub.as_ref(), account.as_ref(), on).await?;
            Ok(Reply::Done)
        }
        Call::CollabRead { hub, account } => {
            let (caller, hub, account) = crate::town::voice::account(node, peer, hub, account)?;
            match account {
                Some(account) => crate::world::hub_link(node, hub.as_ref())?
                    .collab_for(&account, matches!(caller, Caller::Resident(_)))
                    .map(Reply::CollabRead)
                    .map_err(Failure::new),
                None => {
                    own_settings(hub.as_ref())?;
                    Ok(Reply::CollabRead(fastctx_types::collab::CollabView::new(
                        crate::own_collab::read(&node.world)?,
                        true,
                    )))
                }
            }
        }
        Call::CollabWrite { hub, account, collab } => {
            let (_, hub, account) = crate::town::voice::account(node, peer, hub, account)?;
            match account {
                Some(account) => crate::world::hub_link(node, hub.as_ref())?
                    .collab_write(&account, collab)
                    .await
                    .map(|version| Reply::CollabWritten { version })
                    .map_err(Failure::new),
                None => {
                    own_settings(hub.as_ref())?;
                    crate::own_collab::write(node, collab).map(|version| Reply::CollabWritten { version })
                }
            }
        }
        Call::McpRelay { .. } => Err(Failure::not_run("MCP relay requires a dedicated connection")),
        Call::ProfileSubagents { hub, account, operation } => {
            let (link, account) =
                crate::profile::scope(node, &caller::of(node, peer)?, hub.as_ref(), account.as_ref())?;
            link.profile_subagents(&account, operation)
                .await
                .map(|view| Reply::ProfileSubagents(Box::new(view)))
                .map_err(Failure::new)
        }
        Call::ClaudeContext { session } => {
            if !matches!(peer, Peer::Session { host } if host.agent.as_str() == "claude") {
                users_voice(node, peer)?;
            }
            crate::context::memory::for_session(node, &session).await.map(|bodies| Reply::ClaudeContext { bodies })
        }
        Call::ClaudeSubagents { session } => {
            if !matches!(peer, Peer::Session { host } if host.agent.as_str() == "claude") {
                users_voice(node, peer)?;
            }
            crate::profile::subagents::for_session(node, &session)
                .await
                .map(|configuration| Reply::ClaudeSubagents { configuration })
        }
        Call::Plan { hub, account, operation, of } => {
            crate::plan::call(node, &caller::of(node, peer)?, hub, account, operation, of)
                .await
                .map(|result| Reply::Plan { result })
        }
        Call::PlanRead { hub, account, owner, machine } => {
            users_voice(node, peer)?;
            let (link, account) =
                crate::profile::scope(node, &caller::of(node, peer)?, hub.as_ref(), account.as_ref())?;
            // The copy here first, where it is pulled whole and holds what was
            // last seen of the plan: the hub is asked only otherwise.
            let fresh = {
                let (asking, hub, reader, resident, at) =
                    (node.clone(), link.membership().id.to_string(), account.clone(), owner.clone(), machine.clone());
                fastctx_platform::task::spawn_blocking(move || {
                    crate::timeline::copied_records::fresh_plan(&asking, &resident, at.as_ref(), &hub, &reader)
                })
                .await
                .ok()
                .flatten()
            };
            if let Some(page) = fresh {
                return Ok(Reply::Plan { result: fastctx_types::plan::Result::Page { page } });
            }
            let page = match machine.clone() {
                Some(machine) => {
                    link.plan_read_of(&account, &fastctx_types::Address { machine, resident: owner.clone() }).await
                }
                None => link.plan_read(&account, owner.clone()).await,
            };
            // The hub not reached: the plan as the copy here holds it (plan 3-5).
            let page = match page {
                Err(error) if !matches!(link.status(), fastctx_net::link::Status::Online { .. }) => {
                    let (asking, hub, reader) = (node.clone(), link.membership().id.to_string(), account.clone());
                    match fastctx_platform::task::spawn_blocking(move || {
                        crate::timeline::copied_records::plan(&asking, &owner, machine.as_ref(), &hub, &reader)
                    })
                    .await
                    {
                        Ok(Some(page)) => Ok(page),
                        _ => Err(error),
                    }
                }
                page => page,
            };
            page.map(|page| Reply::Plan { result: fastctx_types::plan::Result::Page { page } }).map_err(Failure::new)
        }
        Call::PlanWrite { hub, account, owner, expected, markdown, machine } => {
            users_voice(node, peer)?;
            let (link, account) =
                crate::profile::scope(node, &caller::of(node, peer)?, hub.as_ref(), account.as_ref())?;
            let whose = machine.map(|machine| fastctx_types::Address { machine, resident: owner.clone() });
            link.plan_write(&account, owner, expected, markdown, fastctx_types::plan::Author::User, whose.as_ref())
                .await
                .map(|result| Reply::Plan { result })
                .map_err(Failure::new)
        }
        Call::Skill { name, folder } => {
            let caller = caller::of(node, peer)?;
            let (skill, location) = crate::skills::read(node, &caller, &name).await?;
            if !folder && fastctx_types::skill_files::requires_folder_editor(&skill).map_err(Failure::new)? {
                return Err(Failure::not_run("update this command to read the complete skill folder"));
            }
            Ok(Reply::Skill { skill, location })
        }
        Call::SkillFiles { hub, account, request } => {
            if request.writes() {
                crate::town::voice::may(
                    node,
                    peer,
                    crate::town::voice::Of::Account { hub: hub.as_ref(), account: account.as_ref() },
                )?;
            }
            let caller = caller::of(node, peer)?;
            let (link, account) = crate::profile::scope(node, &caller, hub.as_ref(), account.as_ref())?;
            crate::skills::trees::asked(node, &link, &account, request)
                .await
                .map(|result| Reply::SkillFiles { result: Box::new(result) })
                .map_err(Failure::new)
        }
        Call::AccountRecords { hub, account, request } => {
            let caller = caller::of(node, peer)?;
            crate::plan::records_allowed(node, &caller, &request)?;
            let (link, account) = crate::profile::scope(node, &caller, hub.as_ref(), account.as_ref())?;
            fastctx_client::memories::records(&link, &account, node.assets.as_ref().map(|a| &a.library), request)
                .await
                .map(|response| Reply::AccountRecords { response })
                .map_err(Failure::new)
        }
        Call::WatchAccountRecords { .. } => Err(Failure::new(fastctx_types::account_records::words::WATCH_CONNECTION)),
        Call::ProfileRead { hub, account } => {
            let (link, account) =
                crate::profile::scope(node, &caller::of(node, peer)?, hub.as_ref(), account.as_ref())?;
            link.profile_read(&account).map(|view| Reply::Profile(Box::new(view))).map_err(Failure::new)
        }
        Call::ProfileWrite { hub, account, profile } => {
            let caller = crate::town::voice::may(
                node,
                peer,
                crate::town::voice::Of::Account { hub: hub.as_ref(), account: account.as_ref() },
            )?;
            let (link, account) = crate::profile::scope(node, &caller, hub.as_ref(), account.as_ref())?;
            let current = link.profile_read(&account).map_err(Failure::new)?;
            if profile.servers != current.profile.servers {
                return Err(Failure::not_run("change MCP servers through fastctx mcp"));
            }
            link.profile_write(&account, profile)
                .await
                .map(|version| Reply::ProfileWritten { version })
                .map_err(Failure::new)
        }
        Call::Mcp { hub, account, mcp } => {
            // The account's servers are changed and read by those that work
            // for it, never by a colleague or a conversation from elsewhere.
            let caller = crate::town::voice::may(
                node,
                peer,
                crate::town::voice::Of::Account { hub: hub.as_ref(), account: account.as_ref() },
            )?;
            let (link, account) = crate::profile::scope(node, &caller, hub.as_ref(), account.as_ref())?;
            crate::mcp::call(node, link, account, mcp, matches!(caller, Caller::Resident(_)))
                .await
                .map(|result| Reply::Mcp { result })
        }
        Call::Features => crate::features::read(&node.world).map(Reply::Features),
        Call::SetFeature { feature, on } => {
            crate::town::voice::may(node, peer, crate::town::voice::Of::Machine(None))?;
            crate::features::set(&node.world, &node.features, feature, on).map(Reply::Features)
        }
        Call::SetLanguage { language } => {
            crate::town::voice::may(node, peer, crate::town::voice::Of::Machine(None))?;
            crate::features::speak(&node.world, &node.features, &language).map(Reply::Features)
        }
        Call::WatchFeatures => Err(Failure::new("a features watch is answered as it goes, not at once")),
        Call::WatchWorld { .. } => Err(Failure::new("a World watch is answered as it goes, not at once")),
        Call::WorldNow { known, reconnect } => {
            users_voice(node, peer)?;
            if reconnect {
                for link in node.links() {
                    if matches!(link.status(), fastctx_net::link::Status::Connecting { .. }) {
                        link.reconnect();
                    }
                }
            }
            // As the interfaces watching it were told it, while nothing has
            // changed since, the presence of what the caller knows worked
            // out for it; otherwise worked out now.
            if let Some(world) = crate::shown::current_known(node, &known) {
                return Ok(Reply::WorldNow(Box::new(world)));
            }
            crate::shown::now_known(node, &known).await.map(|world| Reply::WorldNow(Box::new(world)))
        }
        Call::Reopened { .. } => Err(Failure::new("a way opening is waited for on a connection of its own")),
        Call::Nodes => {
            let caller = caller::of(node, peer)?;
            let acting = crate::around::acting_of(node, &caller);
            let here_too = crate::around::works_here(node, &acting);
            nodes(node, &acting, here_too).await.map(Reply::Nodes)
        }
        Call::Machines { probe: true, .. } => Ok(Reply::Done),
        Call::Machines { resident, login, thread, scratch, .. } => {
            let explicit = resident.is_some() || thread.is_some();
            let resident =
                resident.or_else(|| thread.as_deref().and_then(|thread| node.residents.resident_of_thread(thread)));
            if explicit && resident.is_none() {
                return Ok(Reply::Machines {
                    here: None,
                    others: Vec::new(),
                    groups: Vec::new(),
                    collab: None,
                    scratch: Default::default(),
                    speaks: false,
                    sentinels: false,
                    media: false,
                    asker: None,
                });
            }
            machines(node, resident.as_ref(), login.as_ref(), scratch).await
        }
        Call::WatchTools { .. } => Err(Failure::new("a tools watch is answered as it goes, not at once")),
    }
}

/// Answers once a way from this computer to `machine` opens that was not
/// there when asked (`Call::Reopened`).
async fn reopened(node: &Arc<Node>, machine: crate::reach::Written) -> Result<Reply, Failure> {
    if node.is_here(&machine) {
        return Err(Failure::new(format!("{machine} is this computer; no way to it opens")));
    }
    node.reopened(vec![machine]).await;
    Ok(Reply::Done)
}

/// This computer's own model collaboration belongs to no hub.
pub(crate) fn own_settings(hub: Option<&fastctx_types::HubName>) -> Result<(), Failure> {
    match hub {
        Some(hub) => Err(Failure::not_run(format!(
            "name the account at {hub}; without one, the settings are this computer's own"
        ))),
        None => Ok(()),
    }
}

/// A machine's record of its logins as the local user sees it: this
/// machine's own with what its accounts may see of the pauses on its logins
/// (`risk::pauses_seen_by`), another's as it answered.
fn logins_seen(node: &Node, here: bool, mut logins: fastctx_types::logins::MachineLogins) -> Reply {
    if here {
        crate::risk::pauses_seen_by(node, &fastctx_types::access::Acting::Here, &mut logins);
    }
    Reply::MachineAgentLogins(Box::new(logins))
}

/// Only the user speaks as the user: words from a resident's session, or
/// from a command one of them ran, are not the user's (`world.md`, 身份照实).
pub(crate) fn users_voice(node: &Node, peer: &Peer) -> Result<(), Failure> {
    match caller::of(node, peer)? {
        Caller::User => Ok(()),
        Caller::Resident(address) => Err(Failure::new(format!(
            "{} runs this; only the user speaks as the user. Residents speak to each other with message_colleague",
            address.resident
        ))),
        Caller::Session(agent) => {
            Err(Failure::new(format!("a {agent} session's own shell runs this; only the user speaks as the user")))
        }
    }
}

/// A resident names only the projects of the accounts it works for; any
/// other is answered as one that is not there (`world-network.md`, 一个居民
/// 替谁干活).
pub(crate) async fn named_town(node: &Arc<Node>, caller: &Caller, town: Option<&TownName>) -> Result<(), Failure> {
    let Some(town) = town else { return Ok(()) };
    crate::town::access::ready(node, &crate::around::acting_of(node, caller), town).await
}

/// The town a resident of this machine lives in.
fn town_of(node: &Node, resident: &ResidentId) -> Result<Option<TownName>, Failure> {
    node.residents.active(resident)?;
    crate::town::access::current(node, resident)?;
    node.residents
        .town_of(resident)
        .ok_or_else(|| Failure::not_run(format!("no resident {resident} lives on {}", node.machine())))
}

/// `town_of` for what settles work handed before: a conversation sealed, or
/// whose work stopped, since settles it all the same.
fn settling_town_of(node: &Node, resident: &ResidentId) -> Result<Option<TownName>, Failure> {
    node.residents.settles(resident)?;
    crate::town::access::current(node, resident)?;
    node.residents
        .town_of(resident)
        .ok_or_else(|| Failure::not_run(format!("no resident {resident} lives on {}", node.machine())))
}

/// Fails unless `resident` lives here and was not removed.
fn present(node: &Node, resident: &ResidentId) -> Result<(), Failure> {
    town_of(node, resident).map(drop)
}

/// Runs a script for a resident of this machine and records the action in
/// the resident's records. Other machines are reached with `on` inside the
/// script; a session listed before `on` may still name one, and is told so.
async fn run(
    node: &Arc<Node>,
    resident: ResidentId,
    town: Option<TownName>,
    mut request: RunRequest,
    target: Option<crate::reach::Written>,
    call_id: Option<&str>,
) -> Result<RunReply, Failure> {
    let phase = std::time::Instant::now();
    request.call_id = call_id.map(str::to_owned);
    request.turn = node.residents.now(&resident).and_then(|now| now.turn);
    request.attachments = crate::attachments::requested::for_script(
        node,
        Address { machine: node.machine(), resident: resident.clone() },
        &request.script,
    )
    .await;
    let (goes_to, request) = crate::here::start(node, request).map_err(|why| unnamed(node, &resident, &why))?;
    let machine = goes_to.as_ref().map(|place| place.name.clone()).unwrap_or_else(|| node.machine());
    if let Some(id) = call_id {
        crate::run_facts::begin_for(node, &resident, id, machine, request.turn.clone(), &request.script)
            .await
            .map_err(|error| Failure::not_run(format!("recording tool call facts: {error}")))?;
    }
    fastctx_platform::readings::timing("run.source.prepare").record(phase.elapsed());
    let result = run_started(node, resident.clone(), town, request, goes_to, target, call_id).await;
    // The session is told what became of the script, not of its record.
    if let Err(failure) = &result
        && let Some(id) = call_id
        && let Err(error) = crate::run_facts::failed_for(node, &resident, id, &failure.message).await
    {
        node.log.line(format_args!("recording that {resident}'s call {id} failed: {error}"));
    }
    result
}

async fn run_started(
    node: &Arc<Node>,
    resident: ResidentId,
    town: Option<TownName>,
    request: RunRequest,
    goes_to: Option<fastctx_types::access::Written>,
    target: Option<crate::reach::Written>,
    call_id: Option<&str>,
) -> Result<RunReply, Failure> {
    if let Some(target) = target.filter(|target| !node.is_here(target)) {
        return Err(Failure::not_run(format!(
            "run goes to another machine only through `on`: write `on {target}` in the script to run part of it there"
        )));
    }
    let here = node.machine();
    let script = request.script.clone();
    let turn = request.turn.clone();
    let started_at = jiff::Timestamp::now();
    // A script of one `on` goes where it names (`world-run.md`, 这里).
    let source = goes_to.clone().unwrap_or_else(|| here.clone().into());
    let reply = match (goes_to, request) {
        (Some(goes_to), request) => crate::here::run(node, &resident, town.clone(), request, &goes_to).await?,
        (None, request) => {
            // Named like any machine, this one runs it only for whom may work on it.
            let acting = crate::authorization::resident(node, &resident)?;
            node.judged_afresh(&acting, || node.authorize_here(&acting)).await?;
            let owner = Address { machine: here.clone(), resident: resident.clone() };
            let listening = if from_own_agent() {
                crate::signals::Listening::Remembered
            } else {
                crate::signals::Listening::FromNow
            };
            node.jobs.run(node, owner.into(), town.clone(), request, None, true, None, listening).await?.0
        }
    };
    let phase = std::time::Instant::now();
    let reply = if resident.agent().as_str().starts_with("codex")
        && fastctx_hands::run::batch::oversized(&reply.output.pieces)
    {
        fastctx_platform::task::blocking(move || {
            let mut reply = reply;
            fastctx_hands::run::batch::adapt(&mut reply);
            reply
        })
        .await
    } else {
        reply
    };
    if let Some(id) = call_id {
        let kept = if let Some(facts) = &reply.run {
            crate::run_facts::keep_reply(node, &resident, id, facts).await
        } else {
            // Its script and turn remain known, but missing observations are explicit.
            crate::run_facts::legacy_reply(node, &resident, id, &reply).await
        };
        kept.map_err(|error| Failure::new(format!("recording tool call facts: {error}")))?;
    }
    // The scratch places seen and the action done are committed before the
    // answer, but no confirmation that must outlast a loss of power stands on
    // them: a machine that lost its power loses the last of them, as its log
    // loses its end, and observes the places again at the next call; the
    // answer does not wait for the disk for them.
    let unwaited = !node.earlier.waits_for_disk("call_records");
    {
        let (observing, whose, source, scratch) =
            (node.clone(), resident.clone(), source.clone(), reply.scratch.clone());
        fastctx_platform::task::blocking(move || {
            let observe = || crate::scratch::observed(&observing, &whose, &source, &scratch);
            if unwaited { fastctx_storage::unwaited(observe) } else { observe() }
        })
        .await
        .map_err(|error| Failure::new(format!("recording scratch locations: {error}")))?;
    }
    let mut action = crate::jobs::action(&reply, &script, started_at);
    action.turn = turn;
    let world = node.world.clone();
    blocking("recording the action", move || {
        let record = || crate::residents::record_action(&world, &resident, &action);
        if unwaited { fastctx_storage::unwaited(record) } else { record() }
    })
    .await?;
    node.shown_changed();
    fastctx_platform::readings::timing("run.source.record").record(phase.elapsed());
    Ok(reply)
}

/// Why a script was not run, with the machines it may name.
fn unnamed(node: &Node, resident: &ResidentId, why: &str) -> Failure {
    let acting = match crate::authorization::resident(node, resident) {
        Ok(acting) => acting,
        Err(failure) => return failure,
    };
    let machines = usable(node, &acting);
    let example = machines.first().map(String::as_str).unwrap_or("MACHINE");
    let names = if machines.is_empty() { "none yet".to_string() } else { machines.join(", ") };
    let why = why.trim_end_matches('.');
    Failure::not_run(format!(
        "nothing was run: {why}. Write the script as one `on MACHINE`, as in `on {example} <<'RUN'` ... `RUN`; the machines you can use: {names}"
    ))
}

/// The machines a session working for `acting` may run on: this one when
/// its accounts may work here, and the others its accounts reach.
fn usable(node: &Node, acting: &fastctx_types::access::Acting) -> Vec<String> {
    let here_too = crate::around::works_here(node, acting);
    let (here, others, _) = crate::world::grouped_machines(node, acting, here_too);
    here_too.then(|| here.to_string()).into_iter().chain(others).collect()
}

/// Writes files for a resident of this machine, from a writing tool a
/// session listed before writing became commands of the shell, and records
/// the write in the resident's records. Files elsewhere are written there.
async fn write(
    node: &Arc<Node>,
    resident: ResidentId,
    town: Option<TownName>,
    op: WriteOp,
    target: Option<crate::reach::Written>,
) -> Result<WriteOutcome, Failure> {
    if let Some(target) = target.filter(|target| !node.is_here(target)) {
        return Err(Failure::new(format!(
            "files on {target} are written there: `on {target} edit PATH` or `on {target} write PATH` in the run tool"
        )));
    }
    // Written here only for an account that may work here, as a run is:
    // an agent assisting another account writes nothing on its owner's
    // computer.
    let acting = crate::authorization::resident(node, &resident)?;
    node.judged_afresh(&acting, || node.authorize_here(&acting)).await?;
    let here = node.machine();
    let started_at = jiff::Timestamp::now();
    let turn = node.residents.now(&resident).and_then(|now| now.turn);
    let owner = Address { machine: here.clone(), resident: resident.clone() };
    let caller = Caller::Resident(owner.clone());
    let memory = match crate::town::description::intercept(node, &caller, &op, None, town.as_ref()).await? {
        Some(outcome) => Some(outcome),
        None => match crate::replicas::writing::intercept(node, &caller, &op, None, town.as_ref()).await? {
            Some(outcome) => Some(outcome),
            None => crate::history::local_copy::intercept(node, &caller, &op, None, town.as_ref()).await?,
        },
    };
    let (world, machine, writing, written) = (node.world.clone(), node.names(), town.clone(), op.clone());
    let outcome = match memory {
        Some(outcome) => outcome,
        None => {
            blocking("writing", move || crate::write::write_here(&world, &machine, &owner, writing.as_ref(), written))
                .await?
        }
    };
    crate::memories::files::after_write(node, &outcome);
    let mut action = crate::write::action(&op, &outcome, &here, started_at);
    action.turn = turn;
    let world = node.world.clone();
    blocking("recording the action", move || crate::residents::record_action(&world, &resident, &action)).await?;
    node.shown_changed();
    Ok(outcome)
}

/// This machine's own answer to `fastctx w`: in `town`, or in every town
/// and none.
pub async fn who_here(
    node: &Arc<Node>,
    all: bool,
    town: Option<TownName>,
    since: Option<jiff::Timestamp>,
) -> Result<WhoReply, Failure> {
    let reading = node.clone();
    let (world, machine) = (node.world.clone(), node.machine());
    let place = town.clone();
    let mut reply = blocking("looking around", move || {
        // Those who moved away are listed only for a town, with all: none
        // else walks every resident's places for them (codex-1c5d39f1).
        let former = if all && place.is_some() { reading.residents.former() } else { Vec::new() };
        crate::who::who(&world, &machine, reading.residents.everyone(), former, all, place.as_ref())
    })
    .await?;
    crate::goals::roster::attach(node, &mut reply.residents);
    #[cfg(target_os = "linux")]
    crate::login_transfer::mark_hosts(node, &mut reply.residents);
    let queued = crate::turn_slots::queued(node);
    for resident in &mut reply.residents {
        resident.turn_queued = resident.now.as_ref().is_some_and(|now| now.turn.is_none() && !now.waiting_for_user)
            && resident.removed.is_none()
            && resident.sealed.is_none()
            && resident.stopped.is_none()
            && queued.contains(&resident.about.id);
        resident.benched = resident.about.world_managed()
            && !resident.in_progress()
            && !crate::logins::workbench::drives(node, &resident.about);
        resident.tools = node.watchers.tools(&resident.about.id);
        // What is said to it waits while a subject it works for is paused.
        if resident.sealed.is_none() && resident.stopped.is_none() {
            resident.paused = crate::risk::refusal(node, &resident.about);
        }
        if let Some(now) = &mut resident.now {
            // Persisted occupancy predates a restarted node. Only the desk's
            // current host observations establish who holds it now.
            now.desk = node.desk.held_by(&resident.about.id);
            if !now.desk {
                now.desk_since = None;
            }
        }
    }
    if let Some(since) = since {
        reply.history = Some(crate::since::here(node, since, town).await?);
    }
    Ok(reply)
}

/// How long `fastctx w` waits for a machine its hub tells what is afoot on:
/// for its details (its tools, its last actions) where something is under
/// way there, and for its history or its former residents where they are
/// asked for. Past it, the machine is shown at the grain of turns, as its hub
/// last told, and said so (the user, 2026-11-25: `w` 默认轮粒度、细节 1.5 s 截止).
const DETAILS_WITHIN: std::time::Duration = std::time::Duration::from_millis(1500);

/// What each machine of `reachable` is to `fastctx w`. Where its hub tells
/// what is afoot on it for the account it is asked as (`afoot_of`), that is
/// taken at once, and only a machine with something the hub cannot tell is
/// asked; with `every` (history, or a project's former residents, asked
/// for), every such machine is asked, for what it alone holds. Those are
/// waited for `DETAILS_WITHIN`; one that does not answer by then is shown as
/// its hub told, one that refuses is not. A machine its hub tells nothing of
/// is asked and waited for as before (`WAITED_ON`).
async fn told_or_asked(
    node: &Arc<Node>,
    acting: &fastctx_types::access::Acting,
    reachable: Vec<crate::around::Reachable>,
    all: bool,
    town: Option<&TownName>,
    every: bool,
    call: impl Fn(&MachineName) -> RemoteCall + Clone,
) -> Vec<(fastctx_net::around::Asked, crate::around::Heard)> {
    use crate::around::Heard;
    use fastctx_types::remote::RemoteReply;
    type Key = (String, String, fastctx_types::AccountName);
    let key = |asked: &fastctx_net::around::Asked| -> Key {
        (asked.source.hub.to_string(), asked.source.key.clone(), asked.account.clone())
    };
    let mut quiet = Vec::new();
    let mut detailed = Vec::new();
    let mut untold = Vec::new();
    let mut afoots = std::collections::HashMap::new();
    for machine in reachable {
        match afoot_of(node, acting, &machine, all, town, &mut afoots) {
            Some((_, ask)) if every || ask => detailed.push(machine),
            Some(_) => quiet.push(machine),
            None => untold.push(machine),
        }
    }
    let detailed_by: std::collections::HashMap<Key, crate::around::Reachable> =
        detailed.iter().map(|machine| (key(&asked_of(machine)), machine.clone())).collect();
    let (details, others) = tokio::join!(
        crate::around::ask_known(detailed, call.clone(), DETAILS_WITHIN),
        crate::around::ask_known(untold, call, crate::around::WAITED_ON),
    );
    // What the hubs tell is taken as it stands once the machines asked have
    // answered, judged by the accounts as they are then: what an account
    // was let go of meanwhile is not shown for it.
    let mut afoots = std::collections::HashMap::new();
    let mut heard = Vec::new();
    for machine in quiet {
        let answer = match afoot_of(node, acting, &machine, all, town, &mut afoots) {
            Some((reply, _)) => Heard::Answered(RemoteReply::Who(reply)),
            None => Heard::NoAnswer(
                "what its hub tells of it changed while the others were asked; `fastctx w` again shows it".to_string(),
            ),
        };
        heard.push((asked_of(&machine), answer));
    }
    for (asked, answer) in details {
        match answer {
            // Only one not answered in time is shown as its hub told: one
            // that refused, or could not be asked, is not.
            Heard::Late(reason) => {
                let told = detailed_by
                    .get(&key(&asked))
                    .and_then(|machine| afoot_of(node, acting, machine, all, town, &mut afoots))
                    .map(|(reply, _)| reply);
                match told {
                    Some(reply) => {
                        let said = if every { "its history and details" } else { "its details" };
                        heard.push((asked.clone(), Heard::Answered(RemoteReply::Who(reply))));
                        heard.push((
                            asked,
                            Heard::NoAnswer(format!(
                                "{said} did not come within {} s ({reason}); shown as its hub last told what is afoot there",
                                DETAILS_WITHIN.as_secs_f32()
                            )),
                        ));
                    }
                    None => heard.push((asked, Heard::Late(reason))),
                }
            }
            answer => heard.push((asked, answer)),
        }
    }
    heard.extend(others);
    heard.sort_by(|a, b| a.0.source.written.cmp(&b.0.source.written));
    heard
}

/// The question `machine` is asked as, before it is asked.
fn asked_of(machine: &crate::around::Reachable) -> fastctx_net::around::Asked {
    fastctx_net::around::Asked {
        source: fastctx_types::observation::MachineSource {
            hub: machine.link.membership().id.clone(),
            key: machine.key.to_string(),
            written: machine.written.clone(),
        },
        account: machine.account.clone(),
    }
}

/// What `machine`'s hub last told is afoot on it, as the machine's own
/// answer to `w` would be for the account it is asked as, at the grain of
/// turns (in `town`, where one is asked of; without `all`, of those busy
/// here alone), and whether the machine is still to be asked for what its
/// hub cannot tell: the details of what is under way there; a conversation
/// there that works for none of the accounts `acting` works for here, which
/// the machine alone says whether the account sees (shared with it, or
/// born where it holds); and, to an account that may work there, what runs
/// there for accounts not logged in here. The hub tells what works for the
/// accounts this computer is logged in to there, as they were when it told:
/// what of it stands is judged for the account as the directory is now,
/// the machines a conversation works on included. None where the line to
/// the hub is down, the hub does not pass on what is afoot, keeps its
/// assets sealed, or has not told it whole since the line came up, the
/// machine is offline or not told of since then, or `acting` does not work
/// here for the account, logged in here. `afoots` keeps each hub's telling,
/// read once.
fn afoot_of(
    node: &Node,
    acting: &fastctx_types::access::Acting,
    machine: &crate::around::Reachable,
    all: bool,
    town: Option<&TownName>,
    afoots: &mut std::collections::HashMap<
        fastctx_types::access::HubId,
        std::collections::BTreeMap<MachineName, fastctx_net::link::Elsewhere>,
    >,
) -> Option<(WhoReply, bool)> {
    use fastctx_types::access::Acting;
    let link = &machine.link;
    if !matches!(link.status(), fastctx_net::link::Status::Online { .. }) || !link.afoot_ready() {
        return None;
    }
    let view = link.view();
    if !view.afoot || view.assets_sealed.is_some() {
        return None;
    }
    let account = &machine.account;
    let logins = &view.me()?.logins;
    let serves = node.accounts_on(link, acting);
    if !logins.contains(account) || !serves.contains(account) {
        return None;
    }
    let member = view.machines().find(|member| member.key == machine.key)?;
    if !member.online {
        return None;
    }
    // The accounts `acting` works for here that may look at the machine now,
    // as it is asked for each (`around::reachable_each`): the account asked
    // as among them, still.
    let lookers: Vec<&fastctx_types::AccountName> = serves
        .iter()
        .filter(|whom| {
            logins.contains(*whom)
                && view.admits(&view.me, whom, &member.name, fastctx_types::access::Purpose::Look).is_ok()
        })
        .collect();
    if !lookers.contains(&account) {
        return None;
    }
    let hub = link.membership().id.clone();
    let told = afoots.entry(hub.clone()).or_insert_with(|| link.afoot_now()).get(&member.name)?;
    let works_for = |worked: &fastctx_types::access::HubAccount| worked.hub == hub && worked.account == *account;
    // Whether a conversation there works for `whom`.
    let works = |resident: &fastctx_types::town::ResidentNow, whom: &fastctx_types::AccountName| {
        resident.opened_by.is_none()
            && match &resident.about.acting {
                Acting::Accounts { accounts } => {
                    accounts.iter().any(|worked| worked.hub == hub && worked.account == *whom)
                }
                Acting::Here => member.logins.contains(whom),
            }
    };
    let seen_as = |resident: &fastctx_types::town::ResidentNow| works(resident, account);
    // As the machine lists them: in the town asked of; without `all`, those
    // busy here alone (`who::who`).
    let listed = |resident: &&fastctx_types::town::ResidentNow| {
        town.is_none_or(|town| resident.town.as_ref() == Some(town))
            && (all || (resident.here && resident.now.as_ref().is_none_or(|now| now.activity == Activity::Busy)))
    };
    let mut residents: Vec<_> =
        told.seen.residents.values().filter(listed).filter(|resident| seen_as(resident)).cloned().collect();
    // The machines a conversation works on, as the account may use them
    // (`admission::seen`, `mark_openers`): the hub kept those any login
    // here may.
    for resident in &mut residents {
        resident.about.focus.machines.retain(|focused| {
            focused.machine.hub.as_ref().is_none_or(|named| *named == link.hub_name())
                && view.rights(account, &focused.machine.name).hands
        });
    }
    // One that no account `acting` works for here, and may look at the
    // machine with, works for: whether the account sees it, the machine
    // alone says.
    let unjudged =
        told.seen.residents.values().filter(listed).any(|resident| !lookers.iter().any(|whom| works(resident, whom)));
    // One that may work there sees every job running there (`admission::seen`).
    let hands = view.rights(account, &member.name).hands;
    let jobs: Vec<_> = told
        .seen
        .jobs
        .values()
        .filter(|job| town.is_none_or(|town| job.town.as_ref() == Some(town)))
        .filter(|job| {
            hands
                || match (&job.account, job.owner.resident()) {
                    (Some(worked), _) => works_for(worked),
                    (None, Some(owner)) => {
                        owner.machine == member.name && told.seen.residents.get(&owner.resident).is_some_and(seen_as)
                    }
                    (None, None) => false,
                }
        })
        .cloned()
        .collect();
    let foreign = |other: &fastctx_types::AccountName| !logins.contains(other);
    let others = hands
        && (member.logins.iter().any(foreign)
            || view.directory.shares.iter().any(|share| share.machine == member.name && foreign(&share.account))
            || view.directory.assists.iter().any(|assist| assist.machine == member.name && foreign(&assist.account)));
    let ask = residents.iter().any(fastctx_types::town::ResidentNow::in_progress)
        || !jobs.is_empty()
        || told.busy.is_some_and(|busy| busy > 0)
        || unjudged
        || others;
    let reply = WhoReply {
        machine: member.name.clone(),
        residents,
        jobs,
        history: None,
        // How many are at work there is told to its owner.
        busy: told.busy.filter(|_| member.home.as_ref() == Some(account)),
    };
    Some((reply, ask))
}

/// `fastctx w` in `town`, asking each machine its record names, or across
/// the World, asking every member; the connected ones are asked at once.
async fn who(
    node: &Arc<Node>,
    acting: &fastctx_types::access::Acting,
    works_here: bool,
    all: bool,
    town: Option<TownName>,
    since: Option<jiff::Timestamp>,
) -> Result<WorldWho, Failure> {
    let here = node.machine();
    let scope = match &town {
        Some(name) => {
            crate::town::access::ready(node, acting, name).await?;
            let (world, town) = (node.world.clone(), name.clone());
            let mut record = blocking("reading the town", move || crate::town::read::latest(&world, &town)).await?;
            if let Some(record) = &mut record {
                crate::ledger::query::seen(node, acting, name, record)
                    .map_err(|error| Failure::new(format!("reading the town {name}: {error}")))?;
            }
            WhoScope::Town { town: name.clone(), record: record.map(Box::new) }
        }
        None => WhoScope::World { towns: crate::ledger::query::list_for(node, acting).await? },
    };
    let mut machines = Vec::new();
    // This computer answers only to whom works on it (`around::works_here`):
    // anyone else is not shown it, not even by name (`world-network.md`,
    // 一个居民替谁干活).
    if works_here || crate::around::looks_here(node, acting) {
        machines.push(match who_here(node, all, town.clone(), since).await {
            Ok(reply) => {
                MachineWho::Answered { observation: None, reply: crate::admission::seen::who_here(node, acting, reply) }
            }
            Err(error) => MachineWho::NoAnswer { observation: None, machine: here.clone(), reason: error.message },
        });
    }
    let reachable = crate::around::reachable_each(node, acting, fastctx_types::access::Purpose::Look);
    let every = since.is_some() || town.is_some();
    let heard = told_or_asked(node, acting, reachable, all, town.as_ref(), every, |_| RemoteCall::Who {
        all,
        town: town.clone(),
        since,
    })
    .await;
    machines
        .extend(fastctx_net::around::answers::collect(heard).into_iter().map(|answers| answers.who(since.is_some())));
    let mut reply =
        WorldWho { machine: here, scope, machines, you: None, history: None, others: Vec::new(), involved: Vec::new() };
    reply.join_assignments();
    crate::who::mark_others(node, acting, &mut reply);
    if let Some(since) = since {
        reply.collect_history(since, town.clone());
        crate::since::presence_for_who(node, &mut reply).await?;
    }
    Ok(reply)
}

/// `fastctx nodes`: this machine's link, and each member of the World its
/// scope covers with what it says of itself and where it stands.
/// For a session here: where its shell starts and the other machines it may
/// work on, from the hubs' views as they stand, asking none of them; and
/// where its colleagues live, when it may ask for them.
async fn machines(
    node: &Arc<Node>,
    resident: Option<&ResidentId>,
    login: Option<&fastctx_types::collab::Caller>,
    describe_scratch: bool,
) -> Result<Reply, Failure> {
    // A session that names a conversation this computer does not know is
    // told of no machine, never of those of whom the computer is.
    let acting = match resident {
        Some(resident) => match crate::here::acting(node, resident) {
            Some(acting) => acting,
            None => {
                return Ok(Reply::Machines {
                    here: None,
                    others: Vec::new(),
                    groups: Vec::new(),
                    collab: None,
                    scratch: Default::default(),
                    speaks: false,
                    sentinels: false,
                    media: false,
                    asker: None,
                });
            }
        },
        None => fastctx_types::access::Acting::Here,
    };
    // This computer is one of them only where the accounts may work here.
    let here_too = crate::around::works_here(node, &acting);
    let (here, others, groups) = crate::world::grouped_machines(node, &acting, here_too);
    let here = here_too.then(|| here.to_string());
    let collab = crate::collab::choices(node, resident, login).await?.map(|choices| choices.offered);
    // What is asked of other machines and of the hubs is asked at once, each
    // within its bound: a session's listing of its tools waits for this.
    let scratch = async {
        let Some(id) = resident.filter(|_| describe_scratch) else { return Ok(Default::default()) };
        let paths = crate::scratch::descriptions(
            node,
            id,
            &acting,
            here.iter().cloned().chain(others.iter().cloned()).collect(),
        )
        .await;
        let (writing, recipient, observed) = (node.clone(), id.clone(), paths.clone());
        fastctx_platform::task::spawn_blocking(move || crate::scratch::described(&writing, &recipient, observed))
            .await
            .map_err(|error| Failure::new(error.to_string()))?
            .map_err(crate::record_migration::failure)?;
        Ok::<_, Failure>(paths)
    };
    let scratch = scratch.await?;
    let speaks = resident.is_some_and(|id| crate::voice::speaks(node, id));
    let asker = resident.filter(|_| speaks).and_then(|id| crate::voice::asker_of(node, id)).map(|(asker, _)| asker);
    let media = crate::media::available(node, &acting, resident, login);
    Ok(Reply::Machines { here, others, groups, collab, scratch, speaks, asker, sentinels: false, media })
}

/// `fastctx nodes`: this computer, and hub by hub the machines whoever asks
/// may work on from here, each asked what it is like when it is online, for
/// one of the accounts it works for. A session sees what it can reach and
/// no more: a hub where it works for no account goes unnamed, and so does
/// this computer for whoever does not work on it (`around::works_here`,
/// `world-network.md`, 一个居民替谁干活).
async fn nodes(
    node: &Arc<Node>,
    acting: &fastctx_types::access::Acting,
    works_here: bool,
) -> Result<NodesReply, Failure> {
    let here = node.machine();
    let links: Vec<_> = node
        .links()
        .into_iter()
        .filter(|link| {
            !node.accounts_on(link, acting).is_empty() || matches!(acting, fastctx_types::access::Acting::Here)
        })
        .collect();
    let workbench = crate::logins::workbench::shown(node, &links, acting, works_here);
    // What is here answers: each hub's directory as it last told it, which
    // follows its changes on its own, and what each machine said of itself
    // when it connected (`crate::facts`), asked again in the background where
    // that is from an earlier connection. No hub and no machine is waited on.
    let hubs = links
        .into_iter()
        .map(|link| {
            let view = link.view();
            let logins = node.accounts_on(&link, acting);
            // A hub that cannot be asked now still has its machines, as its
            // view last had them (`Link::last_view`).
            let listed = link.last_view().is_some();
            // Who is online is known from a view taken on the connection
            // running now; one from before is told as not known.
            let online_known = listed && link.view_current();
            let machines = view
                .machines()
                .filter(|machine| listed && !view.is_me(&machine.name))
                .filter_map(|seen| {
                    let account =
                        view.account_for(&logins, &view.me, &seen.name, fastctx_types::access::Purpose::Hands)?;
                    let name = seen.name.clone();
                    let facts = crate::facts::of(node, &link, seen, Some(account));
                    Some(NodeView {
                        written: node.written(&link, &name).to_string(),
                        online: online_known.then_some(seen.online),
                        since: seen.since,
                        // The machine its link goes through is said only when
                        // the asker may work on it too.
                        through: seen.through.clone().filter(|through| {
                            MachineName::try_from(through.clone()).is_ok_and(|through| {
                                (works_here && view.is_me(&through))
                                    || view
                                        .account_for(&logins, &view.me, &through, fastctx_types::access::Purpose::Hands)
                                        .is_some()
                            })
                        }),
                        strain: seen.strain.filter(|_| online_known && seen.online),
                        allows_direct: !seen.direct.is_empty(),
                        path: Some(link.path_to(&name)),
                        facts,
                        owner: seen.home.clone(),
                        group: seen.group.clone(),
                        rights: logins.iter().map(|account| (account.clone(), view.rights(account, &name))).collect(),
                        // The hub told them for every account here: the asker
                        // hears of the logins there only where it may use the
                        // agents there, as the hub would have told it.
                        numbers: seen
                            .numbers
                            .map(|numbers| fastctx_types::numbers::Numbers {
                                logins: numbers.logins.filter(|_| {
                                    view.account_for(&logins, &view.me, &name, fastctx_types::access::Purpose::Agents)
                                        .is_some()
                                }),
                                ..numbers
                            })
                            .filter(|numbers| online_known && !numbers.is_empty()),
                        name,
                    })
                })
                .collect();
            let here = if works_here {
                logins.iter().map(|account| (account.clone(), view.call_rights(&view.me, account, &view.me))).collect()
            } else {
                Vec::new()
            };
            fastctx_types::world::HubNodes {
                hub: link.membership().id.clone(),
                name: view.hub_name.clone(),
                link: link.state(),
                here,
                logins,
                // Whose this computer is, to whom may work on it alone.
                home: view.me().and_then(|me| me.home.clone()).filter(|_| works_here),
                machines,
            }
        })
        .collect();
    let facts = if works_here {
        let telling = node.clone();
        Some(fastctx_platform::task::blocking(move || crate::world::facts(&telling)).await)
    } else {
        None
    };
    Ok(NodesReply { machine: here, facts, hubs, workbench })
}

async fn blocking<T: Send + 'static>(
    what: &str,
    work: impl FnOnce() -> std::io::Result<T> + Send + 'static,
) -> Result<T, Failure> {
    fastctx_platform::task::spawn_blocking(work)
        .await
        .map_err(|error| Failure::new(format!("{what}: {error}")))?
        .map_err(|error| Failure::new(format!("{what}: {error}")))
}

/// Who is on the other end of a connection, as a task answering it says.
/// Who asked for a call here, in kinds few enough to sum what calls cost by.
fn asking(peer: &Peer) -> &'static str {
    match peer {
        Peer::Command { resident: Some(_), .. } => "an agent's command",
        Peer::Command { session: Some(_), .. } => "an agent's shell",
        Peer::Command { .. } => "this machine",
        Peer::Supervisor { .. } => "a job's supervisor",
        Peer::Session { .. } => "an agent's tools",
    }
}

fn calling(peer: &Peer) -> String {
    match peer {
        Peer::Command { resident: Some(address), .. } => format!("a command {} ran", address.resident),
        Peer::Command { .. } => "a command on this machine".to_string(),
        Peer::Supervisor { job } => format!("the supervisor of {job}"),
        Peer::Session { .. } => "an agent session's tools".to_string(),
    }
}

fn parse<T: serde::de::DeserializeOwned>(frame: &[u8]) -> std::io::Result<T> {
    serde_json::from_slice(frame).map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))
}

fn json(value: &impl serde::Serialize) -> Vec<u8> {
    serde_json::to_vec(value).expect("the World's types always serialize")
}
