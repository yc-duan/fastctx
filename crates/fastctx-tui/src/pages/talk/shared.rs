//! The conversation's input as its node keeps it for every device (the
//! shared composer): the words being typed, which this page takes as it
//! opens and writes back once the typing rests, and the send, which goes
//! through the node's own line: straight in while the agent is idle, behind
//! the words that wait while it works.
//!
//! The words are written as edits to the characters the node named, so
//! what another device typed meanwhile is kept. A send seals the visible
//! draft and its attachments independently of later edits.

mod capture;

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use fastctx_types::composer::{
    Change, CharacterId, Composer, Draft, MAX_DOCUMENT_CHARACTERS, Mutation, Target, Updated,
};

use super::TalkPage;
use crate::app::{Act, Ctx};
use crate::pages::wrong;
use crate::view::{Ask, Sub};

/// How long the typing rests before the words are written to the draft.
const REST: Duration = Duration::from_millis(700);

/// A draft as the words typed here were last matched with it.
#[derive(Clone)]
pub(super) struct Base {
    epoch: u64,
    characters: Vec<CharacterId>,
    text: String,
}

impl Base {
    pub(super) fn of(draft: &Draft) -> Self {
        Self {
            epoch: draft.epoch,
            characters: draft.characters.iter().map(|character| character.id.clone()).collect(),
            text: draft.text.clone(),
        }
    }

    fn empty(epoch: u64) -> Self {
        Self { epoch, characters: Vec::new(), text: String::new() }
    }

    /// Predict only our edit. The receipt can include text from another
    /// device that the person pressing Enter has never seen.
    fn apply(&mut self, mutation: &Mutation, text: &str) {
        let Change::Edit { after, delete, insert, .. } = &mutation.change else { return };
        let at = after.as_ref().and_then(|id| self.characters.iter().position(|c| c == id)).map_or(0, |p| p + 1);
        let inserted =
            insert.chars().enumerate().map(|(index, _)| CharacterId { operation: mutation.operation.clone(), index });
        self.characters.splice(at..at + delete.len(), inserted);
        self.text = text.to_owned();
    }

    /// The edit that turns the draft into `text`: what lies between what
    /// both begin and end with is replaced, and nothing else is touched.
    /// None where they are the same.
    pub(super) fn edit(&self, target: Target, text: &str) -> Option<Change> {
        if self.text == text {
            return None;
        }
        let old: Vec<char> = self.text.chars().collect();
        let new: Vec<char> = text.chars().collect();
        // The characters named are the draft's, one for each of its
        // characters: a draft told otherwise is replaced whole.
        if self.characters.len() != old.len() {
            return Some(Change::Edit {
                target,
                epoch: self.epoch,
                after: None,
                delete: self.characters.clone(),
                insert: text.to_string(),
            });
        }
        let head = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
        let tail = old[head..].iter().rev().zip(new[head..].iter().rev()).take_while(|(a, b)| a == b).count();
        Some(Change::Edit {
            target,
            epoch: self.epoch,
            after: head.checked_sub(1).map(|before| self.characters[before].clone()),
            delete: self.characters[head..old.len() - tail].to_vec(),
            insert: new[head..new.len() - tail].iter().collect(),
        })
    }
}

/// Words on their way through the node's line.
#[derive(Clone)]
struct Going {
    local: u64,
    text: String,
    epoch: u64,
    files: Vec<fastctx_types::NoticeId>,
}

#[derive(Default)]
pub(super) struct Shared {
    /// The name of the watch that follows it: what a hold on a queued
    /// message is under.
    pub(super) watch: Option<String>,
    /// The input as its node last told it.
    pub(super) latest: Option<Composer>,
    base: Option<Base>,
    /// When the words were last changed here and not yet written.
    typed: Option<Instant>,
    /// A write of the words is on its way.
    writing: bool,
    /// Writes that failed in a row: after a few, the words stay here only.
    failed: u32,
    /// Sends, the first on its way and the rest behind it.
    going: VecDeque<Going>,
    /// The node cannot be followed so: words go as plain talk.
    off: bool,
}

/// What came back for the shared input.
pub(super) enum Came {
    /// The watch opened under `name`, or told the input again.
    Told {
        name: String,
        composer: Box<Composer>,
    },
    /// The node does not follow it for this conversation.
    Unfollowed,
    /// The typing may have rested.
    Pulse,
    Wrote {
        result: Result<(Base, Box<Updated>), String>,
    },
    Sent {
        result: Result<(String, Box<Updated>), SendFailure>,
        restored: Option<Box<Composer>>,
    },
}

pub(super) enum SendFailure {
    /// The words never reached the draft: they are still only here.
    Unwritten(String),
    /// The draft holds them, and was not sent.
    Unsent(String),
    /// The original send may have reached the host. Do not recreate its draft.
    Unconfirmed(String),
}

fn mutation(change: Change) -> Result<Mutation, String> {
    let operation = fastctx_client::composer::watch_id().map_err(|error| error.to_string())?;
    Ok(Mutation { operation, change })
}

impl Shared {
    pub(super) fn claimed(&self, id: &fastctx_types::NoticeId) -> bool {
        self.going.iter().any(|g| g.files.contains(id))
    }

    fn receive(&mut self, value: Composer) {
        if self.latest.as_ref().is_none_or(|current| value.revision >= current.revision) {
            self.latest = Some(value);
        }
    }
}

impl TalkPage {
    /// Whether the node's shared input is used: for a conversation the
    /// World holds, once its node told it.
    pub(super) fn shared_on(&self) -> bool {
        self.held_by_world && !self.shared.off && self.shared.latest.is_some()
    }

    /// What the page follows while it is in the stack.
    pub fn subs(&self, ctx: &Ctx, top: bool) -> Vec<Sub> {
        let mut subs: Vec<Sub> = self.goal_sub(ctx).into_iter().collect();
        subs.extend(self.beside_subs(ctx));
        if top && self.held_by_world && self.gone.is_none() {
            subs.extend(self.summary.following(ctx, &self.address, self.transcript.first_time()));
        }
        if !self.held_by_world || self.shared.off || self.gone.is_some() {
            return subs;
        }
        let (resident, machine) = self.target();
        subs.push(Sub::new(format!("composer:{}", self.round), move |world, tell| async move {
            loop {
                let Ok(name) = fastctx_client::composer::watch_id() else { return };
                match world.watch_composer(resident.clone(), Some(machine.clone()), name.clone()).await {
                    Ok((mut composing, first)) => {
                        if !tell.tell(Came::Told { name: name.clone(), composer: Box::new(first) }) {
                            return;
                        }
                        while let Ok(Some(next)) = composing.next().await {
                            if !tell.tell(Came::Told { name: name.clone(), composer: Box::new(next) }) {
                                return;
                            }
                        }
                    }
                    // A node that takes no such watch never will: the page
                    // is told once, and talks plainly.
                    Err(error) if error.is_refusal() => {
                        tell.tell(Came::Unfollowed);
                        return;
                    }
                    Err(_) => {}
                }
                tokio::time::sleep(Duration::from_secs(3)).await;
            }
        }));
        // While words typed here are not written yet, the page is told as
        // time passes, to write them once the typing rests.
        if top && self.shared.typed.is_some() {
            subs.push(Sub::new("composer-rest", |_, tell| async move {
                loop {
                    tokio::time::sleep(Duration::from_millis(350)).await;
                    if !tell.tell(Came::Pulse) {
                        return;
                    }
                }
            }));
        }
        subs
    }

    /// The words in the place to type changed.
    pub(super) fn typed(&mut self) {
        if self.shared_on() && self.editing.is_none() {
            self.shared.typed = Some(Instant::now());
        }
    }

    /// Writes the words to the shared draft where they differ from it.
    fn write_draft(&mut self) -> Option<Ask> {
        if self.shared.writing || !self.shared.going.is_empty() || self.editing.is_some() {
            return None;
        }
        let text = self.editor.text().to_string();
        let Some(change) = self.shared.base.as_ref().and_then(|base| base.edit(Target::Draft, &text)) else {
            self.shared.typed = None;
            return None;
        };
        // Words longer than the draft holds stay here until they are sent,
        // which hands them over as a file.
        if text.chars().count() > MAX_DOCUMENT_CHARACTERS {
            self.shared.typed = None;
            return None;
        }
        let mut projected = self.shared.base.clone()?;
        self.shared.writing = true;
        let (resident, machine) = self.target();
        Some(Ask::new(move |world| async move {
            let result = match mutation(change) {
                Ok(mutation) => {
                    projected.apply(&mutation, &text);
                    world
                        .update_composer(resident, Some(machine), mutation)
                        .await
                        .map(|reply| (projected, Box::new(reply)))
                        .map_err(|error| error.to_string())
                }
                Err(why) => Err(why),
            };
            Came::Wrote { result }
        }))
    }

    /// Before the page is left: what was typed is written, so it is there
    /// on every device.
    pub(super) fn leave_draft(&mut self) -> Option<Ask> {
        if !self.shared_on() || self.shared.typed.is_none() {
            return None;
        }
        self.write_draft()
    }

    pub(super) fn sending_files(&self) -> bool {
        self.shared.latest.as_ref().is_some_and(|c| !c.draft.uploads.is_empty())
    }

    pub(super) fn has_attachments(&self) -> bool {
        self.shared
            .latest
            .as_ref()
            .is_some_and(|c| c.draft.attachments.iter().any(|file| !self.shared.claimed(&file.id)))
    }

    pub(super) fn send_shared(&mut self, text: String) -> Act {
        let Some(base) = &self.shared.base else { return Act::Stay };
        let epoch = self.shared.going.back().map_or(base.epoch, |previous| previous.epoch.saturating_add(1));
        let files = self
            .shared
            .latest
            .iter()
            .flat_map(|c| &c.draft.attachments)
            .filter(|file| !self.shared.claimed(&file.id))
            .map(|file| file.id.clone())
            .collect();
        self.top = None;
        self.shared.typed = None;
        let local = self.transcript.sending(text.clone(), self.here.clone());
        self.shared.going.push_back(Going { local, text, epoch, files });
        if self.shared.going.len() > 1 || self.shared.writing {
            return Act::Stay;
        }
        self.send_next().map_or(Act::Stay, Act::Ask)
    }

    fn send_next(&mut self) -> Option<Ask> {
        let going = self.shared.going.front()?.clone();
        let base = self.shared.base.clone()?;
        let (resident, machine) = self.target();
        Some(Ask::new(move |world| async move {
            let result = if base.epoch == going.epoch {
                capture::send(&world, resident.clone(), machine.clone(), base, going).await
            } else {
                Err(SendFailure::Unsent("this draft was already sent".into()))
            };
            let restored = if matches!(result, Err(SendFailure::Unsent(_))) {
                world
                    .composer(resident, Some(machine), fastctx_types::composer::Request::Read)
                    .await
                    .ok()
                    .map(|v| Box::new(v.composer))
            } else {
                None
            };
            Came::Sent { result, restored }
        }))
    }

    /// The node told its input: the draft is taken where nothing typed
    /// here waits to be written.
    fn told(&mut self, composer: Composer) {
        let newer = self.shared.latest.as_ref().is_none_or(|latest| composer.revision >= latest.revision);
        if !newer {
            return;
        }
        let draft = composer.draft.clone();
        self.shared.latest = Some(composer);
        if self.shared.writing || !self.shared.going.is_empty() || self.editing.is_some() {
            return;
        }
        match &self.shared.base {
            // The first telling: the draft is taken, unless words were
            // typed before it came, which are then written to it.
            None => {
                if self.editor.is_empty() {
                    self.editor.set(&draft.text);
                } else if self.editor.text() != draft.text {
                    self.shared.typed = Some(Instant::now());
                    self.shared.base = Some(Base::empty(draft.epoch));
                    return;
                }
                self.shared.base = Some(Base::of(&draft));
            }
            // Nothing typed here differs from the draft as it was: it is
            // the draft as it is now.
            Some(base) if base.text == self.editor.text() => {
                if draft.text != base.text {
                    self.editor.set(&draft.text);
                }
                self.shared.base = Some(Base::of(&draft));
            }
            // The draft these words were typed into was sent from
            // elsewhere: they are written into the one that follows it.
            Some(base) if base.epoch != draft.epoch => {
                self.shared.base = Some(Base::empty(draft.epoch));
                self.shared.typed = None;
            }
            Some(_) => {}
        }
    }

    pub(super) fn shared_came(&mut self, ctx: &Ctx, came: Came) -> Act {
        match came {
            Came::Told { name, composer } => {
                self.shared.watch = Some(name);
                self.told(*composer);
            }
            Came::Unfollowed => self.shared.off = true,
            Came::Pulse => {
                if self.shared.typed.is_some_and(|typed| typed.elapsed() >= REST)
                    && let Some(ask) = self.write_draft()
                {
                    return Act::Ask(ask);
                }
            }
            Came::Wrote { result } => {
                self.shared.writing = false;
                match result {
                    Ok((projected, updated)) => {
                        self.shared.failed = 0;
                        self.shared.receive(updated.composer);
                        if self.shared.going.is_empty()
                            && self.editing.is_none()
                            && self.editor.text() == projected.text
                        {
                            let draft = &self.shared.latest.as_ref().expect("composer received").draft;
                            if draft.text != projected.text {
                                self.editor.set(&draft.text);
                            }
                            self.shared.typed = None;
                            self.shared.base = Some(Base::of(draft));
                        } else {
                            self.shared.base = Some(projected);
                        }
                    }
                    Err(why) => {
                        self.shared.failed += 1;
                        if self.shared.failed >= 3 {
                            self.shared.typed = None;
                            self.note = Some(wrong(ctx, crate::problem::said(&ctx.words, &why)));
                        }
                    }
                }
                if !self.shared.going.is_empty() {
                    return self.send_next().map_or(Act::Stay, Act::Ask);
                }
            }
            Came::Sent { result, restored } => {
                let Some(Going { local, text, .. }) = self.shared.going.pop_front() else { return Act::Stay };
                if let Some(view) = restored {
                    self.shared.receive(*view);
                }
                match result {
                    Ok((said, updated)) => {
                        let Updated { composer, landed, delivery } = *updated;
                        self.shared.receive(composer);
                        if let Some(landed) = landed {
                            self.transcript.resaid(local, said, delivery);
                            if self.stands(&landed) {
                                self.transcript.landed(local, landed, self.address.machine.clone());
                            }
                        } else {
                            self.transcript.unsend(local);
                        }
                        let draft = &self.shared.latest.as_ref().expect("composer received").draft;
                        if self.shared.going.is_empty() && self.editor.is_empty() && self.editing.is_none() {
                            self.editor.set(&draft.text);
                            self.shared.base = Some(Base::of(draft));
                        } else {
                            self.shared.base = Some(Base::empty(draft.epoch));
                            if self.editing.is_none() && !self.editor.is_empty() {
                                self.shared.typed = Some(Instant::now());
                            }
                        }
                    }
                    Err(problem) => {
                        let mut unsent = Vec::new();
                        let note = match problem {
                            SendFailure::Unconfirmed(why) => {
                                self.transcript.landed(
                                    local,
                                    fastctx_types::residents::Landed::Uncertain { why },
                                    self.address.machine.clone(),
                                );
                                ctx.words.landing_unknown().to_string()
                            }
                            SendFailure::Unwritten(why) => {
                                self.transcript.unsend(local);
                                unsent.push(text);
                                ctx.words.talk_not_done(&crate::problem::said(&ctx.words, &why))
                            }
                            SendFailure::Unsent(why) => {
                                self.transcript.unsend(local);
                                if let Some(view) = &self.shared.latest {
                                    self.shared.base = Some(Base::of(&view.draft));
                                    if !view.draft.text.is_empty() {
                                        unsent.push(view.draft.text.clone());
                                    }
                                }
                                ctx.words.talk_not_done(&crate::problem::said(&ctx.words, &why))
                            }
                        };
                        // A later send belongs to the next epoch. Never submit
                        // it against this failed or still uncertain draft.
                        for queued in self.shared.going.drain(..) {
                            self.transcript.unsend(queued.local);
                            unsent.push(queued.text);
                        }
                        if !unsent.is_empty() {
                            if !self.editor.is_empty() {
                                unsent.push(self.editor.text().to_owned());
                            }
                            self.editor.set(&unsent.join("\n"));
                        }
                        self.shared.typed = None;
                        self.note = Some(wrong(ctx, note));
                    }
                }
                if !self.shared.going.is_empty() {
                    return self.send_next().map_or(Act::Stay, Act::Ask);
                }
            }
        }
        Act::Stay
    }
}
