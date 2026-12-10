//! The conversation's input as its node keeps it for every device (the
//! shared composer): the words being typed, which this page takes as it
//! opens and writes back once the typing rests, and the send, which goes
//! through the node's own line: straight in while the agent is idle, behind
//! the words that wait while it works.
//!
//! The words are written as edits to the characters the node named, so
//! what another device typed meanwhile is kept, not written over. A send
//! takes the draft as the node holds it for that epoch. Where the node
//! cannot be followed so, words go as plain talk, as they did before.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use fastctx_types::composer::{
    Change, CharacterId, Composer, Draft, MAX_DOCUMENT_CHARACTERS, Mutation, Target, Updated,
};

use super::TalkPage;
use crate::app::{Act, Ctx};
use crate::pages::wrong;
use crate::text;
use crate::view::{Ask, Sub};

/// How long the typing rests before the words are written to the draft.
const REST: Duration = Duration::from_millis(700);

/// A draft as the words typed here were last matched with it.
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
struct Going {
    /// The words as the conversation shows them sending.
    local: u64,
    text: String,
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
        text: String,
        result: Result<Box<Updated>, String>,
    },
    Sent {
        local: u64,
        text: String,
        result: Result<Box<Updated>, Unsent>,
    },
}

pub(super) enum Unsent {
    /// The words never reached the draft: they are still only here.
    Unwritten(String),
    /// The draft holds them, and was not sent.
    Unsent(String),
}

fn mutation(change: Change) -> Result<Mutation, String> {
    let operation = fastctx_client::composer::watch_id().map_err(|error| error.to_string())?;
    Ok(Mutation { operation, change })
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
        self.shared.writing = true;
        let (resident, machine) = self.target();
        Some(Ask::new(move |world| async move {
            let result = match mutation(change) {
                Ok(mutation) => world
                    .update_composer(resident, Some(machine), mutation)
                    .await
                    .map(Box::new)
                    .map_err(|error| error.to_string()),
                Err(why) => Err(why),
            };
            Came::Wrote { text, result }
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

    /// Whether `text` goes through the node's line: the node is followed,
    /// and the words fit a draft.
    pub(super) fn sends_shared(&self, text: &str) -> bool {
        self.shared_on() && text.chars().count() <= MAX_DOCUMENT_CHARACTERS
    }

    /// Sends `text` through the node's line: shown on its way at once, and
    /// sent once those sent before it were.
    pub(super) fn send_shared(&mut self, text: String) -> Act {
        self.top = None;
        self.shared.typed = None;
        let local = self.transcript.sending(text.clone(), self.here.clone());
        self.shared.going.push_back(Going { local, text });
        if self.shared.going.len() > 1 || self.shared.writing {
            return Act::Stay;
        }
        self.send_next().map_or(Act::Stay, Act::Ask)
    }

    /// Sends the first of the words on their way: written to the draft as
    /// it stands, then the draft sent.
    fn send_next(&mut self) -> Option<Ask> {
        let going = self.shared.going.front()?;
        let (local, text) = (going.local, going.text.clone());
        let base = self.shared.base.as_ref()?;
        let (epoch, edit) = (base.epoch, base.edit(Target::Draft, &text));
        let (resident, machine) = self.target();
        Some(Ask::new(move |world| async move {
            let result = async {
                let mut epoch = epoch;
                if let Some(change) = edit {
                    let written = world
                        .update_composer(
                            resident.clone(),
                            Some(machine.clone()),
                            mutation(change).map_err(Unsent::Unwritten)?,
                        )
                        .await
                        .map_err(|error| Unsent::Unwritten(error.to_string()))?;
                    epoch = written.composer.draft.epoch;
                }
                world
                    .update_composer(resident, Some(machine), mutation(Change::Send { epoch }).map_err(Unsent::Unsent)?)
                    .await
                    .map(Box::new)
                    .map_err(|error| Unsent::Unsent(error.to_string()))
            }
            .await;
            Came::Sent { local, text, result }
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
            Some(base) if base.epoch != draft.epoch => self.shared.base = Some(Base::of(&draft)),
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
            Came::Wrote { text, result } => {
                self.shared.writing = false;
                match result {
                    Ok(updated) => {
                        self.shared.failed = 0;
                        let draft = updated.composer.draft.clone();
                        if self.shared.latest.as_ref().is_none_or(|latest| updated.composer.revision >= latest.revision)
                        {
                            self.shared.latest = Some(updated.composer);
                        }
                        // The words as they were written are the draft as
                        // it came back, with what others typed merged in.
                        if self.editor.text() == text {
                            if draft.text != text {
                                self.editor.set(&draft.text);
                            }
                            self.shared.typed = None;
                        }
                        self.shared.base = Some(Base::of(&draft));
                    }
                    Err(_) => {
                        // The draft moved on under the words: they are
                        // matched with it as it is now and written again,
                        // a few times at most.
                        self.shared.failed += 1;
                        if let Some(latest) = &self.shared.latest {
                            self.shared.base = Some(Base::of(&latest.draft));
                        }
                        if self.shared.failed >= 3 {
                            self.shared.typed = None;
                        }
                    }
                }
                // Words sent meanwhile waited for the write.
                if !self.shared.going.is_empty() {
                    return self.send_next().map_or(Act::Stay, Act::Ask);
                }
            }
            Came::Sent { local, text, result } => {
                self.shared.going.pop_front();
                match result {
                    Ok(updated) => {
                        let Updated { composer, landed, .. } = *updated;
                        self.shared.base = Some(Base::of(&composer.draft));
                        if self.shared.latest.as_ref().is_none_or(|latest| composer.revision >= latest.revision) {
                            self.shared.latest = Some(composer);
                        }
                        match landed {
                            Some(landed) if self.stands(&landed) => {
                                self.transcript.landed(local, landed, self.address.machine.clone());
                            }
                            Some(_) => {}
                            // They wait in the line, where they are shown.
                            None => self.transcript.unsend(local),
                        }
                        // What was typed since is written to the new draft.
                        if !self.editor.is_empty() {
                            self.shared.typed = Some(Instant::now());
                        }
                    }
                    Err(unsent) => {
                        self.transcript.unsend(local);
                        let why = match unsent {
                            Unsent::Unwritten(why) => {
                                // Never in the draft: back where they were
                                // typed, where nothing else is.
                                if self.editor.is_empty() {
                                    self.editor.set(&text);
                                    self.shared.typed = Some(Instant::now());
                                }
                                why
                            }
                            // In the draft still: its node tells them back.
                            Unsent::Unsent(why) => why,
                        };
                        if let Some(latest) = &self.shared.latest {
                            self.shared.base = Some(Base::of(&latest.draft));
                        }
                        self.note = Some(wrong(ctx, ctx.words.talk_not_done(&text::first_line(&why))));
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
