//! Notes can be cited at an exact revision. A plan is consulted live only.
use super::{Feed, Library, Node, PAGE, Passage, Project, Query, Research, Value, evidence, excerpt, json};
use crate::memories::import::history_proof;

pub(super) async fn current_plan(q: &Query, node: &Node, library: &Library, feed: &mut Feed) -> Result<Value, String> {
    let source = q.source(node, library, feed)?;
    let page = library.link.plan_read_of(&library.account().account, &source.address).await?;
    if !source.still_owned(node, library) || library.link.plan_of_another(&page, &source.address).is_some() {
        return Err("the current plan is unavailable".into());
    }
    let Some(at) = page.changed_at().filter(|at| *at >= source.entered) else {
        return Ok(json!({"plan":null}));
    };
    let version = page.version().ok_or("no current plan")?.to_string();
    if q.start != 0 && q.version.as_deref() != Some(&version) {
        return Err("the plan has changed, restart at the beginning".into());
    }
    let Some(body) = page.body else {
        return Ok(json!({"plan":null}));
    };
    if evidence::private(&body.markdown) || evidence::opted_out(&body.markdown) {
        return Err("this plan is excluded from reading".into());
    }
    let (part, next) = excerpt(&body.markdown, q.start)?;
    Ok(json!({"plan":part,"at":at,"version":version,"next_start":next}))
}

impl Research {
    pub(super) async fn notes(
        &mut self,
        q: &Query,
        node: &Node,
        library: &Library,
        feed: &mut Feed,
        project: Option<&Project>,
    ) -> Result<Value, String> {
        let account = &library.account().account;
        let source = q.chat.as_ref().map(|_| q.source(node, library, feed)).transpose()?;
        if source.is_some_and(|s| s.project.as_ref() != project) {
            return Err("choose an original in the current project".into());
        }
        let town = || project.map(|p| &p.id).ok_or("choose a chat for a personal note");
        if q.kind == "notes" {
            let catalog = if let Some(s) = source {
                library.link.shared_conversation_history_catalog(account, &s.address).await?
            } else {
                library.link.shared_history_catalog(account, town()?).await?
            };
            let mut bytes = 0;
            let mut rows = Vec::new();
            let mut next = None;
            for (i, doc) in catalog.documents.iter().enumerate().skip(q.start) {
                if doc.retired
                    || doc.deleted
                    || source.is_some_and(|s| doc.author.stamp.at < s.entered)
                    || evidence::private(&doc.name)
                    || evidence::opted_out(&doc.description)
                    || evidence::private(&doc.description)
                {
                    continue;
                }
                let description = &doc.description[..doc.description.floor_char_boundary(4096)];
                let row = json!({"name":doc.name,"description":description,"version":doc.version.to_string()});
                bytes += row.to_string().len();
                if !rows.is_empty() && (bytes > PAGE || rows.len() >= q.count()) {
                    next = Some(i);
                    break;
                }
                rows.push(row);
            }
            if source.is_some_and(|s| !s.still_owned(node, library)) {
                return Err("the conversation changed".into());
            }
            return Ok(json!({"rows":rows,"next_start":next}));
        }
        let name = q.note.as_deref().ok_or("choose the name of a note")?;
        let document = if let Some(s) = source {
            library.link.conversation_history_read(account, &s.address, name, None).await?
        } else {
            library.link.history_current(account, town()?, name).await?
        };
        let rev = &document.revision;
        if rev.name != name
            || !crate::memories::import::available(rev)
            || source.is_some_and(|s| !s.still_owned(node, library) || rev.author.stamp.at < s.entered)
            || evidence::private(&document.text)
            || evidence::opted_out(&document.text)
        {
            return Err("this original is unavailable or excluded".into());
        }
        let version = rev.version.to_string();
        if (q.start != 0 || q.version.is_some()) && q.version.as_deref() != Some(&version) {
            return Err("the original changed, read the latest version".into());
        }
        let proof = history_proof(&document, source.map(|s| s.address.clone()));
        let (part, next) = excerpt(&document.text, q.start)?;
        let passage = self.remember_in(
            project.map_or(fastctx_types::memories::PERSONAL, |p| p.id.as_str()),
            Passage { evidence: proof, text: part.into() },
            source.cloned(),
        );
        Ok(json!({"passage":passage,"note":name,"version":version,"text":part,"next_start":next}))
    }
}
