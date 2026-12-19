//! Files that go with the words: attached to the conversation's shared
//! draft from a path on the computer this interface runs on, or as the
//! picture on its clipboard, listed over the place to type until the words
//! are sent, and taken off again. A path pasted whole is offered as an
//! attachment rather than as words.

use std::path::{Path, PathBuf};

use crossterm::event::KeyEvent;
use fastctx_client::World;
use fastctx_types::access::Written;
use fastctx_types::composer::{Change, Target, UploadScope};
use fastctx_types::{NoticeId, ResidentId};
use ratatui::text::{Line, Span};

use super::TalkPage;
use super::menu::Over;
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::clipboard::{self, Clipped};
use crate::kit::fields::{Field, Form, Formed};
use crate::kit::panel::{Answer, Chose, Confirm, Item, Menu};
use crate::pages::{quiet, wrong};
use crate::places::stored;
use crate::text;
use crate::view::Ask;
use crate::words::Words;

/// What came of attaching a file.
pub(super) enum Attached {
    /// The file of this name is attached.
    Done(String),
    Library(Box<Result<Menu<stored::Original>, String>>),
    /// It is not: what went wrong, as it is said.
    Wrong(String),
    /// The clipboard gave nothing to attach: why, as it is said.
    Nothing(String),
}

/// Sends the file at `path` to the draft of `resident`, by way of `node`
/// where it lives on another machine; answers its name.
async fn upload(
    world: &World,
    resident: ResidentId,
    node: Option<Written>,
    epoch: u64,
    path: &Path,
) -> Result<String, String> {
    let file = fastctx_client::attachments::describe(path).await.map_err(|error| error.to_string())?;
    let source = tokio::fs::File::open(path).await.map_err(|error| error.to_string())?;
    let operation = fastctx_client::composer::watch_id().map_err(|error| error.to_string())?;
    let scope = UploadScope { operation, target: Target::Draft, epoch };
    let name = file.name.clone();
    let uploaded =
        world.upload_composer(resident, node, file, scope, source).await.map_err(|error| error.to_string())?;
    // The bytes kept is not yet the file attached: the draft may have gone
    // meanwhile.
    uploaded.updated.map(|_| name).map_err(|failure| failure.message)
}

/// What came of sending a file, as it is said.
fn said(words: Words, sent: Result<String, String>) -> Attached {
    match sent {
        Ok(name) => Attached::Done(name),
        Err(why) => Attached::Wrong(words.talk_not_done(&crate::problem::said(&words, &why))),
    }
}

/// A path as typed or pasted, where it names a file there is: quotes a
/// terminal puts around a dropped path are taken off, and `~` is the
/// user's own directory.
pub(crate) fn file_named(typed: &str) -> Option<PathBuf> {
    let typed = typed.trim();
    if typed.is_empty() || typed.contains('\n') {
        return None;
    }
    let bare = typed
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .or_else(|| typed.strip_prefix('\'').and_then(|rest| rest.strip_suffix('\'')))
        .unwrap_or(typed);
    let path = match bare.strip_prefix("~/").or_else(|| bare.strip_prefix("~\\")) {
        Some(rest) => std::env::home_dir()?.join(rest),
        None => PathBuf::from(bare),
    };
    (path.is_absolute() && path.is_file()).then_some(path)
}

impl TalkPage {
    /// The files attached to the draft, and those still arriving, as a line
    /// over the place to type; none where there are none.
    pub(super) fn attached_line(&self, ctx: &Ctx) -> Option<Line<'static>> {
        let look = &ctx.look;
        let words = &ctx.words;
        let draft = &self.shared.latest.as_ref()?.draft;
        if !self.has_attachments() && draft.uploads.is_empty() {
            return None;
        }
        let mut spans = vec![Span::styled(format!("{}  ", words.attach_title()), look.text(Role::Faint))];
        for attachment in draft.attachments.iter().filter(|file| !self.shared.claimed(&file.id)) {
            spans.push(Span::styled(attachment.file.name.clone(), look.text(Role::Muted)));
            spans.push(Span::styled(format!(" {}   ", text::size(attachment.file.size)), look.text(Role::Faint)));
        }
        for upload in &draft.uploads {
            spans.push(Span::styled(upload.file.name.clone(), look.text(Role::Muted)));
            let state = match &upload.error {
                Some(error) => Span::styled(format!(" {}   ", text::first_line(error)), look.text(Role::Wrong)),
                None => Span::styled(format!(" {}   ", words.attach_arriving()), look.text(Role::Faint)),
            };
            spans.push(state);
        }
        Some(Line::from(spans))
    }

    /// Asks for the file to attach.
    pub(super) fn ask_attach(&mut self, ctx: &Ctx) {
        let words = &ctx.words;
        if !self.shared_on() {
            self.note = Some(quiet(ctx, words.attach_not_here()));
            return;
        }
        let fields = vec![Field::text("path", words.attach_path(), "").needed().hint(words.attach_path_hint())];
        self.over = Some(Over::Attach(Form::new(words.attach_add(), words.attach_go(), fields)));
    }

    /// Where the file is sent from here: the conversation's own node, where
    /// it lives on another machine.
    fn upload_node(&self) -> Option<Written> {
        (self.here.as_ref() != Some(&self.address.machine)).then(|| Written::from(&self.address.machine))
    }

    /// Attaches the file at `path` to the draft as it stands.
    pub(super) fn attach_file(&mut self, ctx: &Ctx, path: PathBuf) -> Act {
        let Some(epoch) = self.shared.latest.as_ref().map(|composer| composer.draft.epoch) else {
            return Act::Stay;
        };
        let words = ctx.words;
        self.note = Some(quiet(ctx, words.attach_sending(&name_of(&path))));
        let (resident, node) = (self.address.resident.clone(), self.upload_node());
        Act::Ask(Ask::new(move |world| async move { said(words, upload(&world, resident, node, epoch, &path).await) }))
    }

    /// Attaches the picture on the clipboard of the computer this interface
    /// runs on.
    pub(super) fn attach_clipboard(&mut self, ctx: &Ctx) -> Act {
        let words = ctx.words;
        if !self.shared_on() {
            self.note = Some(quiet(ctx, words.attach_not_here()));
            return Act::Stay;
        }
        let Some(epoch) = self.shared.latest.as_ref().map(|composer| composer.draft.epoch) else {
            return Act::Stay;
        };
        let (resident, node) = (self.address.resident.clone(), self.upload_node());
        Act::Ask(Ask::new(move |world| async move {
            let clipped = tokio::task::spawn_blocking(clipboard::picture)
                .await
                .unwrap_or_else(|error| Clipped::Not(error.to_string()));
            let path = match clipped {
                Clipped::Picture(path) => path,
                Clipped::Nothing => return Attached::Nothing(words.clip_no_picture().to_string()),
                Clipped::Remote => return Attached::Nothing(words.clip_remote().to_string()),
                Clipped::Not(why) => return Attached::Wrong(words.clip_not(&why)),
            };
            let sent = upload(&world, resident, node, epoch, &path).await;
            clipboard::forget(&path);
            said(words, sent)
        }))
    }

    pub(super) fn pick_stored(&mut self, ctx: &Ctx) -> Act {
        let Some(account) = stored::account(ctx, &self.address) else { return Act::Stay };
        let words = ctx.words;
        self.note = Some(quiet(ctx, words.lines_reading()));
        Act::Ask(Ask::new(move |world| async move {
            Attached::Library(Box::new(stored::picker(&world, account, words).await))
        }))
    }

    pub(super) fn attached(&mut self, ctx: &Ctx, attached: Attached) -> Act {
        self.note = Some(match attached {
            Attached::Library(result) => match *result {
                Ok(menu) => {
                    if self.over.is_none() && self.shared_on() {
                        self.over = Some(Over::Stored(menu));
                    }
                    self.note = None;
                    return Act::Stay;
                }
                Err(why) => wrong(ctx, crate::problem::said(&ctx.words, &why)),
            },
            Attached::Done(name) => quiet(ctx, ctx.words.attach_done(&name)),
            Attached::Wrong(said) => wrong(ctx, said),
            Attached::Nothing(said) => quiet(ctx, said),
        });
        Act::Stay
    }

    /// The files attached, to take one off.
    pub(super) fn ask_detach(&mut self, ctx: &Ctx) {
        let words = &ctx.words;
        let Some(draft) = self.shared.latest.as_ref().map(|composer| &composer.draft) else { return };
        let mut items: Vec<Item<NoticeId>> = draft
            .attachments
            .iter()
            .map(|attachment| {
                Item::new(attachment.file.name.clone(), attachment.id.clone()).about(text::size(attachment.file.size))
            })
            .collect();
        items.extend(
            draft
                .uploads
                .iter()
                .map(|upload| Item::new(upload.file.name.clone(), upload.id.clone()).about(words.attach_arriving())),
        );
        if items.is_empty() {
            self.note = Some(quiet(ctx, words.attach_none()));
            return;
        }
        self.over = Some(Over::Detach(Menu::new(words.attach_remove(), items)));
    }

    /// A key while a panel of the attachments is open.
    pub(super) fn attach_key(&mut self, ctx: &Ctx, key: &KeyEvent) -> Act {
        let words = &ctx.words;
        match &mut self.over {
            Some(Over::Stored(menu)) => match menu.key(key) {
                Chose::Nothing => {}
                Chose::Left => self.over = None,
                Chose::Took(file) => {
                    self.over = None;
                    let Some(epoch) = self.shared.latest.as_ref().map(|c| c.draft.epoch) else { return Act::Stay };
                    let address = self.address.clone();
                    let words = *words;
                    self.note = Some(quiet(ctx, words.attach_sending(file.name())));
                    return Act::Ask(Ask::new(move |world| async move {
                        let sent = async {
                            let operation = fastctx_client::composer::watch_id().map_err(|e| e.to_string())?;
                            let scope = UploadScope { operation, target: Target::Draft, epoch };
                            let target =
                                fastctx_types::attachments::UploadTarget::Resident { resident: address.resident };
                            let receipt = fastctx_client::storage::attach(
                                &world,
                                &file.view,
                                &file.entry,
                                address.machine,
                                target,
                                Some(scope),
                            )
                            .await
                            .map_err(|e| e.to_string())?;
                            Ok(receipt.file.name)
                        }
                        .await;
                        said(words, sent)
                    }));
                }
            },
            Some(Over::Attach(form)) => match form.key(ctx, key) {
                Formed::Nothing => {}
                Formed::Left => self.over = None,
                Formed::Send => match file_named(&form.text("path")) {
                    Some(path) => {
                        self.over = None;
                        return self.attach_file(ctx, path);
                    }
                    None => form.wrong("path", words.attach_no_file()),
                },
            },
            Some(Over::Detach(menu)) => match menu.key(key) {
                Chose::Nothing => {}
                Chose::Left => self.over = None,
                Chose::Took(attachment) => {
                    self.over = None;
                    let Some(draft) = self.shared.latest.as_ref().map(|composer| &composer.draft) else {
                        return Act::Stay;
                    };
                    // What was said of it attaching no longer holds.
                    let named = draft.attachments.iter().find(|one| one.id == attachment).map(|one| &one.file.name);
                    let named = named
                        .or_else(|| draft.uploads.iter().find(|one| one.id == attachment).map(|one| &one.file.name));
                    self.note = named.map(|name| quiet(ctx, words.attach_removed(name)));
                    let epoch = draft.epoch;
                    return self.queue_change(Change::Detach { target: Target::Draft, epoch, attachment });
                }
            },
            Some(Over::Pasted(confirm, path)) => match confirm.key(key) {
                Answer::Nothing => {}
                // Not a file to attach: the path is words.
                Answer::Left => {
                    let typed = path.display().to_string();
                    self.over = None;
                    self.editor.insert(&typed);
                    self.typed();
                }
                Answer::Go => {
                    let path = path.clone();
                    self.over = None;
                    return self.attach_file(ctx, path);
                }
            },
            _ => {}
        }
        Act::Stay
    }

    /// Words pasted are a file's path whole: asked whether the file goes
    /// with the words. False where they are words.
    pub(super) fn pasted_file(&mut self, ctx: &Ctx, pasted: &str) -> bool {
        let words = &ctx.words;
        if !self.shared_on() {
            return false;
        }
        let Some(path) = file_named(pasted) else { return false };
        let confirm =
            Confirm::new(words.attach_pasted_title(&name_of(&path)), path.display().to_string(), words.attach_go());
        self.over = Some(Over::Pasted(confirm, path));
        true
    }
}

fn name_of(path: &Path) -> String {
    path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
}
