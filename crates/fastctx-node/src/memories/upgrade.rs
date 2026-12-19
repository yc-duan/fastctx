//! Upgrade each previously visible topic in place. Body bytes are owned
//! by the hub. A model can supply missing headings, never replace prose.
use super::{Library, Node, report::Report, worker::enabled};
use crate::background::host::Background;
use fastctx_net::memories;
use fastctx_types::{
    account_records::{Request, Response},
    memories::{
        Book, EDIT_BYTES, Entry, FormatArticle, KIND, Manual, PAGE_ENTRIES, PERSONAL, Project, directory, scope_key,
    },
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::Arc,
    time::Duration,
};
use tokio::time::Instant;

#[derive(Default)]
pub(super) struct Upgrade {
    pending: Option<VecDeque<String>>,
    after: Option<Instant>,
    failures: u8,
}

impl Upgrade {
    pub fn wake(&self) -> Option<Duration> {
        self.after.map(|at| at.saturating_duration_since(Instant::now()))
    }

    /// Yield between publications so that mail and normal work can proceed
    /// even while an old account is being upgraded.
    pub async fn step(
        &mut self,
        node: &Arc<Node>,
        library: &Arc<Library>,
        report: &mut Report,
    ) -> Result<bool, String> {
        if !library.link.view().memory_files || report.status.plain || self.after.is_some_and(|t| t > Instant::now()) {
            return Ok(false);
        }
        self.after = None;
        if self.pending.is_none() {
            let Response::Listed { entries } =
                library.link.account_records(&library.account().account, Request::List { kind: KIND.into() }).await?
            else {
                return Err("could not read the memory directory".into());
            };
            self.pending = Some(
                entries
                    .into_iter()
                    .filter(|m| !m.deleted && scope_key(&m.key) && library.assigned(&m.key))
                    .map(|m| m.key)
                    .collect(),
            );
        }
        let pending = self.pending.as_mut().expect("an initialized conversion");
        let Some(key) = pending.front().cloned() else {
            report.status.plain = true;
            return Ok(true);
        };
        let project = if key == PERSONAL {
            None
        } else {
            let Some(p) =
                memories::projects(&library.link.view(), &library.account().account).find(|p| p.id.as_str() == key)
            else {
                pending.pop_front();
                return Ok(true);
            };
            Some(p)
        };
        match page(node, library, report, project).await {
            Ok(more) => {
                self.failures = 0;
                if !more {
                    pending.pop_front();
                }
            }
            Err(error) => {
                if !library.current(node) {
                    return Err(error);
                }
                self.failures = self.failures.saturating_add(1);
                let delay = if error == "memories changed while being updated" {
                    3
                } else {
                    (60u64 << self.failures.min(6)).min(3600)
                };
                self.after = Some(Instant::now() + Duration::from_secs(delay));
                pending.rotate_left(1);
                node.log.line("The memory heading upgrade will retry later. Original articles are intact.");
            }
        }
        Ok(true)
    }
}

async fn page(
    node: &Arc<Node>,
    lib: &Arc<Library>,
    report: &mut Report,
    project: Option<Project>,
) -> Result<bool, String> {
    let (version, book) = memories::book(&lib.link, &lib.account().account, project).await?;
    let Some(version) = version else { return Ok(false) };
    let key = book.key();
    let mut rows = Vec::new();
    let mut input = Book { project: book.project.clone(), ..Book::default() };
    let mut bytes = 0usize;
    let mut more = false;
    let mut about = book.entries.iter().any(Entry::about_owner);
    for e in book.entries.iter().filter(|e| e.legacy()) {
        if rows.len() >= PAGE_ENTRIES
            || (!rows.is_empty() && bytes.saturating_add(e.resident_bytes()) > EDIT_BYTES)
            || input.entries.len() >= 10
        {
            more = true;
            break;
        }
        bytes = bytes.saturating_add(e.resident_bytes());
        rows.push(FormatArticle { id: e.id, stamp: e.stamp(), name: None, description: None, about_owner: false });
        if e.needs_name() || e.needs_description() || (key == PERSONAL && !about) {
            input.entries.push(e.clone());
        }
    }
    if rows.is_empty() {
        return Ok(false);
    }
    if !input.entries.is_empty() {
        if !enabled(node, lib, key) {
            return Err("the assigned login is unavailable".into());
        }
        // Publish activity before a model can run. A concurrent Dream grant
        // fences this write and the subsequent archive update at the hub.
        report.status.active = Some(fastctx_types::memories::WorkSource {
            project: book.project.as_ref().map(|p| p.id.clone()),
            kind: fastctx_types::memories::SourceKind::Note,
            direct: false,
        });
        report.working(lib).await?;
        lib.articles.fill(lib, Some(version), &mut input).await?;
        let mut answers = describe(node, lib, report, &input).await?;
        for entry in input.entries {
            let reply = answers.remove(&entry.id).ok_or("missing article metadata")?;
            let row = rows.iter_mut().find(|r| r.id == entry.id).expect("selected article");
            if entry.needs_name() {
                row.name = Some(reply.name.trim().into());
            }
            if entry.needs_description() {
                row.description = Some(reply.description.trim().into());
            }
            if !about && key == PERSONAL && reply.about_owner {
                row.about_owner = true;
                about = true;
            }
            let mut copy = entry;
            copy.format_article(row.clone())?;
        }
        if !answers.is_empty() {
            return Err("unexpected article metadata".into());
        }
        if !enabled(node, lib, key) {
            return Err("the assignment changed".into());
        }
    }
    if !lib.current(node) || !lib.assigned(key) {
        return Err("the assignment changed".into());
    }
    let command = Manual::Format { settings: lib.revision, articles: rows };
    let written = memories::write(&lib.link, &lib.account().account, key, Some(version), &command).await?;
    lib.books.changed(Some(key), Some(written));
    Ok(more)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Answer {
    id: u64,
    name: String,
    description: String,
    about_owner: bool,
}

fn schema() -> Value {
    json!({"type":"object","additionalProperties":false,"required":["articles"],"properties":{
        "articles":{"type":"array","items":{"type":"object","additionalProperties":false,
            "required":["id","name","description","about_owner"],
            "properties":{"id":{"type":"integer"},"name":{"type":"string","maxLength":directory::NAME_CHARS},
            "description":{"type":"string","maxLength":directory::DESCRIPTION_CHARS},"about_owner":{"type":"boolean"}}}}
    }})
}

async fn describe(
    node: &Arc<Node>,
    lib: &Arc<Library>,
    report: &mut Report,
    book: &Book,
) -> Result<BTreeMap<u64, Answer>, String> {
    let runner = lib.settings.for_scope(book.key());
    let mut session =
        Background::open(node, lib.account(), runner, "organize_memories", include_str!("headings.txt"), None, None)
            .await?;
    let excerpt = (session.window.unwrap_or(128_000).min(256_000) as usize / 2 / book.entries.len()).clamp(1024, 24000);
    let rows = book
        .entries
        .iter()
        .map(|e| {
            json!({"id":e.id,"name":&e.title[..e.title.floor_char_boundary(600)],
            "description":&e.description[..e.description.floor_char_boundary(640)],
            "text":&e.text[..e.text.floor_char_boundary(excerpt)]})
        })
        .collect::<Vec<_>>();
    let input = json!({"event":"format_archive","personal":book.project.is_none(),"articles":rows}).to_string();
    let mut work = session.start(&input, Some(schema())).await?;
    let answer = loop {
        tokio::select! {
            result=work.finish()=>break result?,
            ()=tokio::time::sleep(Duration::from_secs(1))=>{
                if !enabled(node,lib,book.key()){break work.stop().await?;}
            }
        }
    };
    let result = answer.result.clone();
    let text = answer.text.clone();
    report.settle(node, lib, runner, answer).await?;
    result?;
    let mut body: Value = serde_json::from_str(&text).map_err(|_| "invalid heading result")?;
    let articles: Vec<Answer> =
        serde_json::from_value(body["articles"].take()).map_err(|_| "invalid heading result")?;
    let mut answers = BTreeMap::new();
    for a in articles {
        if super::evidence::private(&a.name)
            || super::evidence::private(&a.description)
            || answers.insert(a.id, a).is_some()
        {
            return Err("invalid heading result".into());
        }
    }
    Ok(answers)
}
