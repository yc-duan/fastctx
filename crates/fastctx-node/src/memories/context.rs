//! A stable introduction on the foreground path. Detailed retrieval is
//! explicit and isolated to the requested account and project.

use super::{Library, Node, evidence, listing, source::Source};
use crate::{context::Change, town::caller::Caller};
use fastctx_types::{
    ResidentId, TownName,
    access::Acting,
    ipc::Failure,
    memories::{
        Book,
        dialogue::{Suggestion, Update},
    },
};
use jiff::Timestamp;
use std::{io, sync::Arc};

const NAME: &str = "memory";

fn allowed(node: &Node, id: &ResidentId, library: &Library) -> bool {
    if let Some(record) = node.residents.on_record(id) {
        return record.removed.is_none()
            && record.sealed.is_none()
            && record.stopped.is_none()
            && library.owns(&library.link.view().me, &record.about)
            && crate::logins::workbench::drives(node, &record.about);
    }
    crate::here::born_in(node, id).is_some_and(|(owner, agent, home)| {
        library.permits(&library.link.view().me, &owner)
            && crate::logins::workbench::is_open(node, &owner, &agent, home.as_deref())
    })
}

pub(crate) fn automatic(node: &Node, id: &ResidentId, acting: &Acting) -> bool {
    node.memories.for_actor(node, acting).is_some_and(|l| allowed(node, id, &l))
}

/// Start the directory read alongside the other context sources. A
/// refresh of an existing conversation can otherwise publish an empty
/// inventory before the first page of its new version arrives.
pub(crate) fn prepare(
    node: &Arc<Node>,
    id: &ResidentId,
    town: Option<&TownName>,
    acting: &Acting,
) -> impl Future<Output = ()> + Send + 'static {
    let waiting = node.memories.for_actor(node, acting).and_then(|library| {
        if !allowed(node, id, &library) {
            return None;
        }
        let scope = library.scope(town)?;
        super::files::request(node, &library, scope.as_ref());
        super::cache::Books::prepare(&library, scope)
    });
    // Only the unused part of this interval may delay a cold turn. A
    // slow read can still finish for the next context update. This
    // never waits for an organizer or sends it a message.
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(2);
    async move {
        if let Some(mut done) = waiting {
            let at = std::time::Instant::now();
            if tokio::time::timeout_at(deadline, done.changed()).await.is_err() {
                fastctx_platform::readings::counter("memories.directory.late").add(1);
            }
            fastctx_platform::readings::timing("memories.directory.wait").record(at.elapsed());
        }
    }
}

fn introduction(machine: &fastctx_types::MachineName, private: bool, files: bool) -> String {
    let read = if files {
        "Search the folders below with `rg` or scripts and read matches with `fastctx view`. You can edit the files directly. Fastctx syncs your changes automatically.".to_string()
    } else {
        format!("On {machine}, use `fastctx memory search` with keywords or a quoted article ID.")
    };
    let intake = if private {
        "This private chat can read the archive and is excluded from memory intake.".to_string()
    } else {
        format!(
            "After meaningful progress, prefer sending the result, its rationale, or a correction to the memory agent with `fastctx memory note '…'` on {machine}. It will integrate what’s useful."
        )
    };
    format!(
        "This archive holds the user’s preferences, project decisions, and lessons from earlier conversations. A background memory agent keeps the Markdown articles up to date. {read} {intake}\n"
    )
}

pub(crate) fn directory_text(node: &Node, id: &ResidentId, town: Option<&TownName>, acting: &Acting) -> String {
    node.memories
        .for_actor(node, acting)
        .and_then(|library| {
            if !allowed(node, id, &library) {
                return None;
            }
            let scope = library.scope(town)?;
            let private =
                node.residents.about(id).map_or_else(|| crate::here::private_birth(node, id), |(a, _)| a.private_chat);
            super::files::request(node, &library, scope.as_ref());
            let folders = super::files::describe(node, &library, scope.as_ref(), id);
            let mut text = introduction(&library.link.view().me, private, folders.contains(" on "));
            text.push_str(&folders);
            listing::append(&mut text, &library, scope.as_ref());
            Some(text)
        })
        .unwrap_or_default()
}

pub(crate) fn project(node: &Node, id: &ResidentId, town: Option<&TownName>, acting: &Acting) -> io::Result<()> {
    let text = directory_text(node, id, town, acting);
    if text.is_empty() && !node.context_bodies.has_text(id, NAME) {
        return Ok(());
    }
    let version = if text.is_empty() { String::new() } else { crate::profile::session::hash(&text) };
    crate::context::set_account(
        node,
        id,
        NAME,
        &text,
        Change { by: None, version: &version, fact: "This private directory replaces the previous one.", full: true },
    )
}

fn closed() -> Failure {
    Failure::refused("personal memory is off or unavailable for this conversation")
}

pub(super) fn own(node: &Node, caller: &Caller) -> Result<(Arc<Library>, Source), Failure> {
    let Caller::Resident(address) = caller else {
        return Err(Failure::not_run("use this from a workbench conversation"));
    };
    if !node.is_me(&address.machine) {
        return Err(Failure::not_run(format!("run this on {}", address.machine)));
    }
    let (about, _) = node.residents.about(&address.resident).ok_or_else(closed)?;
    let library = node.memories.for_actor(node, &about.acting).ok_or_else(closed)?;
    let source = Source::here(node, &library, &address.resident).ok_or_else(closed)?;
    Ok((library, source))
}

async fn topics(library: &Library, expected: &Arc<Book>, mut selected: Book) -> Result<Book, String> {
    let (version, known) =
        library.books.versioned(selected.project.as_ref()).ok_or("memory directory is not current")?;
    if !Arc::ptr_eq(expected, &known) {
        return Err("the archive changed while searching; repeat the search".into());
    }
    library.articles.fill(library, version, &mut selected).await?;
    Ok(selected)
}

pub(crate) async fn search(
    node: &Arc<Node>,
    caller: &Caller,
    query: &str,
    project: Option<&TownName>,
    page: std::num::NonZeroU32,
) -> Result<String, Failure> {
    let (library, source) = own(node, caller)?;
    let scope =
        if let Some(name) = project { library.scope(Some(name)).ok_or_else(closed)? } else { source.project.clone() };
    super::files::request(node, &library, scope.as_ref());
    let short_output = node
        .residents
        .about(&source.address.resident)
        .is_some_and(|(about, _)| about.host.agent.as_str() == "antigravity");
    library.books.warm(&library, scope.clone()).await.map_err(Failure::new)?;
    let first = library.books.held(scope.as_ref()).ok_or_else(closed)?;
    let second = if project.is_none() && scope.is_some() {
        library.books.warm(&library, None).await.map_err(Failure::new)?;
        Some(library.books.held(None).ok_or_else(closed)?)
    } else {
        None
    };
    let result = fastctx_client::memories::lookup(&first, second.as_deref(), query, page, short_output, |book| {
        let expected = if book.project.is_none() { second.as_ref().unwrap_or(&first) } else { &first };
        topics(&library, expected, book)
    })
    .await
    .map_err(Failure::new)?;
    if !source.current(node, &library) || (project.is_some() && library.scope(project) != Some(scope.clone())) {
        return Err(closed());
    }
    if library.books.held(scope.as_ref()).is_none_or(|book| !Arc::ptr_eq(&first, &book))
        || second.is_some_and(|prior| library.books.held(None).is_none_or(|book| !Arc::ptr_eq(&prior, &book)))
    {
        return Err(Failure::not_run("the archive changed while searching; repeat the search"));
    }
    Ok(result)
}

pub(crate) async fn note(node: &Arc<Node>, caller: &Caller, text: &str) -> Result<String, Failure> {
    let text = text.trim();
    if text.is_empty() || text.len() > 2000 || evidence::private(text) || evidence::opted_out(text) {
        return Err(Failure::not_run("leave one non-sensitive fact, at most 2000 UTF-8 bytes"));
    }
    let (library, source) = own(node, caller)?;
    if source.private_chat {
        return Err(Failure::not_run("private chats do not submit findings to memory"));
    }
    let Some(turn) = source.running.clone() else {
        return Err(Failure::not_run("only a working conversation can leave an agent note"));
    };
    let item = Suggestion {
        id: Suggestion::id_for(&source.address, &turn, text),
        address: source.address.clone(),
        turn,
        text: text.to_owned(),
        at: Timestamp::now(),
    };
    if !source.current(node, &library) {
        return Err(closed());
    }
    let update = Update::Suggest { settings: library.revision, item };
    super::mail::suggest(&library, source.key(), update).await.map_err(Failure::new)?;
    Ok("Delivered to the memory agent for consideration.".into())
}
