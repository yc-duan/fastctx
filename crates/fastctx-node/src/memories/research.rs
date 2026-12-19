//! On-demand source reading. No conversation link is saved with an article.
mod chats;
mod notes;

use super::{Library, Node, evidence, feed::Feed, organize::Archive, source::Source};
use fastctx_types::{
    ResidentId,
    memories::{Project, source::Passage},
};
use jiff::Timestamp;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Arc};

const PAGE: usize = 24_000;

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct Query {
    kind: String,
    chat: Option<ResidentId>,
    note: Option<String>,
    project: Option<String>,
    start: usize,
    cursor: Option<u64>,
    limit: Option<usize>,
    speaker: Option<String>,
    from: Option<Timestamp>,
    until: Option<Timestamp>,
    pattern: Option<String>,
    version: Option<String>,
}

impl Query {
    fn count(&self) -> usize {
        self.limit.unwrap_or(80).clamp(1, 200)
    }

    fn source<'a>(&self, node: &Node, library: &Library, feed: &'a Feed) -> Result<&'a Source, String> {
        let id = self.chat.as_ref().ok_or("choose a chat from the directory")?;
        feed.sources
            .get(id)
            .filter(|source| source.still_owned(node, library))
            .ok_or_else(|| "chat not available, refresh the directory or reconnect its computer".into())
    }
}

fn visible(source: &Source) -> bool {
    source.input.as_ref().is_none_or(|(_, at)| *at >= source.entered)
}

#[derive(Default)]
pub(super) struct Research {
    serial: u64,
    pages: BTreeMap<u64, chats::Continuation>,
}

impl Research {
    fn issue(&mut self) -> u64 {
        if self.serial == 0 {
            self.serial = (u64::from_le_bytes(fastctx_net::sign::random::<8>().unwrap_or([0; 8])) & ((1u64 << 50) - 1))
                + (1u64 << 50);
        }
        self.serial += 1;
        self.serial
    }
}

impl Archive {
    pub(super) async fn browse(
        &mut self,
        node: &Arc<Node>,
        library: &Arc<Library>,
        feed: &mut Feed,
        input: Value,
    ) -> Result<String, String> {
        let query: Query = serde_json::from_value(input)
            .map_err(|_| "use documented browse fields, valid timestamps and a chat id")?;
        let key = self.key().to_owned();
        let data = match query.kind.as_str() {
            "archives" => {
                let view = library.link.view();
                let mut projects = fastctx_net::memories::projects(&view, &library.account().account).skip(query.start);
                let rows = projects.by_ref().take(query.count()).collect::<Vec<_>>();
                let next = projects.next().map(|_| query.start + rows.len());
                json!({"rows":rows,"next_start":next,"selected":key,"personal":"personal"})
            }
            "chats" => chats::directory(&query, node, library, feed),
            "messages" => self.research.messages(&query, node, library, feed).await?,
            "plan" if library.settings.import.is_some() => {
                return Err("plans are outside classic note migration".into());
            }
            "plan" => notes::current_plan(&query, node, library, feed).await?,
            "notes" | "note" => self.research.notes(&query, node, library, feed, self.project.as_ref()).await?,
            _ => return Err("choose chats, messages, notes, note or plan".into()),
        };
        if !self.valid(node, library) || !library.runner() {
            return Err("the archive is no longer available".into());
        }
        Ok(data.to_string())
    }
}

pub(super) fn excerpt(text: &str, start: usize) -> Result<(&str, Option<usize>), String> {
    if !text.is_char_boundary(start) {
        return Err("use the next_start returned by the preceding page".into());
    }
    let end = text.floor_char_boundary((start + 12_000).min(text.len()));
    Ok((&text[start..end], (end < text.len()).then_some(end)))
}
