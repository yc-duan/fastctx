//! The only path from a mutable replica to a new authoritative revision.

use super::{
    bodies::Text,
    state::{self, Copy, Observed, Pending, Slot},
    sync,
};
use crate::{Node, town::caller::Caller};
use fastctx_types::{
    JobId, TownName, history,
    ipc::Failure,
    replicas::{Document, Head, Scope},
    write::{ChangeKind, FileChange, WriteError, WriteOp, WriteOutcome, WriteResult},
};
use std::{path::Path, sync::Arc};

pub(crate) use super::observations::saw;

/// How many edits of one document wait for its hub at most. Each becomes a
/// revision of its own, so none is folded into another; past this many an
/// edit is refused until the document reaches its hub.
const WAITING_EDITS: usize = 64;

fn failure(error: impl std::fmt::Display) -> Failure {
    Failure::new(error.to_string())
}

async fn locate(node: &Arc<Node>, path: &Path) -> Result<Option<Slot>, Failure> {
    locate_inner(node, path, true).await
}

/// The copy of a new note found as a file at `path`, in a folder of notes
/// kept here, made as a write of it would make it (`super::intake`).
pub(super) async fn adopt(node: &Arc<Node>, path: &Path) -> Result<Option<Slot>, Failure> {
    locate_inner(node, path, false).await
}

/// Whether the resident's own record of what it viewed holds the document
/// as it is now, under one of `paths`: the path it writes to, and the
/// copy's own. A view that came before this copy was known here, as just
/// after a conversation moved or its node started, is among no copy's
/// observations, and a conversation that moved here is read in its own
/// directory while the copy may still be kept where another machine's
/// conversation was; the resident's record has the view all the same, as
/// it has what it viewed of a copy kept only on this machine
/// (`history::local_copy`).
async fn viewed(
    node: &Arc<Node>,
    owner: &fastctx_types::Address,
    paths: &[&Path],
    text: &str,
) -> Result<bool, Failure> {
    use fastctx_types::files::SeenVersion;
    let directory = node.world.owner(&node.names(), owner);
    let paths: Vec<std::path::PathBuf> = paths.iter().map(|path| path.to_path_buf()).collect();
    let shown = fastctx_hands::files::content_hash(text.as_bytes());
    let (log, told) = (node.log.clone(), owner.to_string());
    fastctx_platform::task::blocking(move || -> std::io::Result<bool> {
        let seen = crate::write::load_seen_for(&directory, &paths)?;
        let viewed =
            seen.values().any(|seen| matches!(&seen.version, SeenVersion::Full { sha256 } if *sha256 == shown));
        if !viewed {
            // Told, since the resident is refused for it: which of the two
            // it is says whether it viewed nothing or an earlier text.
            let held: Vec<_> = seen.values().map(|seen| &seen.version).collect();
            log.line(format_args!(
                "{told} has not viewed {paths:?} as it is ({shown}): its record of views holds {held:?}"
            ));
        }
        Ok(viewed)
    })
    .await
    .map_err(failure)
}

async fn locate_inner(node: &Arc<Node>, path: &Path, refresh: bool) -> Result<Option<Slot>, Failure> {
    node.replicas.state.load(&node.world).map_err(failure)?;
    let native = fastctx_platform::local_path(path).map_err(failure)?;
    if !native.is_absolute() {
        return Ok(None);
    }
    let actual = fastctx_hands::files::canonical_path(&native).map_err(failure)?;
    let lexical = node.replicas.state.at(&native);
    let resolved = node.replicas.state.at(&actual);
    if lexical.is_some() && resolved.is_none() {
        return Err(Failure::refused("the document replica was redirected; read its restored copy before editing"));
    }
    if let Some(slot) = resolved.or(lexical) {
        return Ok(Some(slot));
    }
    let parent = native.parent().ok_or_else(|| failure("a history path has no parent"))?;
    let folder = node.replicas.state.folders.lock().get(parent).cloned();
    let Some(folder) = folder else {
        let root = state::path_key(node.world.path());
        let path_key = state::path_key(&native);
        let protected = path_key.strip_prefix(&format!("{root}/")).is_some_and(|relative| {
            let parts: Vec<_> = relative.split('/').collect();
            matches!(
                parts.as_slice(),
                ["conversations", _, "plan.md"] | ["conversations", _, "history", _] | ["towns", _, "history", _]
            )
        });
        let modern: Vec<_> = node.links().into_iter().filter(|link| link.view().shared_records).collect();
        if protected && !modern.is_empty() {
            if refresh {
                for link in modern {
                    super::sync::all(node, &link).await.map_err(failure)?;
                }
                return Box::pin(locate_inner(node, &native, false)).await;
            }
            return Err(Failure::not_run("this record has no writable replica here; use the path the World supplied"));
        }
        return Ok(None);
    };
    if actual.parent().map(state::path_key)
        != Some(state::path_key(&fastctx_hands::files::canonical_path(&folder.path).map_err(failure)?))
    {
        return Err(Failure::refused("the history file was redirected outside its folder"));
    }
    let name = native
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_suffix(".md"))
        .ok_or_else(|| failure("history files use the .md extension"))?;
    history::markdown::check_name(name).map_err(failure)?;
    let link = node.link_of(&folder.account.hub).ok_or_else(|| failure("the history's hub is unavailable"))?;
    let view = link.view();
    let owner = match &folder.scope {
        Scope::Project { town, .. } => {
            view.project(town).ok_or_else(|| failure("the project was removed"))?.owner.clone()
        }
        Scope::Conversation { conversation } => conversation.account.clone(),
    };
    // A new document takes one of the scope's places, offline too: the hub
    // would refuse it on arrival, after the writer was told it was kept.
    let held = node
        .replicas
        .state
        .routes
        .lock()
        .values()
        .filter(|route| {
            route.account == folder.account
                && !route.head.deleted
                && matches!(&route.head.document, Document::History { scope, .. } if *scope == folder.scope)
        })
        .count();
    if held >= history::MAX_DOCUMENTS {
        return Err(Failure::not_run(history::full()));
    }
    let opened = view.account(&owner).ok_or_else(|| failure("the history's owning account is unavailable"))?.opened;
    let head = Head {
        owner,
        opened,
        document: Document::History { scope: folder.scope, name: name.into() },
        version: None,
        retired: false,
        deleted: false,
        history: None,
    };
    Ok(Some(node.replicas.state.insert(Copy {
        epoch: 0,
        account: folder.account,
        head,
        path: native,
        body: Text::default(),
        projected: None,
        observed: Default::default(),
        pending: Vec::new(),
        left: Vec::new(),
    })))
}

fn authorize(node: &Node, caller: &Caller, copy: &Copy) -> Result<(), Failure> {
    sync::permitted(node, copy).map_err(failure)?;
    let link = node.link_of(&copy.account.hub).ok_or_else(|| failure("the replica's hub is unavailable"))?;
    let view = link.view();
    if !view.shared_records {
        return Err(Failure::not_run("update the hub before editing replicated plans or history"));
    }
    let acting = crate::around::acting_of(node, caller);
    let allowed = node.accounts_on(&link, &acting).iter().any(|account| match &copy.head.document {
        Document::History { scope: Scope::Project { town, .. }, .. } => view.in_project(account, town),
        Document::History { scope: Scope::Conversation { conversation }, .. } => fastctx_net::record_ownership::allows(&view.directory, account, std::slice::from_ref(&conversation.account), conversation.shared_on.as_ref()),
        Document::Plan { owner } => node.replicas.state.folders.lock()
            .plan(&copy.account.hub, &copy.head.owner, owner)
            .is_some_and(|folder| matches!(&folder.scope, Scope::Conversation { conversation }
                if fastctx_net::record_ownership::allows(&view.directory, account, std::slice::from_ref(&conversation.account), conversation.shared_on.as_ref()))),
    });
    if allowed { Ok(()) } else { Err(Failure::refused("this conversation cannot edit that record")) }
}

pub(crate) async fn intercept(
    node: &Arc<Node>,
    caller: &Caller,
    operation: &WriteOp,
    job: Option<&JobId>,
    town: Option<&TownName>,
) -> Result<Option<WriteOutcome>, Failure> {
    let paths = fastctx_hands::write::touched_paths(operation).map_err(failure)?;
    // A patch writes the files themselves, as any program may; what it wrote
    // is taken in as each document's next version (`super::intake`).
    if matches!(operation, WriteOp::ApplyPatch(_)) {
        return Ok(None);
    }
    let Some(path) = paths.first() else { return Ok(None) };
    let Some(slot) = locate(node, path).await? else { return Ok(None) };
    if crate::history::emptied::emptied(operation) {
        let standing = Standing::of(node, caller, &slot).await?;
        if let Document::History { scope, name } = standing.document.clone() {
            // Written empty, it is taken out as it stands: a version the
            // writer never read is read first, as before replacing it whole.
            if !standing.read_by(node, caller, path).await? {
                return Ok(Some(Err(crate::history::emptied::UNSEEN.to_string().into())));
            }
            let request = match crate::history::emptied::request(history_scope(scope), name, standing.version) {
                Ok(request) => request,
                Err(told) => return Ok(Some(told)),
            };
            crate::history::api::call(node, caller, request).await?;
            return Ok(Some(crate::history::emptied::told(path, &standing.previous)));
        }
    }
    let author = crate::history::api::author(node, caller).await?;
    let mut copy = slot.lock().await;
    if let Document::History { scope, .. } = &copy.head.document {
        crate::history::offered::check(node, caller)?;
        if crate::history::import::settling(node, scope) {
            return Err(crate::history::import::writing());
        }
    }
    authorize(node, caller, &copy)?;
    // A document deleted for good is written anew; a retired one is brought
    // back in the app.
    if copy.head.retired && !copy.head.deleted {
        return Ok(Some(Err("this document was retired; restore it in the app before editing".to_string().into())));
    }
    // What another program wrote into the file is taken in first, and the
    // edit made on it (`super::intake`).
    super::intake::before_writing(node, &mut copy).await;
    let previous = sync::text(node, &copy, copy.effective()).await.map_err(failure)?;
    let link = node.link_of(&copy.account.hub).ok_or_else(|| failure("the replica's hub is unavailable"))?;
    let offline = !matches!(link.status(), fastctx_net::link::Status::Online { .. }) || !link.view_current();
    let mut base = copy.head.version;
    let mut before = previous.clone();
    if matches!(operation, WriteOp::Write(_))
        && let Caller::Resident(owner) = caller
    {
        match copy.observed.get(&owner.key()) {
            // A history document is shared: replacing one unseen would drop
            // what others wrote in it since.
            None if matches!(copy.head.document, Document::History { .. })
                && !previous.is_empty()
                && !viewed(node, owner, &[path.as_path(), copy.path.as_path()], &previous).await? =>
            {
                return Ok(Some(Err("write replaces this whole history document; view it with fastctx view \
                     before replacing it, or change part of it with edit"
                    .to_string()
                    .into())));
            }
            None => {}
            Some(observed) => {
                let expected = observed
                    .hash
                    .as_ref()
                    .ok_or_else(|| failure("the file changed while it was read; view it again before writing"))?;
                if copy.effective().hash != *expected {
                    base = observed.version;
                    if offline {
                        return Ok(Some(Err(
                            "this local copy changed since it was viewed; read it again before writing offline"
                                .to_string()
                                .into(),
                        )));
                    }
                    before = super::observations::base(node, &link, &copy, observed).await.map_err(failure)?;
                }
            }
        }
    }
    let bytes = fastctx_hands::write::candidate::prepare(operation, Some(before.as_bytes())).map_err(failure)?;
    let text = String::from_utf8(bytes).map_err(|_| failure("plans and history use UTF-8"))?;
    match &copy.head.document {
        Document::Plan { .. } => fastctx_types::plan::validate(&text).map_err(failure)?,
        Document::History { name, .. } => {
            history::markdown::parse(name, &text).map_err(failure)?;
        }
    }
    if text == previous && !matches!(operation, WriteOp::Write(_)) {
        return Ok(Some(Ok(WriteResult {
            note_prefix: 0,
            text: "No change.".into(),
            changes: Vec::new(),
            changed_since_seen: Vec::new(),
        })));
    }
    if copy.pending.len() >= WAITING_EDITS {
        return Ok(Some(Err(format!(
            "{WAITING_EDITS} edits of this document are waiting for its hub; connect before editing it again"
        )
        .into())));
    }
    let id = fastctx_net::sign::random::<32>().map_err(failure)?.iter().map(|byte| format!("{byte:02x}")).collect();
    // The edit lands on a copy of the state, kept only once it is saved.
    let mut next = copy.clone();
    let edit = Pending {
        id,
        base,
        before: sync::keep(node, &next, &before).await.map_err(failure)?,
        text: sync::keep(node, &next, &text).await.map_err(failure)?,
        edit: (!matches!(operation, WriteOp::Write(_))).then(|| operation.clone()),
        author,
        offline,
    };
    let edit_id = edit.id.clone();
    next.pending.push(edit);
    if !offline {
        super::publication::save(node, &mut next, false, None).await.map_err(failure)?;
        *copy = next.clone();
    }
    let submitted =
        if offline { Ok(()) } else { super::submissions::flush(node, &link, &mut next, Some(&edit_id)).await };
    if submitted.is_err() {
        for pending in &mut next.pending {
            pending.offline = true;
        }
    }
    // An edit still waiting reaches the hub later; one the hub refused is gone.
    let waiting = next.pending.iter().any(|pending| pending.id == edit_id);
    if let Err(error) = &submitted
        && waiting
    {
        node.log.line(format_args!("keeping an edit of {} for its hub: {error}", next.path.display()));
    }
    let after = next.effective().clone();
    if (submitted.is_ok() || waiting)
        && let Caller::Resident(owner) = caller
    {
        next.observed.insert(owner.key(), Observed { version: next.head.version, hash: Some(after.hash.clone()) });
    }
    let shown = copy.effective().clone();
    if submitted.is_err() && next.pending.len() < copy.pending.len() {
        // A known refusal must not become pending again if projection fails.
        super::publication::save(node, &mut next, false, None).await.map_err(failure)?;
        *copy = next.clone();
    }
    super::publication::save(node, &mut next, true, Some(&shown)).await.map_err(failure)?;
    *copy = next;
    if waiting {
        super::updates::defer(node, &copy);
    }
    let after = sync::text(node, &copy, &after).await.map_err(failure)?;
    let path = copy.path.clone();
    let document = copy.head.document.clone();
    drop(copy);
    crate::context::invalidations::document(node, link.hub(), &document);
    node.memory_changed();
    let text = if waiting {
        let why = submitted.as_ref().err().map_or("waiting for a connection", String::as_str);
        format!("{} {}: saved locally; synchronization will retry ({why})", operation.tool(), path.display())
    } else {
        format!("{} {}: saved and synchronized", operation.tool(), path.display())
    };
    let result = WriteResult {
        note_prefix: text.len(),
        text,
        changes: vec![FileChange {
            fact: None,
            path: path.clone(),
            kind: if base.is_some() { ChangeKind::Modified } else { ChangeKind::Added },
            before_hash: Some(fastctx_hands::files::content_hash(previous.as_bytes())),
            after_hash: Some(fastctx_hands::files::content_hash(after.as_bytes())),
            encoding: Some("utf-8".into()),
            encoding_selection: None,
        }],
        changed_since_seen: Vec::new(),
    };
    let result = if let Caller::Resident(owner) = caller {
        let (world, names, owner, job, town) =
            (node.world.clone(), node.names(), owner.clone(), job.cloned(), town.cloned());
        fastctx_platform::task::spawn_blocking(move || {
            crate::write::record::record(
                &world,
                &names,
                &owner,
                &path,
                Some(previous.as_bytes()),
                after.as_bytes(),
                job.as_ref(),
                town.as_ref(),
                result,
            )
        })
        .await
        .map_err(failure)?
        .map_err(failure)?
    } else {
        result
    };
    Ok(Some(match submitted {
        Err(error) if !waiting => Err(WriteError { note_prefix: 0, message: error, changes: result.changes }),
        _ => Ok(result),
    }))
}

/// The history scope a replica's scope names.
pub(super) fn history_scope(scope: Scope) -> history::Scope {
    match scope {
        Scope::Project { name: project, .. } => history::Scope::Project { project },
        Scope::Conversation { conversation } => history::Scope::Conversation {
            resident: conversation.address.resident,
            machine: conversation.address.machine,
        },
    }
}

/// A copy as it stands, for taking its document out whole.
struct Standing {
    document: Document,
    /// None for a document already deleted for good.
    version: Option<u64>,
    /// Taken down, and not deleted for good.
    retired: bool,
    previous: String,
    /// Whether the caller's last view of the copy was of it as it stands.
    observed: bool,
    path: std::path::PathBuf,
}

impl Standing {
    async fn of(node: &Arc<Node>, caller: &Caller, slot: &Slot) -> Result<Self, Failure> {
        let copy = slot.lock().await;
        let previous = sync::text(node, &copy, copy.effective()).await.map_err(failure)?;
        let observed = match caller {
            Caller::Resident(owner) => copy
                .observed
                .get(&owner.key())
                .and_then(|observed| observed.hash.as_ref())
                .is_some_and(|hash| *hash == copy.effective().hash),
            _ => false,
        };
        Ok(Self {
            document: copy.head.document.clone(),
            version: copy.head.version.filter(|_| !copy.head.deleted),
            retired: copy.head.retired && !copy.head.deleted,
            previous,
            observed,
            path: copy.path.clone(),
        })
    }

    /// Whether a conversation taking it out read it as it stands; a user
    /// always has.
    async fn read_by(&self, node: &Arc<Node>, caller: &Caller, path: &Path) -> Result<bool, Failure> {
        match caller {
            Caller::Resident(owner) if !self.previous.is_empty() && !self.observed => {
                viewed(node, owner, &[path, self.path.as_path()], &self.previous).await
            }
            _ => Ok(true),
        }
    }
}

/// Deletes for good the history document whose copy is at `path`, as the
/// caller last viewed it; `None` where no copy is there.
pub(crate) async fn delete(
    node: &Arc<Node>,
    caller: &Caller,
    path: &Path,
) -> Result<Option<history::HistoryReply>, Failure> {
    let Some(slot) = locate(node, path).await? else { return Ok(None) };
    authorize(node, caller, &*slot.lock().await)?;
    let standing = Standing::of(node, caller, &slot).await?;
    let Document::History { scope, name } = standing.document.clone() else {
        return Err(Failure::refused("only a history document is deleted this way"));
    };
    // What was taken down is not in the copy to read first: a conversation
    // leaves deleting it to the app.
    if standing.retired && matches!(caller, Caller::Resident(_)) {
        return Err(Failure::refused(crate::history::delete::RETIRED));
    }
    if !standing.read_by(node, caller, path).await? {
        return Err(Failure::refused(crate::history::delete::UNSEEN));
    }
    let expected = standing.version.ok_or_else(|| Failure::new("there is no such history document to delete"))?;
    let request = history::HistoryCall::Delete { scope: history_scope(scope), name, expected };
    crate::history::api::call(node, caller, request).await.map(Some)
}
