//! Files that go with the words: attached to the conversation's shared
//! draft from a path on the computer this interface runs on, listed over
//! the place to type until the words are sent, and taken off again. A
//! path pasted whole is offered as an attachment rather than as words.

use std::path::{Path, PathBuf};

use crossterm::event::KeyEvent;
use fastctx_types::NoticeId;
use fastctx_types::composer::{Change, Target, UploadScope};
use ratatui::text::{Line, Span};

use super::TalkPage;
use super::menu::Over;
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::fields::{Field, Form, Formed};
use crate::kit::panel::{Answer, Chose, Confirm, Item, Menu};
use crate::pages::{quiet, wrong};
use crate::text;
use crate::view::Ask;

/// What came of attaching a file.
pub(super) struct Attached(Result<String, String>);

/// A path as typed or pasted, where it names a file there is: quotes a
/// terminal puts around a dropped path are taken off, and `~` is the
/// user's own directory.
pub(super) fn file_named(typed: &str) -> Option<PathBuf> {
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
        if draft.attachments.is_empty() && draft.uploads.is_empty() {
            return None;
        }
        let mut spans = vec![Span::styled(format!("{}  ", words.attach_title()), look.text(Role::Faint))];
        for attachment in &draft.attachments {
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

    /// Attaches the file at `path` to the draft as it stands.
    pub(super) fn attach_file(&mut self, ctx: &Ctx, path: PathBuf) -> Act {
        let Some(epoch) = self.shared.latest.as_ref().map(|composer| composer.draft.epoch) else {
            return Act::Stay;
        };
        self.note = Some(quiet(ctx, ctx.words.attach_sending(&name_of(&path))));
        let (resident, machine) = self.target();
        // A conversation on another machine is sent the file from here.
        let node = (self.here.as_ref() != Some(&self.address.machine)).then_some(machine);
        Act::Ask(Ask::new(move |world| async move {
            let attached = async {
                let file = fastctx_client::attachments::describe(&path).await.map_err(|error| error.to_string())?;
                let source = tokio::fs::File::open(&path).await.map_err(|error| error.to_string())?;
                let operation = fastctx_client::composer::watch_id().map_err(|error| error.to_string())?;
                let scope = UploadScope { operation, target: Target::Draft, epoch };
                let name = file.name.clone();
                let uploaded = world
                    .upload_composer(resident, node, file, scope, source)
                    .await
                    .map_err(|error| error.to_string())?;
                // The bytes kept is not yet the file attached: the draft may
                // have gone meanwhile.
                uploaded.updated.map(|_| name).map_err(|failure| failure.message)
            }
            .await;
            Attached(attached)
        }))
    }

    pub(super) fn attached(&mut self, ctx: &Ctx, attached: Attached) -> Act {
        let words = &ctx.words;
        match attached.0 {
            Ok(name) => self.note = Some(quiet(ctx, words.attach_done(&name))),
            Err(why) => self.note = Some(wrong(ctx, words.talk_not_done(&text::first_line(&why)))),
        }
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
                    let Some(epoch) = self.shared.latest.as_ref().map(|composer| composer.draft.epoch) else {
                        return Act::Stay;
                    };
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
