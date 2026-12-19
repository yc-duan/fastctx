//! Owner messages live in the account ledger, separately from the model's
//! context. A new process rediscovers unanswered mail from that ledger.
use super::{Library, work::Wake};
use fastctx_net::memories;
use fastctx_types::{
    account_records::{Metadata, Request, Response, Watched},
    memories::{
        KIND, PERSONAL,
        dialogue::{self, Dialogue, Update},
    },
};
use futures_util::{
    StreamExt,
    stream::{self, BoxStream},
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub(super) struct Incoming {
    pub id: String,
    pub text: String,
    pub previous: Vec<Value>,
}

pub(super) struct Mailbox {
    watch: BoxStream<'static, Result<Watched, String>>,
    known: BTreeMap<String, u64>,
    changed: BTreeSet<String>,
}

impl Mailbox {
    pub async fn open(library: &Library) -> Result<Self, String> {
        let mut subscription = library.link.watch_account_records(library.account().account.clone(), KIND.into())?;
        let first = subscription.next().await?;
        let watch = stream::unfold(subscription, |mut subscription| async move {
            let page = subscription.next().await;
            Some((page, subscription))
        })
        .boxed();
        let mut mail = Self { watch, known: BTreeMap::new(), changed: BTreeSet::new() };
        mail.changed(first);
        Ok(mail)
    }

    pub async fn signal(&mut self) -> Result<Watched, String> {
        self.watch.next().await.ok_or("the organizer mailbox closed")?
    }

    fn notice(&mut self, meta: Metadata) {
        let Some(scope) = dialogue::scope(&meta.key) else { return };
        if self.known.get(scope).is_some_and(|v| *v >= meta.version) {
            return;
        }
        self.known.insert(scope.to_owned(), meta.version);
        self.changed.insert(scope.to_owned());
    }

    pub fn changed(&mut self, update: Watched) {
        match update {
            Watched::Current { entries } => {
                for meta in entries {
                    self.notice(meta);
                }
            }
            Watched::Changed { metadata } => self.notice(metadata),
            Watched::Reload => {}
        }
    }

    /// A worker gets notifications for its own mailbox through the account
    /// dispatcher, not an independent subscription to every conversation.
    pub fn branch(&self, scope: &str) -> (Self, tokio::sync::watch::Sender<()>) {
        let (notify, receive) = tokio::sync::watch::channel(());
        let watch = stream::unfold(receive, |mut rx| async move {
            rx.changed().await.ok()?;
            Some((Ok(Watched::Reload), rx))
        })
        .boxed();
        let known = self.known.get(scope).map(|&v| BTreeMap::from([(scope.to_owned(), v)])).unwrap_or_default();
        (Self { watch, known, changed: BTreeSet::new() }, notify)
    }

    pub fn forward(&mut self, scope: &str) -> bool {
        self.changed.remove(scope)
    }
    pub fn known(&self, scope: &str) -> bool {
        self.known.contains_key(scope)
    }

    pub fn available(&self, blocked: &BTreeSet<String>) -> Option<String> {
        self.changed.iter().find(|k| !blocked.contains(k.as_str())).cloned()
    }

    pub fn retry(&mut self, scope: &str) {
        self.changed.insert(scope.to_owned());
    }

    pub async fn next(
        &mut self,
        library: &Library,
        only: Option<&str>,
        starting: bool,
    ) -> Result<Option<Wake>, String> {
        loop {
            let scope = match only {
                Some(k) if self.changed.remove(k) => k.to_owned(),
                Some(_) => return Ok(None),
                None => match self.changed.pop_first() {
                    Some(k) => k,
                    None => return Ok(None),
                },
            };
            if !library.assigned(&scope) {
                continue;
            }
            let project = if scope == PERSONAL {
                None
            } else {
                let view = library.link.view();
                let Some(project) =
                    memories::projects(&view, &library.account().account).find(|p| p.id.as_str() == scope)
                else {
                    continue;
                };
                Some(project)
            };
            let (_, mail) = read(library, &scope).await?;
            let owner = mail.pending().map(|message| Incoming {
                id: message.id.clone(),
                text: message.text.clone(),
                previous: context(&mail),
            });
            // Owner mail can steer immediately. A fact belongs to the next
            // request's initial input so a late steer cannot discard it.
            let suggestions = if starting && owner.is_none() && library.settings.import.is_none() {
                mail.suggestions
            } else {
                Vec::new()
            };
            if owner.is_none() && suggestions.is_empty() {
                continue;
            }
            return Ok(Some(Wake {
                project,
                reason: if owner.is_some() { "owner" } else { "suggestions" },
                source: None,
                ticket: None,
                owner,
                suggestions,
                plan_changed: false,
                importing: false,
            }));
        }
    }

    pub async fn history(&mut self, library: &Library, scope: &str) -> Result<Vec<Value>, String> {
        if !self.known.contains_key(scope) {
            return Ok(Vec::new());
        }
        Ok(context(&read(library, scope).await?.1))
    }
}

async fn read(library: &Library, scope: &str) -> Result<(Option<u64>, Dialogue), String> {
    let (version, value) =
        memories::read::<Dialogue>(&library.link, &library.account().account, &dialogue::key(scope)).await?;
    Ok((version, value.unwrap_or_default()))
}

fn context(mail: &Dialogue) -> Vec<Value> {
    let mut left: usize = 24 * 1024;
    let mut rows = Vec::new();
    for letter in mail.letters.iter().rev().filter(|l| l.reply.is_some()).take(8) {
        if letter.text.len() > left {
            break;
        }
        left -= letter.text.len();
        let text = letter.reply.as_ref().map(|r| &r.text).filter(|s| s.len() <= left.min(2048));
        left -= text.map_or(0, |s| s.len());
        rows.push(json!({"owner":letter.text, "reply":text}));
    }
    rows.reverse();
    rows
}

pub(super) async fn receipt(library: &Library, scope: &str, id: &str, reply: Option<&str>) -> Result<(), String> {
    let settings = library.revision;
    let update = match reply {
        None => Update::Receive { settings, id: id.into() },
        Some(text) => Update::Reply { settings, id: id.into(), text: text.into() },
    };
    let body = serde_json::to_value(update).map_err(|e| e.to_string())?;
    for _ in 0..5 {
        let (expected, mail) = read(library, scope).await?;
        let Some(letter) = mail.letters.iter().find(|l| l.id == id) else {
            return Err("organizer message removed".into());
        };
        if letter.reply.is_some() || (reply.is_none() && letter.received.is_some()) {
            return Ok(());
        }
        let request = Request::Write { kind: KIND.into(), key: dialogue::key(scope), expected, body: body.clone() };
        match library.link.account_records(&library.account().account, request).await? {
            Response::Written { .. } => return Ok(()),
            Response::Conflict { .. } => continue,
            _ => return Err("missing organizer delivery receipt".into()),
        }
    }
    Err("organizer mailbox changed repeatedly".into())
}

/// Retry only optimistic conflicts. A lost response is safe to retry with
/// the same suggestion ID, even after the organizer has handled it.
pub(super) async fn suggest(library: &Library, scope: &str, update: Update) -> Result<(), String> {
    let body = serde_json::to_value(update).map_err(|e| e.to_string())?;
    for _ in 0..5 {
        let (expected, _) = read(library, scope).await?;
        let request = Request::Write { kind: KIND.into(), key: dialogue::key(scope), expected, body: body.clone() };
        match library.link.account_records(&library.account().account, request).await? {
            Response::Written { .. } => return Ok(()),
            Response::Conflict { .. } => continue,
            _ => return Err("missing suggestion receipt".into()),
        }
    }
    Err("the memory agent's mailbox changed repeatedly".into())
}
