//! A list can be read before its picture is ready. The same record is
//! replaced conditionally, so a late picture cannot follow a newer plan.

use super::{Assignment, Link, Node, OBSOLETE, Role, Session, sketch, summarize};
use fastctx_net::{background, memories, storage};
use fastctx_types::{
    Address,
    account_records::Metadata,
    background::{
        BRIEF,
        brief::{Brief, Picture, Publication},
    },
    plan,
};
use serde_json::json;
use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicBool, Ordering},
};

/// Shared only across successive revisions that explicitly kept this scene.
/// The drawing can finish before or after the revised text. Its result never
/// carries the old title, steps, or permission to publish.
#[derive(Default)]
pub(super) struct Painting {
    ready: OnceLock<Picture>,
    cancelled: AtomicBool,
}

impl Painting {
    pub fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
}

#[derive(Clone)]
pub(super) struct Previous {
    pub key: String,
    owner: Address,
    revision: u64,
    version: u64,
    device: String,
    pub brief: Arc<Brief>,
    painting: Arc<Painting>,
}

impl Previous {
    pub fn authorized(&self, worker: &Worker<'_>) -> bool {
        worker.device(&self.owner).as_ref() == Some(&self.device)
    }

    pub fn cancel(&self) {
        self.painting.cancelled.store(true, Ordering::Release);
    }
}

pub(super) enum Outcome {
    Done,
    Remember(Previous),
}

pub(super) struct Worker<'a> {
    pub node: &'a Arc<Node>,
    pub link: &'a Arc<Link>,
    pub assigned: &'a Assignment,
}

impl Worker<'_> {
    pub async fn publish(
        &self,
        meta: &Metadata,
        drawing: bool,
        previous: Option<Previous>,
        carry: &mut Option<super::continuity::Reader>,
    ) -> Result<Outcome, String> {
        let prior = carry.take();
        let account = &self.assigned.account.account;
        let (version, existing) = background::read::<Publication>(self.link, account, BRIEF, &meta.key).await?;
        let illustrate = self.assigned.settings.illustrated();
        if let Some(card) = existing.filter(|c| c.version == meta.version) {
            // The text is already published. Only an interrupted drawing
            // from this same assignment needs to be resumed.
            if !illustrate || card.settings != self.assigned.version || !card.brief.as_ref().is_some_and(Brief::pending)
            {
                return Ok(Outcome::Done);
            }
            let Some(device) = self.device(&card.owner) else { return Ok(Outcome::Done) };
            let Some(version) = version else { return Ok(Outcome::Done) };
            let painting =
                previous.filter(|p| p.version == version && p.device == device).map(|p| p.painting).unwrap_or_default();
            if !drawing {
                return Ok(Outcome::Remember(Previous {
                    key: meta.key.clone(),
                    owner: card.owner.clone(),
                    revision: card.version,
                    version,
                    device,
                    painting,
                    brief: Arc::new(card.brief.expect("pending brief")),
                }));
            }
            return self.draw(card, version, device, painting).await;
        }
        if drawing {
            return Ok(Outcome::Done);
        }
        let (head, body) = background::read::<plan::Body>(self.link, account, plan::KIND, &meta.key).await?;
        if head != Some(meta.version) {
            return Ok(Outcome::Done);
        }
        let Some(body) = body else { return Ok(Outcome::Done) };
        let Some(owner) = body.of().cloned() else { return Ok(Outcome::Done) };
        if owner.resident.as_str() != meta.key {
            return Ok(Outcome::Done);
        }
        let Some(device) = self.device(&owner) else { return Ok(Outcome::Done) };
        // Reuse is scoped to this assignment, conversation, registration and
        // exact predecessor. Never read an obsolete card through the client API.
        let previous = previous.filter(|p| Some(p.version) == version && p.device == device && p.owner == owner);
        let mut idle = None;
        let summary = if body.markdown.trim().is_empty() {
            None
        } else {
            let (thread, budget) = prior
                .and_then(|reader| {
                    reader.resume(self, previous.as_ref().map(|p| p.revision), &owner, body.markdown.len())
                })
                .map(|(thread, budget)| (Some(thread), budget))
                .unwrap_or_default();
            let mut session = Session::acquire(
                self.node,
                self.link,
                self.assigned,
                Role::Plan,
                summarize::instructions(illustrate),
                thread,
            )
            .await?;
            session.plan = Some((owner.clone(), meta.version));
            match summarize::summarize(&mut session, &body.markdown, illustrate, previous.as_ref().map(|p| &*p.brief))
                .await
            {
                Ok(s) => {
                    idle = budget.finish(&owner, &device, meta.version, session, body.markdown.len());
                    Some(s)
                }
                Err(reason) if reason == summarize::INVALID => {
                    self.node.log.line(format_args!("{}", summarize::INVALID));
                    None
                }
                Err(reason) => return Err(reason),
            }
        };
        let keep = summary.as_ref().is_some_and(|(_, keep)| *keep);
        let painting = match previous {
            Some(prior) if keep => prior.painting,
            prior => {
                if let Some(prior) = prior {
                    prior.painting.cancelled.store(true, Ordering::Release);
                }
                Arc::default()
            }
        };
        let brief = summary.map(|(mut brief, _)| {
            if brief.pending()
                && let Some(picture) = painting.ready.get()
            {
                brief.picture = Some(picture.clone());
            }
            brief
        });
        let result = Publication { owner, version: meta.version, at: meta.at, settings: self.assigned.version, brief };
        let outcome = self.save(result, version, device, painting).await?;
        if matches!(outcome, Outcome::Remember(_)) {
            *carry = idle;
        }
        Ok(outcome)
    }

    pub(super) fn device(&self, owner: &Address) -> Option<String> {
        let view = self.link.view();
        let account = &self.assigned.account.account;
        if !view.conversation_plans || !memories::private(&view, account, &owner.machine) {
            return None;
        }
        let member = view.member(&owner.machine)?;
        Some(format!("{}:{}", storage::id(member), member.added))
    }

    async fn open(&self, owner: &Address, version: u64, guide: &str) -> Result<Session<'_>, String> {
        let mut session = Session::open(self.node, self.link, self.assigned, Role::Plan, guide).await?;
        session.plan = Some((owner.clone(), version));
        Ok(session)
    }

    async fn draw(
        &self,
        mut card: Publication,
        expected: u64,
        device: String,
        painting: Arc<Painting>,
    ) -> Result<Outcome, String> {
        let Some(Brief { title, steps, picture }) = card.brief.as_mut() else { return Ok(Outcome::Done) };
        if let Some(ready) = painting.ready.get() {
            *picture = Some(ready.clone());
            return self.save(card, Some(expected), device, painting).await;
        }
        let Some(Picture::Film(art)) = picture else { return Ok(Outcome::Done) };
        let mut session = self.open(&card.owner, card.version, include_str!("illustrate.txt")).await?;
        session.painting = Some(painting.clone());
        let input = json!({"scene":art.scene,"title":title,"steps":steps}).to_string();
        let schema = json!({"type":"object","additionalProperties":false,"required":["drawing"],
            "properties":{"drawing":{"type":"string"}}});
        let reply = session.ask(&input, schema.clone()).await?;
        let mut strokes = sketch::decode(&reply);
        if let Err(why) = strokes {
            let retry = format!("{why} Return a complete, corrected drawing of the same scene. Use only film marks.");
            strokes = sketch::decode(&session.ask(&retry, schema).await?);
        }
        match strokes {
            Ok(marks) => art.strokes = Some(marks),
            Err(why) => {
                self.node.log.line(format_args!("plan illustration was skipped: {why}"));
                *picture = Some(Picture::Original("checklist".into()));
            }
        }
        if painting.cancelled() || self.device(&card.owner).as_ref() != Some(&device) {
            return Err(OBSOLETE.into());
        }
        let _ = painting.ready.set(picture.as_ref().expect("drawn or fallback").clone());
        self.save(card, Some(expected), device, painting).await
    }

    async fn save(
        &self,
        result: Publication,
        expected: Option<u64>,
        device: String,
        painting: Arc<Painting>,
    ) -> Result<Outcome, String> {
        if self.device(&result.owner).as_ref() != Some(&device) || !self.assigned.here(self.link) {
            return Err(OBSOLETE.into());
        }
        let key = result.owner.resident.to_string();
        let written =
            background::write(self.link, &self.assigned.account.account, BRIEF, &key, expected, &result).await;
        let version = match written {
            Ok(v) => v,
            Err(reason)
                if reason.contains("the plan changed")
                    || reason.contains("conversation was deleted")
                    || reason.contains("plan is no longer available") =>
            {
                return Ok(Outcome::Done);
            }
            Err(error) => return Err(error),
        };
        match result.brief {
            Some(brief) if brief.picture.is_none() || matches!(brief.picture, Some(Picture::Film(_))) => {
                Ok(Outcome::Remember(Previous {
                    key,
                    owner: result.owner,
                    revision: result.version,
                    version,
                    device,
                    brief: Arc::new(brief),
                    painting,
                }))
            }
            _ => Ok(Outcome::Done),
        }
    }
}
