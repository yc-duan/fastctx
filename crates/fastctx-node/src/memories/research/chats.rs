//! Scan authorized conversation text without advancing the organizer's
//! intake cursor. The host only receives selected rows and opaque bookmarks.
use super::{Feed, Library, Node, PAGE, Passage, Query, Research, Source, Value, json, visible};
use fastctx_types::memories::source::{Cursor, Told};
use std::{collections::VecDeque, sync::Arc};

pub(super) struct Continuation {
    source: Source,
    after: Cursor,
    pending: VecDeque<Passage>,
    position: usize,
    tail: Option<Passage>,
    selected: bool,
    more: bool,
}

pub(super) fn directory(q: &Query, node: &Node, library: &Library, feed: &Feed) -> Value {
    let mut bytes = 0;
    let mut rows = Vec::new();
    let mut next = None;
    for (i, s) in feed.sources.values().enumerate().skip(q.start) {
        if !visible(s)
            || q.project
                .as_ref()
                .is_some_and(|p| p != s.key() && s.project.as_ref().is_none_or(|t| t.name.as_str() != p))
        {
            continue;
        }
        if !s.still_owned(node, library) {
            continue;
        }
        let row = json!({"chat":s.address.resident,"machine":s.address.machine,"project":s.project,
            "title":s.title,"since":s.entered,"latest_input":s.input.as_ref().map(|p|p.1)});
        bytes += row.to_string().len();
        if !rows.is_empty() && (bytes > PAGE || rows.len() >= q.count()) {
            next = Some(i);
            break;
        }
        rows.push(row);
    }
    let view = library.link.view();
    let offline = view
        .machines()
        .filter(|m| !m.online && fastctx_net::memories::private(&view, &library.account().account, &m.name))
        .count();
    json!({"rows":rows,"next_start":next,"offline_computers":offline})
}

impl Research {
    pub(super) async fn messages(
        &mut self,
        q: &Query,
        node: &Arc<Node>,
        library: &Library,
        feed: &mut Feed,
    ) -> Result<Value, String> {
        let source = q.source(node, library, feed)?;
        let pattern = q
            .pattern
            .as_ref()
            .map(|s| {
                if s.len() > 4096 {
                    return Err("use a shorter search pattern".into());
                }
                regex::RegexBuilder::new(s).size_limit(1024 * 1024).build().map_err(|e| e.to_string())
            })
            .transpose()?;
        let mut scan = if let Some(cursor) = q.cursor {
            let prior = self.pages.remove(&cursor).ok_or("expired cursor, reopen the conversation")?;
            if prior.source.address != source.address || !prior.source.still_owned(node, library) {
                return Err("the original conversation changed".into());
            }
            prior
        } else {
            Continuation {
                source: source.clone(),
                after: Cursor::default(),
                pending: VecDeque::new(),
                position: 0,
                tail: None,
                selected: false,
                more: true,
            }
        };
        let mut rows = Vec::new();
        let mut size = 0;
        // Limit an individual RPC, not the length or number of conversations.
        let mut loaded = false;
        while rows.len() < q.count() && size < PAGE {
            if scan.pending.is_empty() {
                if !scan.more || loaded {
                    break;
                }
                let target = source.target(library, None);
                let Told::Page { batch } = source.ask(node, library, &target, scan.after, source.entered).await? else {
                    return Err("the conversation source returned no text".into());
                };
                scan.after = batch.cursor;
                scan.more = batch.more;
                scan.pending = batch.passages.into();
                // A source page can end inside one message. Rejoin it
                // before matching so patterns can straddle a page seam.
                if let Some(mut previous) = scan.tail.take() {
                    let fragment = scan.pending.pop_front().ok_or("message continuation is unavailable")?;
                    if previous.evidence != fragment.evidence {
                        return Err("the source changed while reading a long message".into());
                    }
                    previous.text.push_str(&fragment.text);
                    scan.pending.push_front(previous);
                }
                if scan.after.offset > 0 {
                    scan.tail = scan.pending.pop_back();
                }
                loaded = true;
                if scan.pending.is_empty() {
                    break;
                }
            }
            let passage = scan.pending.front_mut().expect("the scan has a message");
            let e = &passage.evidence;
            let speaker = if e.user { "user" } else { "assistant" };
            if !scan.selected
                && (scan.position < q.start
                    || q.speaker.as_ref().is_some_and(|v| v != speaker)
                    || q.from.is_some_and(|from| e.at < from)
                    || q.until.is_some_and(|until| e.at >= until)
                    || pattern.as_ref().is_some_and(|re| !re.is_match(&passage.text)))
            {
                scan.pending.pop_front();
                scan.position += 1;
                continue;
            }
            let boundary = passage.text.floor_char_boundary(12_000.min(passage.text.len()));
            let part = &passage.text[..boundary];
            let continued = boundary < passage.text.len();
            let mut row = json!({"at":e.at,"turn":e.turn,"speaker":speaker,"index":scan.position,"text":part,"continued":continued});
            let bytes = row.to_string().len() + 40;
            if !rows.is_empty() && size + bytes > PAGE {
                break;
            }
            size += bytes;
            {
                let proof = Passage { evidence: e.clone(), text: part.to_owned() };
                row["passage"] = json!(self.remember_in(source.key(), proof, Some(source.clone())));
            }
            rows.push(row);
            scan.selected = continued;
            if continued {
                passage.text.drain(..boundary);
            } else {
                scan.pending.pop_front();
                scan.position += 1;
            }
        }
        if !source.still_owned(node, library) {
            return Err("the conversation changed".into());
        }
        let cursor = if scan.more || !scan.pending.is_empty() {
            let token = self.issue();
            if self.pages.len() >= 32 {
                self.pages.pop_first();
            }
            self.pages.insert(token, scan);
            Some(token)
        } else {
            None
        };
        Ok(json!({"chat":source.address.resident,"rows":rows,"cursor":cursor}))
    }
}
