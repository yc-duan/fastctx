//! Keep upload bytes at their sending node and register only metadata at home.

use super::*;
use fastctx_types::composer::UploadScope;
use fastctx_types::storage::{Origin, Original};
use fastctx_types::thumbnail::Thumbnail;

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
struct Reservation {
    from: MachineName,
    #[serde(default)]
    acting: Option<Acting>,
    target: UploadTarget,
    operation: String,
    composer: Option<UploadScope>,
    attachment: Attachment,
}

fn put(path: &Path, value: &impl Serialize) -> Result<(), Failure> {
    fastctx_platform::publish(
        path,
        &serde_json::to_vec(value).map_err(failure)?,
        fastctx_platform::Permissions::Private,
    )
    .map_err(failure)
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn reserve(
    node: &Arc<Node>,
    from: &MachineName,
    storage: &MachineName,
    acting: &Acting,
    target: UploadTarget,
    file: UploadFile,
    operation: String,
    composer: Option<UploadScope>,
    original: Option<Box<Original>>,
) -> Result<Attachment, Failure> {
    // Who it is for, its draft and its reservation are read and written on disk.
    let (resident, town) = {
        let (resolving, from, storage, acting, target, file, operation) = (
            node.clone(),
            from.clone(),
            storage.clone(),
            acting.clone(),
            target.clone(),
            file.clone(),
            operation.clone(),
        );
        fastctx_platform::task::blocking(move || {
            resolve(&resolving, &from, &storage, &acting, &target, &file, &operation)
        })
        .await?
    };
    let _place = node.places.using(resident.as_str()).await;
    let (_lock, reservation) = {
        let (reserving, from, storage, acting, whose) =
            (node.clone(), from.clone(), storage.clone(), acting.clone(), resident.clone());
        fastctx_platform::task::blocking(move || {
            reserve_now(&reserving, &from, &storage, &acting, target, file, operation, composer, whose, town, original)
        })
        .await?
    };
    if let Some(scope) = &reservation.composer {
        let mut guard = crate::composer::uploads::begin(node, &resident, from, scope, &reservation.attachment).await?;
        guard.release();
    }
    Ok(reservation.attachment)
}

/// The conversation an upload goes to, and its project: its draft made or
/// found for a new one.
fn resolve(
    node: &Arc<Node>,
    from: &MachineName,
    storage: &MachineName,
    acting: &Acting,
    target: &UploadTarget,
    file: &UploadFile,
    operation: &str,
) -> Result<(ResidentId, Option<TownName>), Failure> {
    let (target, file, operation) = (target.clone(), file.clone(), operation.to_string());
    validate_file(&file)?;
    let actor = destinations::acting(node, &target, acting)?;
    if !file.media_type.starts_with("image/") && !node.is_me(storage) && destinations::assisted(node, &target, &actor)?
    {
        let choices = destinations::places(node, from, &target, &actor, None)?;
        if !choices.machines.iter().any(|machine| machine.name == *storage) {
            return Err(Failure::not_run(
                "upgrade the sender to forward this file directly to the account's own machine",
            ));
        }
    }
    if operation.is_empty() || operation.len() > 256 || matches!(target, UploadTarget::Sent { .. }) {
        return Err(failure("an upload needs one stable operation and a conversation target"));
    }
    let (resident, town) = match &target {
        UploadTarget::Resident { resident } => {
            node.residents.active(resident)?;
            let (_, town) = node.residents.about(resident).ok_or_else(|| crate::forget::gone(node, resident))?;
            (resident.clone(), town)
        }
        UploadTarget::New { agent, town } => {
            if !matches!(agent.as_str(), "codex" | "claude" | crate::antigravity::HOST) {
                return Err(failure("the agent must be codex, claude or antigravity"));
            }

            let digest = format!("{:x}", Sha256::digest(format!("{}\0{operation}", from.key())));
            let resident: ResidentId = format!("{agent}-{}", &digest[..32]).parse().map_err(failure)?;
            // An upload retried after its conversation was deleted makes
            // none again, nor its directory.
            if node.residents.ever_deleted(&resident) {
                return Err(crate::forget::gone(node, &resident));
            }
            let room = node.world.conversation(&resident);
            // A retried upload finds its draft again; only a new one is born here.
            if !fastctx_platform::disk::exists(room.path()).map_err(failure)? {
                crate::record_migration::born(node, &resident);
            }
            fastctx_platform::ensure_private_dir(room.path()).map_err(failure)?;
            let draft = Draft {
                agent: agent.clone(),
                town: town.clone(),
                from: Some(from.clone()),
                acting: Some(acting.clone()),
            };
            match read_json::<Draft>(&room.draft()) {
                Ok(kept) if kept == draft => {}
                Ok(_) => return Err(failure("that upload operation belongs to a different draft")),
                Err(_) if !fastctx_platform::disk::is_there(room.draft()) => write_new(&room.draft(), &draft)?,
                Err(error) => return Err(error),
            }
            (resident, town.clone())
        }
        UploadTarget::Draft { resident, town } => {
            let draft: Draft = read_json(&node.world.conversation(resident).draft())?;
            if draft.town != *town || draft.from.as_ref() != Some(from) || draft.acting.as_ref() != Some(acting) {
                return Err(failure("this upload draft belongs to another device or project"));
            }
            (resident.clone(), town.clone())
        }
        UploadTarget::Sent { .. } => unreachable!(),
    };
    Ok((resident, town))
}

/// Keeps the reservation of an upload to `resident`, held by the lock it
/// returns: the same operation finds the same one again.
#[allow(clippy::too_many_arguments)]
fn reserve_now(
    node: &Arc<Node>,
    from: &MachineName,
    storage: &MachineName,
    acting: &Acting,
    target: UploadTarget,
    file: UploadFile,
    operation: String,
    composer: Option<UploadScope>,
    resident: ResidentId,
    town: Option<TownName>,
    original: Option<Box<Original>>,
) -> Result<(FileLock, Reservation), Failure> {
    if node.residents.ever_deleted(&resident) {
        return Err(crate::forget::gone(node, &resident));
    }
    let id = match &original {
        Some(key) => crate::speech::fixed_id("attachment", &[key.id.as_str(), resident.as_str(), &operation]),
        None => crate::speech::fixed_id("attachment", &[from.as_str(), &operation]),
    };
    let directory = node.world.conversation(&resident).attachments().join(id.as_str());
    fastctx_platform::ensure_private_dir(&directory).map_err(failure)?;
    let lock = FileLock::try_acquire(&directory.join("reservation.lock"))
        .map_err(failure)?
        .ok_or_else(|| Failure::unanswered("this upload is being reserved; retry the same operation"))?;
    let attachment = Attachment {
        original,
        id,
        owner: Address { machine: storage.clone(), resident: resident.clone() },
        conversation: Some(Box::new(Address { machine: node.machine(), resident: resident.clone() })),
        town,
        path: String::new(),
        file,
    };
    let reservation =
        Reservation { from: from.clone(), acting: Some(acting.clone()), target, operation, composer, attachment };
    let path = directory.join("reservation.json");
    if fastctx_platform::disk::is_there(&path) {
        let kept: Reservation = read_json(&path)?;
        if kept != reservation {
            return Err(failure(REUSED));
        }
    } else {
        write_new(&path, &reservation)?;
    }
    super::index::reserve(&node.world.conversation(&resident), &reservation.attachment).map_err(failure)?;
    Ok((lock, reservation))
}

pub(crate) async fn commit(
    node: &Arc<Node>,
    from: &MachineName,
    acting: &Acting,
    attachment: Attachment,
    preview: Option<Thumbnail>,
) -> Result<Uploaded, Failure> {
    let place = Arc::new(node.places.using(attachment.conversation().resident.as_str()).await);
    commit_held(node, from, acting, attachment, preview, place).await
}

async fn commit_held(
    node: &Arc<Node>,
    from: &MachineName,
    acting: &Acting,
    attachment: Attachment,
    preview: Option<Thumbnail>,
    place: Arc<crate::data::places::Using>,
) -> Result<Uploaded, Failure> {
    let home = attachment.conversation();
    if !node.is_me(&home.machine) {
        return Err(failure("the attachment belongs to another conversation machine"));
    }
    let resident = home.resident.clone();
    if node.residents.ever_deleted(&resident) {
        return Err(crate::forget::gone(node, &resident));
    }
    let (working, from, acting) = (node.clone(), from.clone(), acting.clone());
    let (attachment, reservation, _place) = fastctx_platform::task::spawn_blocking(move || {
        let node = working;
        let from = &from;
        let acting = &acting;
        let resident = attachment.conversation().resident.clone();
        let directory = node.world.conversation(&resident).attachments().join(attachment.id.as_str());
        let reservation: Reservation = read_json(&directory.join("reservation.json"))?;
        let expected = &reservation.attachment;
        // Only the authenticated uploader may complete its own reservation.
        if reservation.from != *from
            || reservation.acting.as_ref() != Some(acting)
            || expected.id != attachment.id
            || expected.original != attachment.original
            || expected.owner != attachment.owner
            || expected.conversation != attachment.conversation
            || expected.town != attachment.town
            || expected.file != attachment.file
            || attachment.path.is_empty()
        {
            return Err(failure("the uploaded receipt differs from its reservation"));
        }
        // A remote image comes with its small picture for history, unless it is
        // of a kind the thumbnails cannot read, and history has none of it.
        if let Some(preview) = &preview {
            validate_preview(preview, &attachment)?;
            put(&directory.join("preview.json"), preview)?;
        }
        if attachment.original.is_some() || !node.is_me(&attachment.owner.machine) {
            super::index::put(&node.world.conversation(&resident), &attachment, true).map_err(failure)?;
        }
        Ok::<_, Failure>((attachment, reservation, place))
    })
    .await
    .map_err(failure)??;
    let composer = match &reservation.composer {
        Some(scope) => Some(crate::composer::uploads::complete(node, &resident, scope, &attachment).await),
        None => None,
    };
    Ok(Uploaded { attachment, composer })
}

fn validate_preview(preview: &Thumbnail, attachment: &Attachment) -> Result<(), Failure> {
    use base64::Engine as _;
    let data = base64::engine::general_purpose::STANDARD.decode(&preview.base64).map_err(failure)?;
    if data.len() > 64 * 1024
        || preview.width > 320
        || preview.height > 320
        || !preview
            .content
            .as_ref()
            .is_some_and(|content| content.sha256 == attachment.file.sha256 && content.size == attachment.file.size)
        || !matches!(fastctx_hands::image::sniff(&data), Some((_, w, h)) if w == preview.width && h == preview.height)
    {
        return Err(failure("the history preview is not a small image of this attachment"));
    }
    Ok(())
}

/// Why an upload is refused whose operation another upload of other bytes
/// holds: that one's card is not this one's to mark failed.
const REUSED: &str = "the upload operation was reused for different content";

struct Prepared {
    received: fastctx_types::storage::Received,
    acting: Acting,
    home: Written,
    attachment: Attachment,
    arriving: Option<Arriving>,
    /// Shared, so a failure is said while it is still held.
    _lock: Arc<FileLock>,
    place: Option<Arc<crate::data::places::Using>>,
}

#[allow(clippy::too_many_arguments)]
async fn prepare_sent(
    node: &Arc<Node>,
    from: &MachineName,
    acting: &Acting,
    machine: &Written,
    target: UploadTarget,
    file: UploadFile,
    operation: String,
    composer: Option<UploadScope>,
    original: Option<Box<Original>>,
    reusing: bool,
) -> Result<Prepared, Failure> {
    let attachment = if node.is_here(machine) {
        reserve(node, from, &node.machine(), acting, target, file, operation, composer, original).await?
    } else {
        let origin = original.as_deref().map(|key| Box::new(Origin { sender: from.clone(), original: key.clone() }));
        let call = RemoteCall::ReserveAttachment { target, file: file.clone(), operation, composer, origin };
        match node.call(acting, machine, Purpose::Agents, call).await.map_err(broke)?? {
            RemoteReply::Uploaded(attachment)
                if node.is_me(&attachment.owner.machine)
                    && attachment.original == original
                    && attachment.file == file
                    && attachment.path.is_empty()
                    && node
                        .locate(machine)?
                        .iter()
                        .any(|link| link.view().same(&attachment.conversation().machine, &machine.name)) =>
            {
                attachment
            }
            _ => return Err(failure("the conversation machine returned an invalid reservation")),
        }
    };
    let owner = attachment.conversation();
    let room = node.world.owner(&node.names(), owner);
    // Managed files live outside the conversation. Its place is acquired
    // at reservation and commit only, never while waiting for file data.
    let place = if attachment.original.is_none() {
        Some(Arc::new(node.places.using(room.path().file_name().expect("room").to_str().expect("room name")).await))
    } else {
        None
    };
    let (working, acting, home) = (node.clone(), acting.clone(), machine.clone());
    fastctx_platform::task::spawn_blocking(move || {
        let node = &working;
        let directory = match &attachment.original {
            Some(key) => originals::directory(node, key),
            None => room.attachments().join(attachment.id.as_str()),
        };
        fastctx_platform::ensure_private_dir(&directory).map_err(failure)?;
        let lock = FileLock::try_acquire(&directory.join("upload.lock"))
            .map_err(failure)?
            .ok_or_else(|| Failure::unanswered("this upload is still arriving; retry the same operation"))?;
        let receipt = directory.join("receipt.json");
        let (attachment, arriving) = if reusing {
            let key = attachment.original.as_deref().ok_or_else(|| failure("no file selected"))?;
            let kept = originals::local(node, key, &attachment.file)?;
            verified_original(node, &kept, &Default::default())?;
            (Attachment { path: kept.path, ..attachment }, None)
        } else if fastctx_platform::disk::is_there(&receipt) {
            let kept: Attachment = read_json(&receipt)?;
            if kept.owner != attachment.owner
                || kept.original != attachment.original
                || kept.conversation != attachment.conversation
                || kept.file != attachment.file
            {
                return Err(failure("the stored original differs from the reservation"));
            }
            verified_original(node, &kept, &Default::default())?;
            if kept.original.is_none() {
                super::index::put(&room, &kept, false).map_err(failure)?;
            }
            (kept, None)
        } else {
            let mut arriving = arriving_in(&directory, attachment, true)?;
            arriving.keep = true;
            (arriving.attachment.clone(), Some(arriving))
        };
        Ok(Prepared { received: Default::default(), acting, home, attachment, arriving, _lock: Arc::new(lock), place })
    })
    .await
    .map_err(failure)?
}

/// Finishes an upload whose bytes all arrived (`finish_sent`); one that
/// fails then — its digest, room, flush, rename or commit — is said failed
/// while this try still holds the upload's lock, as one cut short is.
async fn complete_sent(
    node: &Arc<Node>,
    from: &MachineName,
    prepared: Prepared,
    scope: Option<&UploadScope>,
) -> Result<Uploaded, Failure> {
    let held = prepared._lock.clone();
    let (home, attachment) = (prepared.home.clone(), prepared.attachment.clone());
    let finished = finish_sent(node, from, prepared).await;
    // Kept, but the shared draft not told it: its card is failed too.
    let error = match &finished {
        Err(error) => Some(error.clone()),
        Ok(Uploaded { composer: Some(Err(error)), .. }) => Some(error.clone()),
        Ok(_) => None,
    };
    if let Some(error) = error {
        failed_here(node, &home, &attachment, scope, &error).await;
    }
    drop(held);
    finished
}

async fn finish_sent(node: &Arc<Node>, from: &MachineName, prepared: Prepared) -> Result<Uploaded, Failure> {
    let (attachment, prepared) = fastctx_platform::task::spawn_blocking(move || {
        let mut prepared = prepared;
        let attachment = match prepared.arriving.take() {
            Some(arriving) => arriving.finish()?,
            None => prepared.attachment.clone(),
        };
        Ok::<_, Failure>((attachment, prepared))
    })
    .await
    .map_err(failure)??;
    let added = originals::register(node, &attachment, prepared.received).await?;
    let home = &prepared.home;
    // A picture of a kind the thumbnails cannot read still goes, without one.
    let preview = if attachment.is_image() && !node.is_here(home) {
        match crate::thumbnail::history(node, attachment.clone()).await {
            Ok(preview) => Some(preview),
            Err(error) => {
                node.log.line(format_args!("no small picture of an attachment kept elsewhere: {error}"));
                None
            }
        }
    } else {
        None
    };
    let result = commit_receipt(node, from, &prepared, attachment.clone(), preview).await;
    // If deletion won the race with registration, the home may already
    // have drained its releases. Undo only the use made by this attempt,
    // never an earlier delivery that a fork could have inherited.
    if added
        && result.as_ref().is_err_and(|why| why.code == Some(fastctx_types::ipc::FailureCode::Deleted))
        && let Err(why) = super::releases::cancelled(node, &attachment).await
    {
        node.log.line(format_args!("recording an interrupted upload release: {why}"));
    }
    result
}

async fn commit_receipt(
    node: &Arc<Node>,
    from: &MachineName,
    prepared: &Prepared,
    attachment: Attachment,
    preview: Option<Thumbnail>,
) -> Result<Uploaded, Failure> {
    let home = &prepared.home;
    if node.is_here(home) {
        return match prepared.place.clone() {
            Some(place) => commit_held(node, from, &prepared.acting, attachment, preview, place).await,
            None => commit(node, from, &prepared.acting, attachment, preview).await,
        };
    }
    let sender = attachment.original.as_ref().map(|_| from.clone());
    let call = RemoteCall::CommitAttachment { attachment: attachment.clone(), preview, sender };
    match node.call(&prepared.acting, home, Purpose::Agents, call).await.map_err(broke)?? {
        RemoteReply::Uploaded(attachment) => Ok(Uploaded { attachment, composer: None }),
        RemoteReply::ComposerUploaded(result) => {
            Ok(Uploaded { attachment: result.attachment, composer: Some(result.updated) })
        }
        _ => Err(failure("the conversation machine did not confirm its attachment")),
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn upload(
    node: &Arc<Node>,
    acting: &Acting,
    machine: Written,
    target: UploadTarget,
    operation: String,
    file: UploadFile,
    composer: Option<UploadScope>,
    mut source: FrameReader,
    original: Option<Box<Original>>,
) -> Result<Uploaded, Failure> {
    let from = node.machine();
    if node.is_here(&machine) {
        check_project(node, acting, &target, &file).await?;
    }
    let (scope, resident) = (composer.clone(), resident_of(&target));
    let mut prepared =
        match prepare_sent(node, &from, acting, &machine, target, file.clone(), operation, composer, original, false)
            .await
        {
            Ok(prepared) => prepared,
            Err(error) => return Err(prepare_failed(node, &machine, resident.as_ref(), scope.as_ref(), error).await),
        };
    if prepared.arriving.is_none() {
        return complete_sent(node, &from, prepared, scope.as_ref()).await;
    }
    let transferred = async {
        let arriving = prepared.arriving.as_mut().expect("unfinished");
        let mut skipped = Skipping(arriving.received);
        let mut sent = 0u64;
        loop {
            let piece = next_piece(&mut source)
                .await?
                .ok_or_else(|| broke("the uploader disconnected before ending the file"))?;
            if piece.is_empty() {
                break;
            }
            sent = sent.checked_add(piece.len() as u64).ok_or_else(|| failure("upload length overflow"))?;
            if sent > file.size {
                return Err(failure("the source exceeded its declared length"));
            }
            arriving.write(skipped.past(&piece))?;
        }
        if sent != file.size {
            return Err(broke("the source ended before its declared length"));
        }
        Ok(())
    }
    .await;
    if let Err(error) = transferred {
        // Said while this try still holds the upload's lock: a later try
        // takes the lock only after, and finds it failed, never its own
        // arrival marked failed by this one.
        failed_here(node, &prepared.home, &prepared.attachment, scope.as_ref(), &error).await;
        return Err(error);
    }
    complete_sent(node, &from, prepared, scope.as_ref()).await
}

/// What a failure to make ready the arrival of an upload into a draft kept
/// here leaves of its card there: failed, unless another try of it is
/// arriving now (that try says how it ends).
async fn prepare_failed(
    node: &Arc<Node>,
    machine: &Written,
    resident: Option<&ResidentId>,
    scope: Option<&UploadScope>,
    error: Failure,
) -> Failure {
    if let (Some(scope), Some(resident)) = (scope, resident)
        && node.is_here(machine)
        && !error.is_unanswered()
        && error.message != REUSED
        && let Err(failure) = crate::composer::uploads::failed(node, resident, scope, &error.message).await
    {
        node.log.line(format_args!("recording a sent attachment's failure: {failure}"));
    }
    error
}

/// The conversation an upload goes to, where it is one already.
fn resident_of(target: &UploadTarget) -> Option<ResidentId> {
    match target {
        UploadTarget::Resident { resident } => Some(resident.clone()),
        _ => None,
    }
}

/// An upload into a draft kept on this machine that did not complete
/// leaves its card failed, not arriving, on every device showing the draft:
/// the device that sent it may be gone and never try again. Asked again
/// under the same operation, it arrives from what is already here. A draft
/// kept on another machine hears of it only when its upload is tried again.
pub(super) async fn failed_here(
    node: &Arc<Node>,
    home: &Written,
    attachment: &Attachment,
    scope: Option<&UploadScope>,
    error: &Failure,
) {
    let Some(scope) = scope else { return };
    if !node.is_here(home) {
        return;
    }
    let resident = attachment.conversation().resident.clone();
    if let Err(failure) = crate::composer::uploads::failed(node, &resident, scope, &error.message).await {
        node.log.line(format_args!("recording a sent attachment's failure: {failure}"));
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn receive(
    node: &Arc<Node>,
    from: &MachineName,
    acting: &Acting,
    machine: Written,
    target: UploadTarget,
    operation: String,
    file: UploadFile,
    composer: Option<UploadScope>,
    resumes: bool,
    mut stream: Stream,
    original: Option<Box<Original>>,
) -> Result<Uploaded, Failure> {
    if original.is_none() && !node.is_here(&machine) {
        return Err(failure("a device uploads to the conversation's machine"));
    }
    let (scope, resident) = (composer.clone(), resident_of(&target));
    let mut prepared =
        match prepare_sent(node, from, acting, &machine, target, file.clone(), operation, composer, original, false)
            .await
        {
            Ok(prepared) => prepared,
            Err(error) => return Err(prepare_failed(node, &machine, resident.as_ref(), scope.as_ref(), error).await),
        };
    prepared.received = if stream.direct() {
        fastctx_types::storage::Received::Direct
    } else {
        fastctx_types::storage::Received::Relay
    };
    if prepared.arriving.is_none() {
        return complete_sent(node, from, prepared, scope.as_ref()).await;
    }
    let transferred = async {
        let mut arriving = prepared.arriving.take().expect("unfinished");
        if resumes {
            stream.say(&UploadStart { from: arriving.received }).await.map_err(broke)?;
        }
        let skip = Skipping(if resumes { 0 } else { arriving.received });
        let wanted = if resumes { file.size - arriving.received } else { file.size };
        let ((back, _), taken) = stream
            .take_writing(wanted, (arriving, skip), |(arriving, skip), bytes| {
                arriving.write(skip.past(bytes)).map_err(|e| e.message)
            })
            .await
            .map_err(broke)?;
        arriving = back;
        taken.map_err(broke)?;
        let end: String = stream.hear_step("uploaded").await.map_err(broke)?;
        if end != "uploaded" {
            return Err(failure("the uploader did not end the file"));
        }
        Ok(arriving)
    }
    .await;
    match transferred {
        Ok(arriving) => prepared.arriving = Some(arriving),
        Err(error) => {
            // Said while this try still holds the upload's lock (`upload`).
            failed_here(node, &prepared.home, &prepared.attachment, scope.as_ref(), &error).await;
            return Err(error);
        }
    }
    let uploaded = complete_sent(node, from, prepared, scope.as_ref()).await?;
    stream.done().await.map_err(broke)?;
    Ok(uploaded)
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn reuse(
    node: &Arc<Node>,
    from: &MachineName,
    acting: &Acting,
    machine: &Written,
    target: UploadTarget,
    file: fastctx_types::storage::File,
    operation: String,
    composer: Option<UploadScope>,
) -> Result<Uploaded, Failure> {
    if node.is_here(machine) {
        check_project(node, acting, &target, &file.file).await?;
    }
    let scope = composer.clone();
    let prepared = prepare_sent(
        node,
        from,
        acting,
        machine,
        target,
        file.file,
        operation,
        composer,
        Some(Box::new(file.original)),
        true,
    )
    .await?;
    complete_sent(node, from, prepared, scope.as_ref()).await
}
