//! Only advertise ready folders. A shell can ask for a complete path on
//! this computer or on the organizer's without guessing the user's home.

use super::{Library, Node, paths};
use crate::{memories::source::Source, town::caller::Caller};
use fastctx_types::{
    TownName,
    ipc::Failure,
    memories::{Folder, PERSONAL, Project},
    write::WriteOutcome,
};
use std::{fmt::Write, sync::Arc, time::Duration};

pub(in crate::memories) fn request(node: &Node, library: &Library, project: Option<&Project>) {
    if !paths::enabled(node, library) {
        return;
    }
    library.files.want(PERSONAL);
    if let Some(project) = project {
        library.files.want(project.id.as_str());
    }
}

pub(in crate::memories) fn describe(
    node: &Node,
    library: &Library,
    project: Option<&Project>,
    id: &fastctx_types::ResidentId,
) -> String {
    if !paths::enabled(node, library) {
        return String::new();
    }
    let view = library.link.view();
    let mut text = String::new();
    let mut pending = false;
    let base = paths::base(node, library);
    for (label, key) in std::iter::once(("Personal", PERSONAL)).chain(project.map(|p| ("Project", p.id.as_str()))) {
        if library.files.advertise(key, id) {
            let _ = writeln!(text, "{label} on {}: {}", view.me, base.join(key).display());
        } else {
            pending = true;
        }
    }
    if pending {
        let host = memories_runner(&view, library);
        let _ = writeln!(
            text,
            "Files are syncing. On {host}, use `fastctx memory files` or `fastctx memory search` for current articles."
        );
    }
    text
}

fn memories_runner(view: &fastctx_net::directory::View, library: &Library) -> String {
    fastctx_net::memories::runner(view, &library.account().account, library.settings.runner.worker())
        .filter(|m| m.online)
        .map_or_else(|| view.me.to_string(), |m| m.name.to_string())
}

pub(crate) async fn lookup(
    node: &Arc<Node>,
    caller: &Caller,
    folder: Folder,
    project: Option<&TownName>,
) -> Result<String, Failure> {
    let closed = || Failure::refused("no private memory folder is available for this caller");
    let acting = crate::around::acting_of(node, caller);
    let library = node.memories.for_actor(node, &acting).ok_or_else(closed)?;
    let source = match caller {
        Caller::User => None,
        Caller::Resident(address) => {
            let source = if node.is_me(&address.machine) {
                Source::here(node, &library, &address.resident)
            } else {
                library.link.activity_of(address).and_then(|row| Source::remote(&library, &address.machine, &row))
            };
            Some(source.ok_or_else(closed)?)
        }
        Caller::Session(_) => return Err(closed()),
    };
    let target = match (folder, project) {
        (Folder::Personal, None) => None,
        (Folder::Personal, Some(_)) => return Err(Failure::not_run("choose either --project or --personal")),
        (_, Some(name)) => library.scope(Some(name)).ok_or_else(closed)?,
        (_, None) => source.as_ref().and_then(|s| s.project.clone()),
    };
    let key = target.as_ref().map_or(PERSONAL, |p| p.id.as_str());
    let mut changes = library.files.changes();
    let wait = async {
        loop {
            if !paths::permitted(node, &library, key) || source.as_ref().is_some_and(|s| !s.still_owned(node, &library))
            {
                return Err(closed());
            }
            library.files.want(key);
            if let Some(ready) = library.files.ready(key)
                && library.books.versioned(target.as_ref()).is_none_or(|(version, _)| version == ready.version)
            {
                return Ok(paths::base(node, &library).join(key).to_string_lossy().into_owned());
            }
            changes.changed().await.map_err(|_| closed())?;
        }
    };
    tokio::time::timeout(Duration::from_secs(15), wait).await.unwrap_or_else(|_| {
        Err(Failure::not_run("memory files are still synchronizing; use fastctx memory search or retry"))
    })
}

pub(crate) fn after_write(node: &Node, outcome: &WriteOutcome) {
    let changes = match outcome {
        Ok(v) => &v.changes,
        Err(e) => &e.changes,
    };
    if changes.is_empty() {
        return;
    }
    let root = node.root.join("memory");
    for path in changes.iter().map(|x| &x.path).filter(|p| p.starts_with(&root)) {
        let Some(folder) = path.parent() else { continue };
        for library in node.memories.active() {
            if folder.parent() != Some(paths::base(node, &library).as_path()) {
                continue;
            }
            if let Some(key) =
                folder.file_name().and_then(|s| s.to_str()).filter(|s| fastctx_types::memories::scope_key(s))
            {
                library.files.check(false, Some(key));
            }
        }
    }
}
