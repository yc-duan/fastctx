//! Read and follow a conversation, or speak into it.

use super::*;

/// Available before joining and while no machines can answer.
#[crate::port::command]
pub(crate) fn connection_state(shell: crate::port::State<'_, Shell>) -> connection::State {
    shell.connection.state()
}

/// Everything that broke is tried again now: the page calls this when the
/// window comes to the front or the system says the network is back.
#[crate::port::command]
pub(crate) async fn reconnect(shell: crate::port::State<'_, Shell>, network: Option<bool>) -> Result<(), String> {
    let world = shell.world();
    if network.unwrap_or(false) {
        world.retry_connections().await.map_err(|error| error.to_string())
    } else {
        world.retry_now();
        Ok(())
    }
}

/// The wait before try number `tries` of what the page asks of `machine`,
/// paced as the core paces everything that tries again
/// (`fastctx_client::again::pause`): `done` hears once when it is over,
/// which is early when the page is told to try now or a way to the machine
/// opens. `unwatch` with the id this returns calls it off.
#[fastctx_gui_command::command]
pub(crate) async fn pause(
    shell: crate::port::State<'_, Shell>,
    tries: u32,
    machine_name: Option<String>,
    done: Channel<()>,
) -> Result<u64, String> {
    let page = shell.page.load(Ordering::Relaxed);
    let pause = fastctx_client::again::pause(&shell.world(), tries, machine(machine_name)?.as_ref());
    let id = shell.next.fetch_add(1, Ordering::Relaxed);
    shell.follow(page, id, async move {
        pause.await;
        let _ = done.send(());
    })?;
    Ok(id)
}

/// A conversation opened for a page: the latest part of its timeline
/// (`replica`), or, from a machine of an earlier release, the window of its
/// whole history.
#[derive(Serialize)]
pub(crate) struct Watch {
    id: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    window: Option<transcript::Window>,
    #[serde(skip_serializing_if = "Option::is_none")]
    replica: Option<replica::Part>,
}

#[fastctx_gui_command::command]
pub(crate) async fn conversation_preview(
    shell: crate::port::State<'_, Shell>,
    resident_id: String,
    machine_name: String,
) -> Result<Option<replica::Part>, String> {
    let (Some(machine), resident) = (machine(Some(machine_name))?, resident(resident_id)?) else { return Ok(None) };
    Ok(replica::preview(&shell.world(), machine, resident).await)
}

/// Opens a conversation for a page: its history as its machine keeps it, the
/// latest part first, then what follows down `pieces` until the page lets go.
#[fastctx_gui_command::command]
pub(crate) async fn watch(
    shell: crate::port::State<'_, Shell>,
    resident_id: String,
    machine_name: Option<String>,
    pieces: Channel<watch_delivery::Push>,
) -> Result<Watch, NotWatched> {
    let page = shell.page.load(Ordering::Relaxed);
    let world = shell.world();
    let resident = resident(resident_id)?;
    let machine = machine(machine_name)?;
    #[cfg(not(target_os = "android"))]
    let opened = replica::open(&world, resident.clone(), machine.clone()).await?;
    #[cfg(target_os = "android")]
    let opened = android::replica::open(&world, resident.clone(), machine.clone()).await?;
    if let Some(opened) = opened {
        let id = shell.next.fetch_add(1, Ordering::Relaxed);
        let part = opened.part.clone();
        shell.readers.insert(id, opened.reader.clone());
        shell.watched.open(id, world.clone(), resident.clone(), machine.clone());
        let opened = Arc::new(opened);
        if let Err(error) = shell.follow_delivery(
            page,
            id,
            pieces,
            |piece| match piece {
                Piece::Now { .. } => Some("now".into()),
                Piece::Preparing { .. } => Some("preparing".into()),
                _ => None,
            },
            move |pieces, again| {
                let opened = opened.clone();
                async move {
                    #[cfg(not(target_os = "android"))]
                    replica::follow(&opened, again, &|piece| pieces.send(piece)).await;
                    #[cfg(target_os = "android")]
                    android::replica::follow(&opened, again, &pieces).await;
                }
            },
        ) {
            shell.readers.close(id);
            shell.watched.close(id);
            return Err(error.into());
        }
        return Ok(Watch { id, window: None, replica: Some(part) });
    }
    #[cfg(not(target_os = "android"))]
    let (conversation, history) = match &machine {
        Some(machine) => Conversation::open(&world, resident.clone(), machine.clone()).await,
        None => Conversation::watch(&world, resident.clone(), None).await,
    }?;
    #[cfg(target_os = "android")]
    let (conversation, history) = android::watching::open(&world, resident.clone(), machine.clone(), false).await?;
    let id = shell.next.fetch_add(1, Ordering::Relaxed);
    let (transcript, window) = transcript::Transcript::new(&history)?;
    drop(history);
    let transcript = shell.transcripts.open(id, transcript);
    shell.watched.open(id, world.clone(), resident.clone(), machine.clone());
    let mut initial = Some(conversation);
    if let Err(error) = shell.follow_delivery(
        page,
        id,
        pieces,
        |piece| match piece {
            Piece::Now { .. } => Some("now".into()),
            _ => None,
        },
        move |pieces, _| {
            conversation_watch::stream(
                initial.take(),
                world.clone(),
                resident.clone(),
                machine.clone(),
                transcript.clone(),
                pieces,
            )
        },
    ) {
        shell.transcripts.close(id);
        shell.watched.close(id);
        return Err(error.into());
    }
    Ok(Watch { id, window: Some(window), replica: None })
}

#[crate::port::command]
pub(crate) fn unwatch(shell: crate::port::State<'_, Shell>, id: u64) {
    if let Some(task) = shell.watches.lock().remove(&id) {
        task.abort();
    }
    shell.transcripts.close(id);
    shell.watched.close(id);
    shell.readers.close(id);
    shell.deliveries.close(id);
    shell.composer_inputs.close(id);
}

/// The user's words to a resident, with the files uploaded for them; those
/// other than images go to `files_on` when the user chose a machine.
#[fastctx_gui_command::command]
pub(crate) async fn talk(
    shell: crate::port::State<'_, Shell>,
    resident_id: String,
    machine_name: Option<String>,
    text: String,
    attachments: Option<Vec<fastctx_types::attachments::Attachment>>,
    files_on: Option<String>,
    id: Option<String>,
) -> Result<Spoken, NotSaid> {
    let refused = |message: String| NotSaid { message, again: false };
    let files_on = files_on
        .map(|written| written.parse::<fastctx_types::access::Written>().map_err(|error| error.to_string()))
        .transpose()
        .map_err(refused)?;
    let said = shell
        .world()
        .talk_with_attachments(
            resident(resident_id).map_err(refused)?,
            machine(machine_name).map_err(refused)?,
            text,
            attachments.unwrap_or_default(),
            files_on,
            id,
        )
        .await
        // Words a busy machine did not take go in once it has room, as words
        // no answer came to do.
        .map_err(|error| NotSaid {
            message: error.to_string(),
            again: World::unanswered(&error) || World::busy(&error),
        })?;
    Ok(Spoken { to: said.to, landed: said.landed, delivery: said.delivery })
}

/// Carries a file on this computer to a machine, for words to an agent
/// there or to one about to be asked in; `sent` hears how much has gone.
#[fastctx_gui_command::command]
pub(crate) async fn upload_path(
    shell: crate::port::State<'_, Shell>,
    target: fastctx_types::attachments::UploadTarget,
    machine_name: Option<String>,
    path: String,
    sent: Channel<u64>,
) -> Result<fastctx_types::attachments::Attachment, String> {
    let world = shell.world();
    let machine = machine(machine_name)?;
    #[cfg(target_os = "android")]
    android::readiness::wait(&world, machine.as_ref()).await?;
    uploading::from_path(&world, target, machine, std::path::Path::new(&path), sent).await
}
