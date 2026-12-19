//! A stable introduction on the foreground path. Detailed retrieval is
//! explicit and isolated to the requested account and project.

use super::{Library, Node, evidence, listing, source::Source};
use crate::{context::Change, town::caller::Caller};
use fastctx_net::memories;
use fastctx_types::{
    ResidentId, TownName,
    access::Acting,
    ipc::Failure,
    memories::{Book, Category, Entry, Evidence, Origin},
    residents::Origin as Birth,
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
    crate::here::birth_origin(node, id) == Some(Birth::User)
        && crate::here::born_in(node, id).is_some_and(|(acting, agent, home)| {
            library.permits(&library.link.view().me, &acting)
                && crate::logins::workbench::is_open(node, &acting, &agent, home.as_deref())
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
        super::cache::Books::prepare(&library, library.scope(town)?)
    });
    // Only the unused part of this interval may delay a cold turn. A
    // slow read can still finish for the next context update. This
    // never waits for an organizer or sends it a message.
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_millis(75);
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

fn introduction(machine: &fastctx_types::MachineName) -> String {
    format!(
        "Fastctx maintains this private archive automatically. The directory lists topics. When prior context matters, search on {machine} with `fastctx memory search`. Use words, a group like '@SECTION', or a quoted ID ('#p42' personal, '#t42' project). Add --page 2 for the next page, --source 2 with an ID for the messages around citation 2, or --project NAME for another accessible project. Verify important details at the source. Current corrections take priority. Use `fastctx memory note 'one fact'` for missing, non-sensitive findings or corrections.\n"
    )
}

pub(crate) fn project(node: &Node, id: &ResidentId, town: Option<&TownName>, acting: &Acting) -> io::Result<()> {
    let text = node
        .memories
        .for_actor(node, acting)
        .and_then(|library| {
            if !allowed(node, id, &library) {
                return None;
            }
            let scope = library.scope(town)?;
            let mut text = introduction(&library.link.view().me);
            text.push_str(&listing::private(node, id, acting, &library, scope.as_ref()));
            Some(text)
        })
        .unwrap_or_default();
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
    let Some(turn) = source.running.clone() else {
        return Err(Failure::not_run("only a working conversation can leave an agent note"));
    };
    let at = Timestamp::now();
    library.books.warm(&library, source.project.clone()).await.map_err(Failure::new)?;
    let (version, book) = library.books.versioned(source.project.as_ref()).ok_or_else(closed)?;
    let mut next = (*book).clone();
    let entry = Entry {
        id: 0,
        title: text.lines().next().unwrap_or_default().chars().take(72).collect(),
        text: text.to_owned(),
        category: Category::Lesson,
        description: String::new(),
        section: String::new(),
        reference: None,
        terms: Vec::new(),
        changed: at,
        expires: None,
        pinned: false,
        evidence: vec![Evidence {
            place: None,
            address: Some(source.address.clone()),
            turn: Some(turn),
            at,
            user: false,
            origin: Origin::Note,
            quote: text.to_owned(),
        }],
    };
    if !next.add_note(entry).map_err(Failure::not_run)? {
        return Ok("The fact is already recorded or was forgotten.".into());
    }
    next.validate(source.key()).map_err(Failure::not_run)?;
    if !source.current(node, &library) {
        return Err(closed());
    }
    let change = fastctx_types::memories::Change::between(&book, &next, library.revision);
    let epoch = library.books.epoch();
    let version = memories::write(
        &library.link,
        &library.account().account,
        source.key(),
        version,
        &serde_json::json!({"note":true,"changes":change}),
    )
    .await
    .map_err(Failure::new)?;
    let id = next.next;
    library.books.published(version, next, epoch);
    Ok(match source.project {
        Some(project) => format!("Recorded agent note #t{id} in project {}.", project.name),
        None => format!("Recorded personal agent note #p{id}."),
    })
}
