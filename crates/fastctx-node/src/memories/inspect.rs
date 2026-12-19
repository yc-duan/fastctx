//! Return to the conversation that supplied a quotation. Both ends check
//! the current entry. Only the source resolves the position and neighbors.

mod window;

use super::{Library, Node, context, source::Source};
use crate::town::caller::Caller;
use fastctx_types::{
    MachineName, ResidentId, TownName,
    access::{Acting, Purpose},
    ipc::Failure,
    memories::{
        Book, Entry, Evidence, Origin, Project, Selection,
        source::{Citation, Request as Ask, Told},
    },
    remote::{RemoteCall, RemoteReply},
};
use std::{num::NonZeroU32, sync::Arc};

fn absent() -> Failure {
    Failure::not_run("the original passage is unavailable or has changed; read the current topic and its citations")
}

struct Article {
    index: Arc<Book>,
    record: Entry,
}

impl Article {
    async fn open(library: &Arc<Library>, project: Option<Project>, id: u64) -> Result<Self, Failure> {
        library.books.warm(library, project.clone()).await.map_err(Failure::new)?;
        let (version, index) = library.books.versioned(project.as_ref()).ok_or_else(absent)?;
        let heading = index.find(id).filter(|row| row.current(jiff::Timestamp::now())).ok_or_else(absent)?;
        let mut selected = Book { project, entries: vec![heading.clone()], ..Book::default() };
        library.articles.fill(library, version, &mut selected).await.map_err(Failure::new)?;
        Ok(Self { index, record: selected.entries.pop().ok_or_else(absent)? })
    }

    fn valid(&self, library: &Library) -> bool {
        self.record.current(jiff::Timestamp::now())
            && library.books.held(self.index.project.as_ref()).is_some_and(|b| Arc::ptr_eq(&b, &self.index))
    }

    fn proof(&self, number: u32) -> Result<&Evidence, Failure> {
        let i = number.checked_sub(1).ok_or_else(absent)?;
        let proof = self.record.evidence.get(i as usize).ok_or_else(absent)?;
        if proof.origin != Origin::Conversation || proof.quote.is_empty() || proof.place.is_none() {
            return Err(Failure::not_run(
                "only a cited conversation message has surrounding text; the topic retains the original quotation and source",
            ));
        }
        Ok(proof)
    }
}

pub(crate) async fn inspect(
    node: &Arc<Node>,
    caller: &Caller,
    query: &str,
    project: Option<&TownName>,
    number: NonZeroU32,
) -> Result<String, Failure> {
    let (library, requester) = context::own(node, caller)?;
    let Selection::Topic { personal, id } = Selection::parse(query) else {
        return Err(Failure::not_run(
            "use a quoted topic ID and a citation number, e.g. fastctx memory search '#p42' --source 1",
        ));
    };
    let scope = match (personal, project) {
        (Some(true), None) => None,
        (Some(true), Some(_)) => return Err(Failure::not_run("a personal topic has no project")),
        (_, Some(name)) => Some(library.scope(Some(name)).flatten().ok_or_else(absent)?),
        (Some(false), None) => Some(requester.project.clone().ok_or_else(absent)?),
        (None, None) if requester.project.is_none() => None,
        _ => return Err(Failure::not_run("use '#p42' for a personal topic or '#t42' for a project topic")),
    };
    let article = Article::open(&library, scope.clone(), id).await?;
    let proof = article.proof(number.get())?;
    let address = proof.address.as_ref().ok_or_else(absent)?;
    if !requester.current(node, &library) || !article.valid(&library) {
        return Err(absent());
    }
    let cite = Citation {
        settings: library.revision,
        project: scope.as_ref().map(|s| s.id.clone()),
        topic: id,
        stamp: article.record.stamp(),
        number: number.get(),
    };
    let link = &library.link;
    let view = link.view();
    let reply = if view.is_me(&address.machine) {
        serve(node, &library, &view.me, &address.resident, cite).await?
    } else {
        let ask = Ask::Inspect { resident: address.resident.clone(), cite };
        let rpc = RemoteCall::MemorySource { request: Box::new(ask) };
        let reply = link
            .call(&address.machine, &library.account().account, Purpose::Agents, rpc)
            .await
            .map_err(|e| Failure::new(e.to_string()))??;
        let RemoteReply::MemorySource { answer } = reply else { return Err(absent()) };
        *answer
    };
    if !requester.current(node, &library)
        || !article.valid(&library)
        || project.is_some() && library.scope(project) != Some(scope)
    {
        return Err(absent());
    }
    let Told::Surroundings { text } = reply else { return Err(absent()) };
    Ok(text)
}

pub(super) async fn serve(
    node: &Arc<Node>,
    library: &Arc<Library>,
    from: &MachineName,
    resident: &ResidentId,
    cite: Citation,
) -> Result<Told, Failure> {
    let acting = Acting::one(library.link.hub().clone(), library.account().account.clone());
    let authorized = || library.revision == cite.settings && library.current(node) && library.permits(from, &acting);
    if !authorized() {
        return Err(absent());
    }
    let source = Source::here(node, library, resident).ok_or_else(absent)?;
    if source.project.as_ref().map(|p| &p.id) != cite.project.as_ref() {
        return Err(absent());
    }
    let article = Article::open(library, source.project.clone(), cite.topic).await?;
    if article.record.stamp() != cite.stamp {
        return Err(absent());
    }
    let proof = article.proof(cite.number)?.clone();
    let since = source.entered.max(library.settings.since);
    if proof.address.as_ref() != Some(&source.address) || proof.at < since || !authorized() || !article.valid(library) {
        return Err(absent());
    }
    let (reader, id) = (node.clone(), resident.clone());
    let text = fastctx_platform::task::blocking(move || window::near(&reader, &id, proof, since)).await?;
    if !authorized() || !source.still_owned(node, library) || !article.valid(library) {
        return Err(absent());
    }
    Ok(Told::Surroundings { text })
}
