//! What is done to a conversation as a whole, from its menu (`.` while it
//! is read back, or the palette): it is named, shown in full or as what was
//! said alone, moved into a project or out of it, archived and brought
//! back, deleted, written out as Markdown, and told how to compact once it
//! has been idle a while.

use std::path::{Path, PathBuf};

use crossterm::event::KeyEvent;
use fastctx_client::Conversation;
use fastctx_types::access::Written;
use fastctx_types::logins::idle::{AFTER_MINUTES_LEAST, AFTER_MINUTES_MOST, IdleChoice, MIN_TOKENS_MOST};
use fastctx_types::management::{Forgetting, Managed, Management, ManagementOutcome};
use fastctx_types::residents::Activity;
use fastctx_types::session::control::{Control, Controlled};
use fastctx_types::{ResidentId, TownName};
use ratatui::Frame;
use ratatui::layout::Rect;

use super::slash::After;
use super::{TalkPage, Watching};
use crate::app::{Act, Ctx};
use crate::kit::copy::{Copied, copy};
use crate::kit::fields::{Field, Form, Formed};
use crate::kit::panel::{Answer, Chose, Confirm, Item, Menu};
use crate::pages::{Page, quiet, wrong};
use crate::text;
use crate::view::{Ask, Offer};

/// What lies over the conversation: its menu, or what a choice of it asks.
pub(super) enum Over {
    Menu(Menu<&'static str>),
    Rename(Form),
    Move(Menu<Option<TownName>>),
    Archive(Confirm),
    Delete(Confirm),
    Export(Form),
    Idle(Form),
    Model(Menu<String>),
    /// The efforts of the model named, or of the one chosen now.
    Effort(Option<String>, Menu<String>),
    Speed(Menu<String>),
    /// A turn and those after it are taken back, after being asked: the
    /// turn, and what follows.
    Rewind(Confirm, String, Option<After>),
    /// A request of the host's, by its reply address, with what it offers.
    Ask(String, Menu<super::asks::Chosen>),
    /// The form a request asks for.
    AskForm(String, Form, Vec<crate::asks::Field>),
    /// What should change in a plan kept planning: the decision it goes with.
    AskNote(String, usize, Form),
    /// The file to attach is asked for.
    Attach(Form),
    /// One of the files attached is taken off.
    Detach(Menu<fastctx_types::NoticeId>),
    /// A path pasted whole: whether its file goes with the words.
    Pasted(Confirm, PathBuf),
    /// Something said, to be read and closed: what a turn took.
    Told(Menu<()>),
    /// The files or pictures of an item, one to be looked at.
    Look(Menu<usize>, Vec<crate::places::file::Thing>),
}

/// What came back of something the menu asked for.
pub(super) enum Came {
    Renamed(Result<Controlled, String>),
    Managed {
        did: Did,
        result: Result<Managed, String>,
    },
    Forgotten(Result<Forgetting, String>),
    Exported(Result<PathBuf, Unwritten>),
    /// The conversation as Markdown, to be copied.
    Markdown(Result<String, String>),
}

/// What was asked of the conversation's place among the others.
pub(super) enum Did {
    Archived,
    Restored,
    Moved(Option<TownName>),
    Idle(IdleChoice),
}

/// Why the Markdown was not written.
pub(super) enum Unwritten {
    /// A file is there already, and is not written over.
    Exists,
    Failed(String),
}

impl TalkPage {
    /// The conversation as the World is asked about it.
    pub(super) fn target(&self) -> (ResidentId, Written) {
        (self.address.resident.clone(), Written::from(&self.address.machine))
    }

    /// The name it goes by: the one its host gave it, else its id.
    pub(super) fn named(&self) -> String {
        match self.transcript.title() {
            Some(title) if !title.trim().is_empty() => text::first_line(title),
            _ => self.address.resident.to_string(),
        }
    }

    pub(super) fn busy(&self) -> bool {
        matches!(self.state, Some((Activity::Busy, _)))
    }

    /// Whether it is one the World compacts once idle: one it holds, of a
    /// host that compacts.
    fn compacts(&self) -> bool {
        (self.held_by_world || self.native) && matches!(self.agent.as_str(), "claude" | "codex")
    }

    /// What can be done to the conversation, each by the name its choice
    /// goes by.
    fn choices(&self, ctx: &Ctx) -> Vec<Item<&'static str>> {
        let words = &ctx.words;
        let view = if self.transcript.said_only() { words.talk_view_steps() } else { words.talk_view_said() };
        let mut items = vec![Item::new(words.talk_rename(), "rename").key('r'), Item::new(view, "view").key('v')];
        if self.gone.is_none() && self.held_by_world {
            items.push(Item::new(words.model_title(), "model").key('o').about(self.model_said(ctx)));
            items.push(Item::new(words.model_effort(), "effort").key('h'));
            items.push(Item::new(words.model_speed(), "speed").key('s'));
            items.push(Item::new(words.slash_compact(), "compact").key('K'));
            items.push(Item::new(words.slash_fork(), "fork").key('f'));
        }
        if self.gone.is_none() && self.shared_on() {
            items.push(Item::new(words.attach_add(), "attach-file").key('u'));
            items.push(Item::new(words.clip_picture(), "attach-picture").key('U').about("Ctrl+V  Alt+V"));
            let draft = self.shared.latest.as_ref().map(|composer| &composer.draft);
            if draft.is_some_and(|draft| !draft.attachments.is_empty() || !draft.uploads.is_empty()) {
                items.push(Item::new(words.attach_remove(), "detach-file").key('x'));
            }
        }
        // What stands beside it, each a page of its own.
        items.push(Item::new(words.viewer_find(), "find").key('z'));
        items.push(Item::new(words.plan_title(), "plan").key('p'));
        items.push(Item::new(words.goal_title(), "goal").key('g'));
        items.push(Item::new(words.running_title(), "running").key('J'));
        items.push(Item::new(words.team_title(), "team").key('w'));
        items.push(Item::new(words.files_title(), "files").key('l'));
        items.push(Item::new(words.where_title(), "where").key('q'));
        items.push(Item::new(words.usage_title(), "usage").key('y'));
        if crate::places::notes::offered(ctx) {
            items.push(Item::new(words.notes(), "notes").key('b'));
        }
        if self.gone.is_none() {
            items.push(Item::new(words.talk_move(), "move").key('m').about(self.project.clone().unwrap_or_default()));
            if self.compacts() {
                items.push(Item::new(words.talk_idle(), "idle").key('i').about(self.idle_said(ctx)));
            }
        }
        items.push(Item::new(words.talk_export(), "export").key('e'));
        items.push(Item::new(words.talk_copy_markdown(), "copy-markdown").key('c'));
        items.push(
            Item::new(words.talk_copy_id(), "copy-id")
                .key('n')
                .about(format!("{}@{}", self.address.resident, self.address.machine)),
        );
        if self.gone.is_some() {
            // Deleted, it is only read and kept as text.
            return items.into_iter().filter(|item| item.value != "rename").collect();
        }
        if self.held_by_world && self.here.as_ref() == Some(&self.address.machine) {
            items.push(Item::new(words.talk_open_own(&words.agent(&self.agent)), "attach").key('t'));
        }
        items.push(if self.archived {
            Item::new(words.talk_restore(), "restore").key('a')
        } else {
            Item::new(words.talk_archive(), "archive").key('a')
        });
        items.push(Item::new(words.talk_delete(), "delete").key('d').grave());
        items
    }

    /// The conversation as the pages beside it know it: the way that leads
    /// to it, and where it is.
    pub(super) fn beside(&self, ctx: &Ctx) -> crate::places::side::Of {
        let mut crumbs = vec![ctx.words.world().to_string()];
        crumbs.extend(self.project.clone());
        crumbs.push(crate::who::name(ctx, &self.agent, &self.address.machine));
        crate::places::side::Of { crumbs, address: self.address.clone() }
    }

    /// How it compacts once idle, in a few words.
    fn idle_said(&self, ctx: &Ctx) -> String {
        let words = &ctx.words;
        match self.idle.on {
            None if self.idle.is_empty() => words.talk_idle_follow().to_string(),
            None => words.talk_idle_custom().to_string(),
            Some(true) => words.kit_on().to_string(),
            Some(false) => words.kit_off().to_string(),
        }
    }

    /// The menu opens.
    pub(super) fn open_menu(&mut self, ctx: &Ctx) {
        self.over = Some(Over::Menu(Menu::new(self.named(), self.choices(ctx))));
    }

    /// What the palette lists of this page.
    pub fn menu(&self, ctx: &Ctx) -> Vec<Offer> {
        self.choices(ctx).into_iter().map(|item| Offer::new(item.value, item.name).about(item.about)).collect()
    }

    /// One of its choices was taken, in its menu or in the palette.
    pub fn chosen(&mut self, ctx: &Ctx, id: &str) -> Act {
        let words = &ctx.words;
        self.over = None;
        match id {
            "rename" => {
                let name = self.transcript.title().map(text::first_line).unwrap_or_default();
                let fields = vec![Field::text("name", words.talk_name(), &name).needed()];
                self.over = Some(Over::Rename(Form::new(words.talk_rename(), words.talk_rename(), fields)));
            }
            "view" => {
                self.transcript.set_said_only(!self.transcript.said_only());
                let address = format!("{}@{}", self.address.resident, self.address.machine);
                crate::chosen::set_said_only(&address, self.transcript.said_only());
                self.top = None;
            }
            "move" => {
                let mut items = vec![Item::new(words.talk_no_project(), None)];
                if let Some(world) = &ctx.world {
                    for town in &world.towns {
                        items.push(
                            Item::new(town.record.name.clone(), Some(town.town.clone())).about(town.town.as_str()),
                        );
                    }
                }
                let now = self.town.clone();
                self.over =
                    Some(Over::Move(Menu::new(words.talk_move(), items).finding().on(move |town| *town == now)));
            }
            "idle" => self.over = Some(Over::Idle(self.idle_form(ctx))),
            "export" => {
                let fields = vec![
                    Field::text("path", words.talk_export_to(), &free_path(&self.address.resident).to_string_lossy())
                        .needed()
                        .hint(words.talk_export_what()),
                ];
                self.over = Some(Over::Export(Form::new(words.talk_export(), words.talk_export_go(), fields)));
            }
            "copy-markdown" => {
                self.note = Some(quiet(ctx, words.talk_exporting()));
                return Act::Ask(self.markdown(Came::Markdown));
            }
            "copy-id" => self.copied(ctx, &format!("{}@{}", self.address.resident, self.address.machine)),
            "model" | "effort" | "speed" => return self.open_model(ctx, id),
            "attach-file" => self.ask_attach(ctx),
            "attach-picture" => return self.attach_clipboard(ctx),
            "detach-file" => self.ask_detach(ctx),
            "find" => self.find_open(),
            "usage" => return self.open_usage(ctx),
            "plan" => {
                let page = crate::places::side::plan::PlanPage::new(self.beside(ctx));
                return Act::Push(Page::View(Box::new(page)));
            }
            "goal" => {
                let page = crate::places::side::goal::GoalPage::new(self.beside(ctx));
                return Act::Push(Page::View(Box::new(page)));
            }
            "running" => {
                let page = crate::places::side::running::RunningPage::new(self.beside(ctx));
                return Act::Push(Page::View(Box::new(page)));
            }
            "team" => {
                let page = crate::places::side::team::TeamPage::new(self.beside(ctx));
                return Act::Push(Page::View(Box::new(page)));
            }
            "files" => {
                let page = crate::places::side::files::FilesPage::new(self.beside(ctx));
                return Act::Push(Page::View(Box::new(page)));
            }
            "where" => {
                let page = crate::places::side::place::WherePage::new(self.beside(ctx));
                return Act::Push(Page::View(Box::new(page)));
            }
            "notes" => {
                use crate::places::notes::{History, Shelf, list::NotesPage};
                use fastctx_types::history::Scope;
                // The project's, where it is in one, then what it wrote of
                // its own.
                let own = Scope::Conversation {
                    resident: self.address.resident.clone(),
                    machine: self.address.machine.clone(),
                };
                let mut histories = Vec::new();
                if let Some(town) = &self.town {
                    let title = self.project.clone().unwrap_or_else(|| town.to_string());
                    histories.push(History { scope: Scope::Project { project: town.clone() }, title });
                    histories.push(History { scope: own, title: words.talk_notes_own().to_string() });
                } else {
                    histories.push(History { scope: own, title: String::new() });
                }
                let shelf = Shelf { crumbs: self.beside(ctx).crumbs, histories };
                return Act::Push(Page::View(Box::new(NotesPage::new(shelf))));
            }
            "compact" => return self.control(Control::Compact, After::Nothing),
            "fork" => return self.control(Control::Fork { through: None, side: false }, After::Nothing),
            "attach" => return self.attach(ctx),
            "archive" if self.busy() => {
                self.over = Some(Over::Archive(Confirm::new(
                    words.talk_archive_title(&self.named()),
                    words.talk_archive_working(),
                    words.talk_archive(),
                )));
            }
            "archive" => return self.manage(ctx, Did::Archived),
            "restore" => return self.manage(ctx, Did::Restored),
            "delete" => {
                let mut what = words.talk_delete_what(&self.agent, self.colleagues().len());
                if self.busy() {
                    what = format!("{what}\n{}", words.talk_delete_working());
                }
                self.over = Some(Over::Delete(
                    Confirm::new(words.talk_delete_title(&self.named()), what, words.talk_delete()).grave(),
                ));
            }
            _ => {}
        }
        Act::Stay
    }

    /// Says how copying `text` went.
    pub(super) fn copied(&mut self, ctx: &Ctx, text: &str) {
        let words = &ctx.words;
        self.note = Some(match copy(text) {
            Copied::Here => quiet(ctx, words.copied_here()),
            Copied::Terminal => quiet(ctx, words.copied_terminal()),
            Copied::Not(why) => wrong(ctx, format!("{}{}{why}", words.not_copied(), words.colon())),
        });
    }

    /// Reads the conversation whole and gives its Markdown to `then`.
    fn markdown<T: Send + 'static>(&self, then: impl FnOnce(Result<String, String>) -> T + Send + 'static) -> Ask {
        let (resident, machine) = self.target();
        Ask::new(move |world| async move {
            then(
                Conversation::watch(&world, resident.clone(), Some(machine))
                    .await
                    .map(|(_, history)| fastctx_client::conversation::export::markdown(&resident, &history))
                    .map_err(|error| error.to_string()),
            )
        })
    }

    fn manage(&mut self, ctx: &Ctx, did: Did) -> Act {
        let (resident, machine) = self.target();
        let action = match &did {
            Did::Archived => Management::Archive,
            Did::Restored => Management::Restore,
            Did::Moved(town) => Management::Move { town: town.clone() },
            Did::Idle(choice) => Management::IdleCompaction { choice: *choice },
        };
        self.note = Some(quiet(ctx, ctx.words.kit_working()));
        Act::Ask(Ask::new(move |world| async move {
            let result = world
                .manage(resident, Some(machine), action)
                .await
                .map(|(_, managed)| managed)
                .map_err(|error| error.to_string());
            Came::Managed { did, result }
        }))
    }

    fn idle_form(&self, ctx: &Ctx) -> Form {
        let words = &ctx.words;
        let on = match self.idle.on {
            None => "follow",
            Some(true) => "on",
            Some(false) => "off",
        };
        let options = vec![
            (words.talk_idle_follow().to_string(), "follow".to_string()),
            (words.kit_on().to_string(), "on".to_string()),
            (words.kit_off().to_string(), "off".to_string()),
        ];
        let number = |set: Option<u64>| set.map(|set| set.to_string()).unwrap_or_default();
        Form::new(
            words.talk_idle(),
            words.kit_save(),
            vec![
                Field::choice("on", words.talk_idle(), options, on).hint(words.talk_idle_what()),
                Field::text("after", words.talk_idle_after(), &number(self.idle.after_minutes.map(u64::from)))
                    .hint(words.talk_idle_range(u64::from(AFTER_MINUTES_LEAST), u64::from(AFTER_MINUTES_MOST))),
                Field::text("min", words.talk_idle_min(), &number(self.idle.min_tokens))
                    .hint(words.talk_idle_range(0, MIN_TOKENS_MOST)),
            ],
        )
    }

    /// The setting the form holds, or the field that does not read as one.
    fn idle_asked(form: &Form) -> Result<IdleChoice, &'static str> {
        let on = match form.text("on").as_str() {
            "on" => Some(true),
            "off" => Some(false),
            _ => None,
        };
        let number = |id: &'static str, least: u64, most: u64| {
            let typed = form.text(id);
            if typed.is_empty() {
                return Ok(None);
            }
            match typed.replace([',', '_', ' '], "").parse::<u64>() {
                Ok(number) if (least..=most).contains(&number) => Ok(Some(number)),
                _ => Err(id),
            }
        };
        let after = number("after", u64::from(AFTER_MINUTES_LEAST), u64::from(AFTER_MINUTES_MOST))?;
        let min_tokens = number("min", 0, MIN_TOKENS_MOST)?;
        Ok(IdleChoice { on, after_minutes: after.map(|after| after as u32), min_tokens })
    }

    pub(super) fn over_paste(&mut self, text: &str) {
        match &mut self.over {
            Some(Over::Menu(_) | Over::Effort(..) | Over::Speed(_) | Over::Told(_) | Over::Look(..)) | None => {}
            Some(Over::Move(menu)) => menu.paste(text),
            Some(Over::Model(menu)) => menu.paste(text),
            Some(Over::Rewind(confirm, ..)) => confirm.paste(text),
            Some(Over::Ask(..) | Over::Detach(_)) => {}
            Some(Over::AskForm(_, form, _) | Over::AskNote(_, _, form) | Over::Attach(form)) => form.paste(text),
            Some(Over::Pasted(confirm, _)) => confirm.paste(text),
            Some(Over::Rename(form) | Over::Export(form) | Over::Idle(form)) => form.paste(text),
            Some(Over::Archive(confirm) | Over::Delete(confirm)) => confirm.paste(text),
        }
    }

    /// A key while something lies over the conversation.
    pub(super) fn over_key(&mut self, ctx: &Ctx, key: &KeyEvent) -> Act {
        let words = &ctx.words;
        if matches!(self.over, Some(Over::Ask(..) | Over::AskForm(..) | Over::AskNote(..))) {
            return self.ask_key(ctx, key);
        }
        if matches!(self.over, Some(Over::Attach(_) | Over::Detach(_) | Over::Pasted(..))) {
            return self.attach_key(ctx, key);
        }
        let Some(over) = &mut self.over else { return Act::Stay };
        match over {
            Over::Ask(..) | Over::AskForm(..) | Over::AskNote(..) => {}
            Over::Attach(_) | Over::Detach(_) | Over::Pasted(..) => {}
            Over::Menu(menu) => match menu.key(key) {
                Chose::Nothing => {}
                Chose::Left => self.over = None,
                Chose::Took(id) => return self.chosen(ctx, id),
            },
            Over::Told(menu) => {
                if !matches!(menu.key(key), Chose::Nothing) {
                    self.over = None;
                }
            }
            Over::Look(menu, _) => match menu.key(key) {
                Chose::Nothing => {}
                Chose::Left => self.over = None,
                Chose::Took(at) => {
                    let Some(Over::Look(_, things)) = self.over.take() else { return Act::Stay };
                    return self.look_at(ctx, things, at);
                }
            },
            Over::Move(menu) => match menu.key(key) {
                Chose::Nothing => {}
                Chose::Left => self.over = None,
                Chose::Took(town) => {
                    self.over = None;
                    if town != self.town {
                        return self.manage(ctx, Did::Moved(town));
                    }
                }
            },
            Over::Rename(form) => match form.key(ctx, key) {
                Formed::Nothing => {}
                Formed::Left => self.over = None,
                Formed::Send => {
                    let name = form.text("name");
                    form.working(ctx);
                    let (resident, machine) = self.target();
                    return Act::Ask(Ask::new(move |world| async move {
                        Came::Renamed(
                            world
                                .control(resident, Some(machine), Control::Rename { name })
                                .await
                                .map(|(_, controlled)| controlled)
                                .map_err(|error| error.to_string()),
                        )
                    }));
                }
            },
            Over::Export(form) => match form.key(ctx, key) {
                Formed::Nothing => {}
                Formed::Left => self.over = None,
                Formed::Send => {
                    let path = whole_path(&form.text("path"));
                    form.working(ctx);
                    return Act::Ask(self.markdown(move |markdown| {
                        Came::Exported(match markdown {
                            Ok(markdown) => write_new(&path, &markdown).map(|()| path),
                            Err(why) => Err(Unwritten::Failed(why)),
                        })
                    }));
                }
            },
            Over::Idle(form) => match form.key(ctx, key) {
                Formed::Nothing => {}
                Formed::Left => self.over = None,
                Formed::Send => match Self::idle_asked(form) {
                    Ok(choice) => {
                        form.working(ctx);
                        return self.manage(ctx, Did::Idle(choice));
                    }
                    Err(id) => form.wrong(id, words.talk_idle_not_within()),
                },
            },
            Over::Archive(confirm) => match confirm.key(key) {
                Answer::Nothing => {}
                Answer::Left => self.over = None,
                Answer::Go => {
                    confirm.working();
                    return self.manage(ctx, Did::Archived);
                }
            },
            Over::Model(menu) => match menu.key(key) {
                Chose::Nothing => {}
                Chose::Left => self.over = None,
                Chose::Took(model) => return self.model_taken(ctx, model),
            },
            Over::Effort(model, menu) => match menu.key(key) {
                Chose::Nothing => {}
                Chose::Left => self.over = None,
                Chose::Took(effort) => {
                    let model = model.take();
                    return self.effort_taken(model, effort);
                }
            },
            Over::Speed(menu) => match menu.key(key) {
                Chose::Nothing => {}
                Chose::Left => self.over = None,
                Chose::Took(tier) => return self.speed_taken(tier),
            },
            Over::Rewind(confirm, turn, after) => match confirm.key(key) {
                Answer::Nothing => {}
                Answer::Left => self.over = None,
                Answer::Go => {
                    let (turn, after) = (turn.clone(), after.take().unwrap_or(After::Nothing));
                    self.over = None;
                    return self.control(Control::Rewind { from: turn }, after);
                }
            },
            Over::Delete(confirm) => match confirm.key(key) {
                Answer::Nothing => {}
                Answer::Left => self.over = None,
                Answer::Go => {
                    confirm.working();
                    let (resident, machine) = self.target();
                    return Act::Ask(Ask::new(move |world| async move {
                        Came::Forgotten(
                            world.forget_conversation(resident, machine).await.map_err(|error| error.to_string()),
                        )
                    }));
                }
            },
        }
        Act::Stay
    }

    /// What the menu asked for came back.
    pub(super) fn came(&mut self, ctx: &Ctx, came: Came) -> Act {
        let words = &ctx.words;
        match came {
            Came::Renamed(result) => {
                let failed = match result {
                    Ok(Controlled::Refused { said, .. }) => Some(said),
                    Ok(_) => None,
                    Err(why) => Some(why),
                };
                match (failed, &mut self.over) {
                    (None, _) => {
                        self.over = None;
                        self.note = Some(quiet(ctx, words.talk_renamed()));
                    }
                    (Some(why), Some(Over::Rename(form))) => form.failed(why),
                    (Some(why), _) => {
                        self.note = Some(wrong(ctx, words.talk_not_done(&crate::problem::said(&ctx.words, &why))))
                    }
                }
            }
            Came::Managed { did, result } => {
                // A step that failed, or that its host cannot do, is why
                // the whole was not done.
                let result = result.and_then(|managed| {
                    let failed = managed.steps.iter().find(|step| {
                        matches!(step.outcome, ManagementOutcome::Failed | ManagementOutcome::Unsupported)
                    });
                    match failed {
                        Some(step) => Err(step.detail.clone()),
                        None => Ok(managed),
                    }
                });
                match result {
                    Ok(managed) => {
                        self.over = None;
                        let said = match did {
                            Did::Archived => {
                                self.archived = managed.removed.is_some();
                                words.talk_archived().to_string()
                            }
                            Did::Restored => {
                                self.archived = managed.removed.is_some();
                                words.talk_restored().to_string()
                            }
                            Did::Moved(town) => {
                                self.town = town;
                                self.project = self.town.as_ref().and_then(|town| project_name(ctx, town));
                                words.talk_moved(self.project.as_deref())
                            }
                            Did::Idle(choice) => {
                                self.idle = choice;
                                words.talk_saved().to_string()
                            }
                        };
                        self.note = Some(quiet(ctx, said));
                    }
                    Err(why) => match &mut self.over {
                        Some(Over::Archive(confirm)) => confirm.failed(crate::problem::said(&ctx.words, &why)),
                        Some(Over::Idle(form)) => form.failed(why),
                        _ => self.note = Some(wrong(ctx, words.talk_not_done(&crate::problem::said(&ctx.words, &why)))),
                    },
                }
            }
            Came::Forgotten(Ok(how)) => {
                self.over = None;
                self.cursor = None;
                self.watching = Watching::Ended(None);
                self.gone = Some(match how {
                    Forgetting::Deleted | Forgetting::Asked => words.talk_deleted().to_string(),
                    Forgetting::Queued => words.talk_delete_queued(self.address.machine.as_str()),
                });
            }
            Came::Forgotten(Err(why)) => match &mut self.over {
                Some(Over::Delete(confirm)) => confirm.failed(crate::problem::said(&ctx.words, &why)),
                _ => self.note = Some(wrong(ctx, words.talk_not_done(&crate::problem::said(&ctx.words, &why)))),
            },
            Came::Exported(result) => match (result, &mut self.over) {
                (Ok(path), _) => {
                    self.over = None;
                    self.note = Some(quiet(ctx, words.talk_exported(&path.to_string_lossy())));
                }
                (Err(Unwritten::Exists), Some(Over::Export(form))) => form.wrong("path", words.talk_export_exists()),
                (Err(Unwritten::Failed(why)), Some(Over::Export(form))) => form.failed(why),
                (Err(Unwritten::Exists), _) => self.note = Some(wrong(ctx, words.talk_export_exists())),
                (Err(Unwritten::Failed(why)), _) => {
                    self.note = Some(wrong(ctx, words.talk_not_done(&crate::problem::said(&ctx.words, &why))));
                }
            },
            Came::Markdown(Ok(markdown)) => self.copied(ctx, &markdown),
            Came::Markdown(Err(why)) => {
                self.note = Some(wrong(ctx, words.talk_not_done(&crate::problem::said(&ctx.words, &why))))
            }
        }
        Act::Stay
    }

    pub(super) fn draw_over(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect, pasting: Option<usize>) {
        match &mut self.over {
            None => {}
            Some(Over::Menu(menu)) => menu.draw(ctx, frame, area),
            Some(Over::Told(menu)) => menu.draw(ctx, frame, area),
            Some(Over::Look(menu, _)) => menu.draw(ctx, frame, area),
            Some(Over::Move(menu)) => menu.draw(ctx, frame, area),
            Some(Over::Model(menu) | Over::Effort(_, menu) | Over::Speed(menu)) => menu.draw(ctx, frame, area),
            Some(Over::Rewind(confirm, ..)) => confirm.draw(ctx, frame, area),
            Some(Over::Ask(_, menu)) => menu.draw(ctx, frame, area),
            Some(Over::AskForm(_, form, _) | Over::AskNote(_, _, form) | Over::Attach(form)) => {
                form.draw_panel(ctx, frame, area, pasting);
            }
            Some(Over::Detach(menu)) => menu.draw(ctx, frame, area),
            Some(Over::Pasted(confirm, _)) => confirm.draw(ctx, frame, area),
            Some(Over::Rename(form) | Over::Export(form) | Over::Idle(form)) => {
                form.draw_panel(ctx, frame, area, pasting);
            }
            Some(Over::Archive(confirm) | Over::Delete(confirm)) => confirm.draw(ctx, frame, area),
        }
    }
}

/// The name of the project `town`, as the World last told it.
pub(super) fn project_name(ctx: &Ctx, town: &TownName) -> Option<String> {
    let world = ctx.world.as_ref()?;
    world.towns.iter().find(|one| one.town == *town).map(|one| one.record.name.clone())
}

/// A file for the conversation's Markdown in the directory the interface
/// was started in, by a name no file there has yet.
fn free_path(resident: &ResidentId) -> PathBuf {
    let folder = std::env::current_dir().unwrap_or_default();
    let mut path = folder.join(format!("{resident}.md"));
    let mut count = 1;
    while path.exists() && count < 100 {
        count += 1;
        path = folder.join(format!("{resident}-{count}.md"));
    }
    path
}

/// A path as typed, with `~` for the user's own directory, made whole from
/// the directory the interface was started in.
fn whole_path(typed: &str) -> PathBuf {
    let typed = typed.trim();
    let path = match typed.strip_prefix('~').map(|rest| rest.trim_start_matches(['/', '\\'])) {
        Some(rest) if typed == "~" || typed.starts_with("~/") || typed.starts_with("~\\") => {
            std::env::home_dir().map(|home| home.join(rest)).unwrap_or_else(|| PathBuf::from(typed))
        }
        _ => PathBuf::from(typed),
    };
    if path.is_absolute() { path } else { std::env::current_dir().unwrap_or_default().join(path) }
}

/// Writes `text` to a file not there yet.
fn write_new(path: &Path, text: &str) -> Result<(), Unwritten> {
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::AlreadyExists {
            Unwritten::Exists
        } else {
            Unwritten::Failed(error.to_string())
        }
    })?;
    file.write_all(text.as_bytes()).map_err(|error| Unwritten::Failed(error.to_string()))
}
