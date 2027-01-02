//! Goal state is authoritative at its account; the shell keeps only a live subscription.

use crate::port::ipc::Channel;
use crate::{Shell, machine, resident};
use fastctx_client::World;
use fastctx_types::access::HubAccount;
use fastctx_types::goals::{Request, Updated, UserChange, View};
use serde::Serialize;

#[derive(Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Piece {
    Snapshot { view: Box<View> },
    Interrupted { error: String, since: u64, terminal: bool },
}

#[fastctx_gui_command::command]
pub async fn goal_read(
    shell: crate::port::State<'_, Shell>,
    resident_id: String,
    machine_name: Option<String>,
    account: Option<HubAccount>,
) -> Result<View, String> {
    let updated = shell
        .world()
        .goal(resident(resident_id)?, machine(machine_name)?, account, Request::Read)
        .await
        .map_err(|error| error.to_string())?;
    match updated {
        Updated::Goal { view } => Ok(*view),
        Updated::Conflict { .. } | Updated::History { .. } | Updated::Past { .. } => {
            Err(fastctx_types::goals::words::INVALID_READ.into())
        }
    }
}

#[fastctx_gui_command::command]
#[allow(clippy::too_many_arguments)]
pub async fn goal_update(
    shell: crate::port::State<'_, Shell>,
    resident_id: String,
    machine_name: Option<String>,
    account: Option<HubAccount>,
    operation_id: String,
    expected: Option<u64>,
    change: UserChange,
) -> Result<Updated, crate::NotSaid> {
    let refused = |message| crate::NotSaid { message, again: false };
    shell
        .world()
        .goal(
            resident(resident_id).map_err(refused)?,
            machine(machine_name).map_err(refused)?,
            account,
            Request::Change { operation: operation_id, expected, change },
        )
        .await
        .map_err(|error| crate::NotSaid { again: World::unanswered(&error), message: error.to_string() })
}

#[fastctx_gui_command::command]
pub async fn goal_watch(
    shell: crate::port::State<'_, Shell>,
    resident_id: String,
    machine_name: Option<String>,
    account: Option<HubAccount>,
    pieces: Channel<crate::watch_delivery::Push>,
) -> Result<u64, String> {
    let page = shell.page.load(std::sync::atomic::Ordering::Relaxed);
    let world = shell.world();
    let resident = resident(resident_id)?;
    let machine = machine(machine_name)?;
    let id = shell.next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    shell.follow_delivery(
        page,
        id,
        pieces,
        |piece: &Piece| match piece {
            Piece::Snapshot { .. } => Some("goal".into()),
            Piece::Interrupted { .. } => None,
        },
        move |pieces, _| {
            let (world, resident, machine, mut account) =
                (world.clone(), resident.clone(), machine.clone(), account.clone());
            async move {
                let mut again = fastctx_client::Again::default();
                loop {
                    #[cfg(target_os = "android")]
                    if let Err(error) = crate::android::readiness::wait(&world, machine.as_ref()).await {
                        let lost = again.broke(error);
                        if pieces
                            .send(Piece::Interrupted {
                                error: lost.why,
                                since: crate::epoch_ms(lost.since),
                                terminal: false,
                            })
                            .is_err()
                        {
                            return;
                        }
                        again.pause(&world, machine.as_ref()).await;
                        continue;
                    }
                    let error = match world.watch_goal(resident.clone(), machine.clone(), account.clone()).await {
                        Ok((mut watch, first)) => {
                            account = Some(first.account.clone());
                            if pieces.send(Piece::Snapshot { view: Box::new(first) }).is_err() {
                                return;
                            }
                            again.came();
                            loop {
                                match watch.next().await {
                                    Ok(Some(view)) => {
                                        again.came();
                                        if pieces.send(Piece::Snapshot { view: Box::new(view) }).is_err() {
                                            return;
                                        }
                                    }
                                    Ok(None) => {
                                        break fastctx_client::Error::Other(
                                            fastctx_types::goals::words::WATCH_ENDED.into(),
                                        );
                                    }
                                    Err(error) => break error,
                                }
                            }
                        }
                        Err(error) => error,
                    };
                    let terminal = error.is_deleted() || error.is_refused();
                    let lost = again.broke(error.to_string());
                    if pieces
                        .send(Piece::Interrupted { error: lost.why, since: crate::epoch_ms(lost.since), terminal })
                        .is_err()
                        || terminal
                    {
                        return;
                    }
                    again.pause(&world, machine.as_ref()).await;
                }
            }
        },
    )?;
    Ok(id)
}

/// The conversation's earlier goals, oldest first.
#[fastctx_gui_command::command]
pub async fn goal_past(
    shell: crate::port::State<'_, Shell>,
    resident_id: String,
    machine_name: Option<String>,
    account: Option<HubAccount>,
) -> Result<fastctx_types::goals::GoalPast, String> {
    match shell
        .world()
        .goal(resident(resident_id)?, machine(machine_name)?, account, Request::Past)
        .await
        .map_err(|error| error.to_string())?
    {
        Updated::Past { past } => Ok(past),
        _ => Err(fastctx_types::goals::words::INVALID_READ.into()),
    }
}
