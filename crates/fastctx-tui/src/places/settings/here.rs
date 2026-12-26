//! This computer's own settings, under the account's on the settings page:
//! the language its interfaces speak, the terminal's theme, whether its
//! interfaces talk to agents, its name, its proxy to the hub, starting at
//! boot; and the pages of storage (`storage`), how it syncs
//! (`sync.rs`), its updates (`update.rs`) and taking Fastctx off it
//! (`uninstall.rs`).

use crossterm::event::KeyEvent;
use fastctx_install::service::{Kept, Kind, Service};
use fastctx_types::update::{State, UpdateCall};
use fastctx_types::{Call, MachineName, Reply};
use ratatui::Frame;
use ratatui::layout::Rect;

use crate::app::{Act, Ctx, Job};
use crate::design::{Look, Role, Theme};
use crate::kit::fields::{Field, Form, Formed};
use crate::kit::panel::{Chose, Item, Menu};
use crate::pages::Page;
use crate::view::Ask;
use crate::words::{Lang, Words};

/// One of this computer's settings, a line each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HereLine {
    Language,
    Theme,
    Plain,
    SendKey,
    Talks,
    Name,
    Proxy,
    Boot,
    Data,
    Retained,
    Sync,
    Update,
    WhatsNew,
    Diagnostics,
    Uninstall,
}

pub(super) enum HereCame {
    Proxy(Result<Option<String>, String>),
    /// Whether a system service keeps this computer's node.
    Boot(Result<bool, String>),
    Retained(bool),
    Update(Result<Box<State>, String>),
    /// Start at boot was asked for.
    Kept(Result<Kept, String>),
    /// A change was made, and what to say of it; or why not.
    Done(Result<String, String>),
}

enum HereOver {
    Language(Menu<Lang>),
    Theme(Menu<Option<Theme>>),
    Plain(Menu<bool>),
    SendKey(Menu<bool>),
    Name(Form),
    Proxy(Form),
}

#[derive(Default)]
pub(super) struct Here {
    proxy: Option<Result<Option<String>, String>>,
    boot: Option<Result<bool, String>>,
    update: Option<Result<Box<State>, String>>,
    over: Option<HereOver>,
    retained: bool,
    /// Said under the page for a while: what came of a change.
    pub said: Option<(String, bool)>,
}

/// Whether a system service keeps this computer's node.
fn boot_kept() -> Result<bool, String> {
    let places = fastctx_install::apply::Places::here().map_err(|error| error.to_string())?;
    let executable = fastctx_install::executable::installed_path(&places.root);
    let status = Service::new(Kind::Node, executable, places.root).status().map_err(|error| error.to_string())?;
    Ok(status.installed && status.enabled)
}

impl Here {
    /// The lines there are: syncing is of a network's.
    pub(super) fn lines(&self, ctx: &Ctx) -> Vec<HereLine> {
        let in_network = ctx.world.as_ref().is_some_and(|world| !world.accounts.hubs.is_empty());
        let mut lines = vec![
            HereLine::Language,
            HereLine::Theme,
            HereLine::Plain,
            HereLine::SendKey,
            HereLine::Talks,
            HereLine::Name,
            HereLine::Proxy,
        ];
        lines.push(HereLine::Boot);
        lines.push(HereLine::Data);
        if in_network {
            lines.push(HereLine::Sync);
        }
        lines.push(HereLine::Update);
        if crate::whats_new::available() {
            lines.push(HereLine::WhatsNew);
        }
        lines.extend([HereLine::Diagnostics, HereLine::Uninstall]);
        if self.retained {
            lines.push(HereLine::Retained);
        }
        lines
    }

    /// Reads what the lines say.
    pub(super) fn read(&self) -> Vec<Ask> {
        vec![
            Ask::new(|world| async move {
                HereCame::Proxy(world.hub_proxy(None, false).await.map_err(|error| error.to_string()))
            }),
            Ask::new(|_| async move {
                HereCame::Retained(
                    tokio::task::spawn_blocking(fastctx_install::upgrade::history::available).await.unwrap_or_default(),
                )
            }),
            Ask::new(|_world| async move {
                let kept = tokio::task::spawn_blocking(boot_kept).await;
                HereCame::Boot(kept.map_err(|error| error.to_string()).and_then(|kept| kept))
            }),
            Ask::new(|world| async move {
                HereCame::Update(match world.call(Call::Update(UpdateCall::State)).await {
                    Ok((Reply::Update(state), _)) => Ok(state),
                    Ok((other, _)) => Err(format!("{other:?}")),
                    Err(error) => Err(error.to_string()),
                })
            }),
        ]
    }

    pub(super) fn name(words: &Words, line: HereLine) -> &'static str {
        match line {
            HereLine::Language => words.here_language(),
            HereLine::Theme => words.here_theme(),
            HereLine::Plain => words.here_plain(),
            HereLine::SendKey => words.here_send_key(),
            HereLine::Talks => words.here_talks(),
            HereLine::Name => words.here_name(),
            HereLine::Proxy => words.here_proxy(),
            HereLine::Boot => words.here_boot(),
            HereLine::Data => words.here_data(),
            HereLine::Retained => words.pick("旧版作业", "0.x jobs"),
            HereLine::Sync => words.here_sync(),
            HereLine::Update => words.here_update(),
            HereLine::WhatsNew => crate::whats_new::title(words),
            HereLine::Diagnostics => words.pick("诊断报告", "Diagnostic report"),
            HereLine::Uninstall => words.here_uninstall(),
        }
    }

    pub(super) fn about(words: &Words, line: HereLine) -> &'static str {
        match line {
            HereLine::Language => words.here_language_about(),
            HereLine::Theme => words.here_theme_about(),
            HereLine::Plain => words.here_plain_about(),
            HereLine::SendKey => words.here_send_key_about(),
            HereLine::Talks => words.here_talks_about(),
            HereLine::Name => words.here_name_about(),
            HereLine::Proxy => words.here_proxy_about(),
            HereLine::Boot => words.here_boot_about(),
            HereLine::Data => words.here_data_about(),
            HereLine::Retained => {
                words.pick("查看和导出这台电脑上 0.x 的作业输出。", "Read or export output retained on this computer.")
            }
            HereLine::Sync => words.here_sync_about(),
            HereLine::Update => words.here_update_about(),
            HereLine::WhatsNew => words.pick("查看本次更新的介绍。", "Read the highlights for this release."),
            HereLine::Diagnostics => crate::places::archive::report_hint(words),
            HereLine::Uninstall => words.here_uninstall_about(),
        }
    }

    /// What a line says of how it stands now.
    pub(super) fn said(&self, ctx: &Ctx, line: HereLine) -> (String, Role) {
        let words = &ctx.words;
        let reading = || (words.lines_reading().to_string(), Role::Faint);
        match line {
            HereLine::Language => (if words.lang == Lang::Zh { "中文" } else { "English" }.to_string(), Role::Text),
            HereLine::Theme => (words.here_theme_name(crate::chosen::theme()).to_string(), Role::Text),
            HereLine::Plain => (words.here_plain_name(crate::plain::chosen()).to_string(), Role::Text),
            HereLine::SendKey => (crate::chosen::message_keys().0.to_string(), Role::Text),
            HereLine::Talks => {
                ((if ctx.conversations { words.kit_on() } else { words.kit_off() }).to_string(), Role::Text)
            }
            HereLine::Name => match &ctx.world {
                Some(world) => (world.accounts.machine.to_string(), Role::Text),
                None => reading(),
            },
            HereLine::Proxy => match &self.proxy {
                Some(Ok(Some(url))) => (url.clone(), Role::Text),
                Some(Ok(None)) => (words.here_proxy_system().to_string(), Role::Text),
                Some(Err(why)) => (crate::text::first_line(why), Role::Wrong),
                None => reading(),
            },
            HereLine::Boot => match &self.boot {
                Some(Ok(true)) => (words.here_boot_on().to_string(), Role::Text),
                Some(Ok(false)) if ctx.world.as_ref().is_some_and(|world| world.accounts.hubs.is_empty()) => {
                    (words.here_boot_alone().to_string(), Role::Faint)
                }
                Some(Ok(false)) => (words.here_boot_off().to_string(), Role::Caution),
                Some(Err(why)) => (crate::text::first_line(why), Role::Wrong),
                None => reading(),
            },
            HereLine::WhatsNew => (crate::whats_new::VERSION.to_string(), Role::Muted),
            HereLine::Update => match &self.update {
                Some(Ok(state)) => {
                    let running = state.running.clone().unwrap_or_default();
                    let offer = state.offer.as_ref().map(|offer| offer.version.as_str());
                    (words.machine_update_said(&running, offer, state.auto_enabled.unwrap_or(state.auto)), Role::Text)
                }
                Some(Err(why)) => (crate::text::first_line(why), Role::Wrong),
                None => reading(),
            },
            HereLine::Retained | HereLine::Data | HereLine::Sync | HereLine::Diagnostics | HereLine::Uninstall => {
                (words.here_open().to_string(), Role::Faint)
            }
        }
    }

    /// Begins what Enter on `line` does.
    pub(super) fn begin(&mut self, ctx: &Ctx, line: HereLine, crumbs: Vec<String>) -> Act {
        let words = &ctx.words;
        match line {
            HereLine::Language => {
                let items = vec![Item::new("中文", Lang::Zh), Item::new("English", Lang::En)];
                let lang = words.lang;
                self.over = Some(HereOver::Language(Menu::new(words.here_language(), items).on(|one| *one == lang)));
            }
            HereLine::Theme => {
                let chosen = crate::chosen::theme();
                let mut items = vec![Item::new(words.here_theme_name(None), None)];
                items.extend(
                    Theme::ALL.into_iter().map(|theme| Item::new(words.here_theme_name(Some(theme)), Some(theme))),
                );
                self.over = Some(HereOver::Theme(Menu::new(words.here_theme(), items).on(|one| *one == chosen)));
            }
            HereLine::Plain => {
                let plain = crate::plain::chosen();
                let items = [false, true].into_iter().map(|one| Item::new(words.here_plain_name(one), one)).collect();
                self.over = Some(HereOver::Plain(Menu::new(words.here_plain(), items).on(|one| *one == plain)));
            }
            HereLine::SendKey => {
                let modified = crate::chosen::modified_send();
                let items = vec![Item::new("Enter", false), Item::new("Ctrl+Enter", true)];
                self.over = Some(HereOver::SendKey(Menu::new(words.here_send_key(), items).on(|one| *one == modified)));
            }
            HereLine::Talks => return Act::Do(Job::Conversations { on: !ctx.conversations }),
            HereLine::Name => {
                let now = ctx.world.as_ref().map(|world| world.accounts.machine.to_string()).unwrap_or_default();
                let field = Field::text("name", words.here_name(), &now).hint(words.machine_rename_hint()).needed();
                self.over = Some(HereOver::Name(Form::new(words.here_name(), words.kit_save(), vec![field])));
            }
            HereLine::Proxy => {
                let now = match &self.proxy {
                    Some(Ok(Some(url))) => url.clone(),
                    _ => String::new(),
                };
                let fields = vec![
                    Field::text("url", words.here_proxy(), &now).hint(words.here_proxy_system()),
                    Field::said("what", "", words.here_proxy_about()),
                ];
                self.over = Some(HereOver::Proxy(Form::new(words.here_proxy(), words.kit_save(), fields)));
            }
            HereLine::Boot => {
                if matches!(self.boot, Some(Ok(true))) {
                    return Act::Stay;
                }
                return Act::Ask(Ask::new(
                    |world| async move { HereCame::Kept(crate::feed::keep_connected(&world).await) },
                ));
            }
            HereLine::Data => return super::storage::open(ctx, crumbs),
            HereLine::Retained => return super::retained::open(ctx, crumbs),
            HereLine::WhatsNew => return Act::WhatsNew,
            HereLine::Diagnostics => return crate::places::archive::report(ctx, crumbs),
            HereLine::Sync => return Act::Push(Page::View(Box::new(super::sync::SyncPage::new(crumbs)))),
            HereLine::Update => return Act::Push(Page::View(Box::new(super::update::UpdatePage::new(crumbs)))),
            HereLine::Uninstall => {
                return Act::Push(Page::View(Box::new(super::uninstall::UninstallPage::new(crumbs))));
            }
        }
        Act::Stay
    }

    pub(super) fn open(&self) -> bool {
        self.over.is_some()
    }

    pub(super) fn typing(&self) -> bool {
        matches!(self.over, Some(HereOver::Name(_) | HereOver::Proxy(_)))
    }

    pub(super) fn paste(&mut self, pasted: &str) {
        if let Some(HereOver::Name(form) | HereOver::Proxy(form)) = &mut self.over {
            form.paste(pasted);
        }
    }

    pub(super) fn key(&mut self, ctx: &Ctx, key: &KeyEvent) -> Act {
        let words = &ctx.words;
        let Some(over) = &mut self.over else { return Act::Stay };
        match over {
            HereOver::Language(menu) => match menu.key(key) {
                Chose::Nothing => Act::Stay,
                Chose::Left => {
                    self.over = None;
                    Act::Stay
                }
                Chose::Took(lang) => {
                    self.over = None;
                    // The node keeps it for every interface here; this one
                    // speaks it at once.
                    Act::All(vec![
                        Act::Words(Words::new(lang)),
                        Act::Ask(Ask::new(move |world| async move {
                            let set = world.set_language(lang.tag()).await;
                            HereCame::Done(set.map(|_| String::new()).map_err(|error| error.to_string()))
                        })),
                    ])
                }
            },
            HereOver::Theme(menu) => match menu.key(key) {
                Chose::Nothing => Act::Stay,
                Chose::Left => {
                    self.over = None;
                    Act::Stay
                }
                Chose::Took(theme) => {
                    self.over = None;
                    if let Err(error) = crate::chosen::set_theme(theme) {
                        self.said = Some((error.to_string(), true));
                        return Act::Stay;
                    }
                    let theme = crate::design::theme();
                    Act::Look(Look { depth: ctx.look.depth, theme })
                }
            },
            HereOver::Plain(menu) => match menu.key(key) {
                Chose::Nothing => Act::Stay,
                Chose::Left => {
                    self.over = None;
                    Act::Stay
                }
                Chose::Took(plain) => {
                    self.over = None;
                    if let Err(error) = crate::chosen::set_plain(plain) {
                        self.said = Some((error.to_string(), true));
                        return Act::Stay;
                    }
                    Act::Plain(crate::plain::chosen())
                }
            },
            HereOver::SendKey(menu) => {
                match menu.key(key) {
                    Chose::Nothing => return Act::Stay,
                    Chose::Left => {}
                    Chose::Took(value) => {
                        if let Err(error) = crate::chosen::set_modified_send(value) {
                            self.said = Some((error.to_string(), true));
                        }
                    }
                }
                self.over = None;
                Act::Stay
            }
            HereOver::Name(form) => match form.key(ctx, key) {
                Formed::Nothing => Act::Stay,
                Formed::Left => {
                    self.over = None;
                    Act::Stay
                }
                Formed::Send => {
                    let to = match MachineName::try_from(form.text("name")) {
                        Ok(to) => to,
                        Err(error) => {
                            form.wrong("name", error.to_string());
                            return Act::Stay;
                        }
                    };
                    form.working(ctx);
                    let said = words.here_renamed(to.as_str());
                    Act::Ask(Ask::new(move |world| async move {
                        HereCame::Done(world.rename_here(to).await.map(|()| said).map_err(|error| error.to_string()))
                    }))
                }
            },
            HereOver::Proxy(form) => match form.key(ctx, key) {
                Formed::Nothing => Act::Stay,
                Formed::Left => {
                    self.over = None;
                    Act::Stay
                }
                Formed::Send => {
                    let url = form.text("url");
                    if !url.is_empty() && url.contains("://") && !url.to_lowercase().starts_with("http://") {
                        form.wrong("url", words.here_proxy_wrong());
                        return Act::Stay;
                    }
                    form.working(ctx);
                    let said = words.here_said_changed().to_string();
                    Act::Ask(Ask::new(move |world| async move {
                        let url = (!url.is_empty()).then_some(url);
                        let set = world.hub_proxy(url, true).await;
                        HereCame::Done(set.map(|_| said).map_err(|error| error.to_string()))
                    }))
                }
            },
        }
    }

    pub(super) fn got(&mut self, ctx: &Ctx, came: HereCame) -> Act {
        let words = &ctx.words;
        match came {
            HereCame::Proxy(proxy) => self.proxy = Some(proxy),
            HereCame::Boot(boot) => self.boot = Some(boot),
            HereCame::Retained(any) => self.retained = any,
            HereCame::Update(update) => self.update = Some(update),
            HereCame::Kept(Ok(kept)) => {
                let said = match &kept {
                    Kept::Command(command) => words.here_boot_command(command),
                    kept => words.kept(kept),
                };
                self.said = Some((said, false));
                return Act::All(self.read().into_iter().map(Act::Ask).collect());
            }
            HereCame::Kept(Err(why)) => self.said = Some((words.not_kept(&why), true)),
            HereCame::Done(Ok(said)) => {
                self.over = None;
                self.said = (!said.is_empty()).then_some((said, false));
                return Act::All(self.read().into_iter().map(Act::Ask).collect());
            }
            HereCame::Done(Err(why)) => match &mut self.over {
                Some(HereOver::Name(form) | HereOver::Proxy(form)) => {
                    form.failed(crate::problem::said(&ctx.words, &why))
                }
                _ => self.said = Some((crate::problem::said(&ctx.words, &why), true)),
            },
        }
        Act::Stay
    }

    pub(super) fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        match &mut self.over {
            Some(HereOver::Language(menu)) => menu.draw(ctx, frame, area),
            Some(HereOver::Theme(menu)) => menu.draw(ctx, frame, area),
            Some(HereOver::Plain(menu) | HereOver::SendKey(menu)) => menu.draw(ctx, frame, area),
            Some(HereOver::Name(form) | HereOver::Proxy(form)) => form.draw_panel(ctx, frame, area, None),
            None => {}
        }
    }
}
