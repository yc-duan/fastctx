//! What is done from the Me place: changing an account's password, logging
//! out of it or leaving its network, agreeing to become a member or not,
//! telling whether what came into an account was oneself, removing a device,
//! taking a share back and revoking an agent's reach; the pages it leads to
//! are opened from here too.

use crossterm::event::KeyEvent;
use fastctx_types::accounts::AccountChange;
use fastctx_types::{AccountName, HubName, MachineName};
use ratatui::Frame;
use ratatui::layout::Rect;

use super::join::{JoinPage, Joining};
use super::{MePage, Spot, hubs};
use crate::app::{Act, Ctx};
use crate::kit::fields::{Field, Form, Formed};
use crate::kit::panel::{Answer, Chose, Confirm, Item, Menu};
use crate::pages::Page;
use crate::view::Ask;

pub(super) enum Came {
    /// Changes were made, each as the account named on its network, and
    /// what to say of them; or why not.
    Done(Result<String, String>),
}

/// What a question asked first is about.
pub(super) enum Sure {
    /// Logging out of these accounts of one network, in this order.
    Logout(HubName, Vec<AccountName>),
    NotMe(HubName, AccountName, MachineName),
    /// Revoking a code, where it still lets machines in, and removing what
    /// came in by it.
    NotMeCode(HubName, AccountName, Option<String>, Vec<MachineName>),
    RemoveDevice(HubName, AccountName, MachineName),
    TakeBack(HubName, AccountName, MachineName, AccountName),
    StopActing(HubName, AccountName, MachineName),
}

pub(super) enum Over {
    Menu(Spot, Menu<u8>),
    Password(HubName, AccountName, Form),
    Sure(Sure, Confirm),
}

impl Over {
    pub(super) fn typing(&self) -> bool {
        matches!(self, Over::Password(..))
    }

    pub(super) fn paste(&mut self, pasted: &str) {
        if let Over::Password(_, _, form) = self {
            form.paste(pasted);
        }
    }

    pub(super) fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        match self {
            Over::Menu(_, menu) => menu.draw(ctx, frame, area),
            Over::Password(_, _, form) => form.draw_panel(ctx, frame, area, None),
            Over::Sure(_, confirm) => confirm.draw(ctx, frame, area),
        }
    }
}

/// Changes made one after another, each as an account of `hub`; `said` once
/// all are made.
fn changes(hub: HubName, changes: Vec<(AccountName, AccountChange)>, said: String) -> Act {
    Act::Ask(Ask::new(move |world| async move {
        for (account, change) in changes {
            if let Err(error) = world.account(Some(hub.clone()), account, change).await {
                return Came::Done(Err(error.to_string()));
            }
        }
        Came::Done(Ok(said))
    }))
}

impl MePage {
    /// Begins what Enter on `spot` does.
    pub(super) fn begin(&mut self, ctx: &Ctx, spot: Spot) -> Act {
        let words = &ctx.words;
        let hubs = hubs(ctx);
        let network = |hub: usize| hubs[hub].name.clone();
        match &spot {
            Spot::Dissolved => {
                return Act::Ask(Ask::new(|world| async move {
                    Came::Done(world.seen_dissolved().await.map(|()| String::new()).map_err(|error| error.to_string()))
                }));
            }
            Spot::Account { hub, account } => {
                let leaves = hubs[*hub].home.as_ref() == Some(account);
                let items = vec![
                    Item::new(words.me_change_password(), 0),
                    Item::new(if leaves { words.me_leave() } else { words.me_logout() }, 1).grave(),
                ];
                self.over = Some(Over::Menu(spot.clone(), Menu::new(account.to_string(), items)));
            }
            Spot::Promotion { .. } => {
                let items = vec![Item::new(words.me_accept(), 0), Item::new(words.me_decline(), 1)];
                let menu = Menu::new(words.me_promotion_what(), items);
                self.over = Some(Over::Menu(spot.clone(), menu));
            }
            Spot::Arrival { name, .. } => {
                let items = vec![Item::new(words.me_is_me(), 0), Item::new(words.me_not_me(), 1).grave()];
                self.over = Some(Over::Menu(spot.clone(), Menu::new(name.to_string(), items)));
            }
            Spot::Arrivals { .. } => {
                let items = vec![Item::new(words.me_is_me(), 0), Item::new(words.me_not_me(), 1).grave()];
                self.over = Some(Over::Menu(spot.clone(), Menu::new(words.me_arrivals(), items)));
            }
            Spot::Device { hub, account, name } => {
                let confirm = Confirm::new(
                    words.me_remove_title(name.as_str()),
                    words.me_remove_device_what(name.as_str()),
                    words.me_remove_go(),
                )
                .grave();
                self.over = Some(Over::Sure(Sure::RemoveDevice(network(*hub), account.clone(), name.clone()), confirm));
            }
            Spot::Share { hub, machine, to } => {
                let hub_seen = &hubs[*hub];
                let Some(by) =
                    hub_seen.logins.iter().find(|account| super::owned_by(hub_seen, machine, account)).cloned()
                else {
                    return Act::Stay;
                };
                let what = words.me_take_back(to.as_str(), machine.as_str());
                let confirm = Confirm::new(what.clone(), String::new(), what);
                self.over = Some(Over::Sure(Sure::TakeBack(network(*hub), by, machine.clone(), to.clone()), confirm));
            }
            Spot::Assist { hub, machine, .. } => {
                let crumbs = vec![words.me().to_string()];
                let page = crate::places::machines::machine_page(ctx, machine, &hubs[*hub].hub, crumbs);
                return page.map_or(Act::Stay, Act::Push);
            }
            Spot::Acting { hub, account, machine } => {
                let confirm = Confirm::new(
                    words.me_stop_reaching_title(machine.as_str()),
                    words.me_stop_reaching_what(machine.as_str()),
                    words.me_stop_reaching_go(),
                )
                .grave();
                self.over =
                    Some(Over::Sure(Sure::StopActing(network(*hub), account.clone(), machine.clone()), confirm));
            }
            Spot::Codes { hub } => return super::codes::page(ctx, *hub),
            Spot::Admin { hub } => return super::admin::page(ctx, *hub),
            Spot::Join => return Act::Push(Page::View(Box::new(JoinPage::new(ctx, Joining::Password)))),
            Spot::Token => return Act::Push(Page::View(Box::new(JoinPage::new(ctx, Joining::Token)))),
            Spot::Found => return Act::Push(Page::View(Box::new(JoinPage::new(ctx, Joining::Found)))),
        }
        Act::Stay
    }

    pub(super) fn key_over(&mut self, ctx: &Ctx, key: &KeyEvent) -> Act {
        let words = &ctx.words;
        let hubs = hubs(ctx);
        let Some(over) = &mut self.over else { return Act::Stay };
        match over {
            Over::Menu(spot, menu) => match menu.key(key) {
                Chose::Nothing => Act::Stay,
                Chose::Left => {
                    self.over = None;
                    Act::Stay
                }
                Chose::Took(choice) => {
                    let spot = spot.clone();
                    self.over = None;
                    match (&spot, choice) {
                        (Spot::Account { hub, account }, 0) => {
                            let fields = vec![
                                Field::secret("password", words.me_password()).needed(),
                                Field::secret("again", words.me_password_again()).needed(),
                                Field::said("what", "", words.me_password_what()),
                            ];
                            let form = Form::new(words.me_change_password(), words.kit_save(), fields);
                            self.over = Some(Over::Password(hubs[*hub].name.clone(), account.clone(), form));
                            Act::Stay
                        }
                        (Spot::Account { hub, account }, _) => {
                            let seen = &hubs[*hub];
                            let leaves = seen.home.as_ref() == Some(account);
                            let (title, what, go, accounts) = if leaves {
                                // Leaving the network: every account of it, the one this
                                // computer is registered under last.
                                let mut accounts: Vec<AccountName> = seen
                                    .logins
                                    .iter()
                                    .filter(|login| seen.home.as_ref() != Some(*login))
                                    .cloned()
                                    .collect();
                                accounts.push(account.clone());
                                (
                                    words.me_leave_title(seen.name.as_str()),
                                    words.me_leave_what(seen.name.as_str(), true),
                                    words.me_leave_go(),
                                    accounts,
                                )
                            } else {
                                (
                                    words.me_logout_title(account.as_str()),
                                    words.me_logout_what(seen.name.as_str()),
                                    words.me_logout_go(),
                                    vec![account.clone()],
                                )
                            };
                            let confirm = Confirm::new(title, what, go).grave();
                            self.over = Some(Over::Sure(Sure::Logout(seen.name.clone(), accounts), confirm));
                            Act::Stay
                        }
                        (Spot::Promotion { hub, account }, choice) => {
                            let accept = choice == 0;
                            let said = if accept { words.me_accepted() } else { words.me_declined() };
                            changes(
                                hubs[*hub].name.clone(),
                                vec![(account.clone(), AccountChange::AcceptRole { accept })],
                                said.into(),
                            )
                        }
                        (Spot::Arrival { hub, account, name }, 0) => changes(
                            hubs[*hub].name.clone(),
                            vec![(account.clone(), AccountChange::Seen { name: name.clone() })],
                            String::new(),
                        ),
                        (Spot::Arrival { hub, account, name }, _) => {
                            let confirm = Confirm::new(
                                words.me_remove_title(name.as_str()),
                                words.me_not_me_what(name.as_str()),
                                words.me_remove_go(),
                            )
                            .grave();
                            self.over = Some(Over::Sure(
                                Sure::NotMe(hubs[*hub].name.clone(), account.clone(), name.clone()),
                                confirm,
                            ));
                            Act::Stay
                        }
                        (Spot::Arrivals { hub, account, code }, choice) => {
                            let seen = &hubs[*hub];
                            let names: Vec<MachineName> = seen
                                .arrivals
                                .iter()
                                .filter(|arrival| arrival.account == *account && arrival.code.as_ref() == Some(code))
                                .map(|arrival| arrival.name.clone())
                                .collect();
                            if choice == 0 {
                                let seen_all = names
                                    .into_iter()
                                    .map(|name| (account.clone(), AccountChange::Seen { name }))
                                    .collect();
                                return changes(seen.name.clone(), seen_all, String::new());
                            }
                            let token = seen.tokens.iter().find(|token| token.key == *code);
                            let name = token
                                .and_then(|token| {
                                    token.label.clone().or_else(|| token.name.as_ref().map(ToString::to_string))
                                })
                                .unwrap_or_else(|| words.me_some_code().to_string());
                            let confirm = Confirm::new(
                                words.me_not_me_code_title(&name, names.len()),
                                words.me_not_me_code_what(names.len()),
                                words.me_not_me_code_go(),
                            )
                            .grave();
                            let revoke = token.map(|token| token.key.clone());
                            self.over = Some(Over::Sure(
                                Sure::NotMeCode(seen.name.clone(), account.clone(), revoke, names),
                                confirm,
                            ));
                            Act::Stay
                        }
                        _ => Act::Stay,
                    }
                }
            },
            Over::Password(hub, account, form) => match form.key(ctx, key) {
                Formed::Nothing => Act::Stay,
                Formed::Left => {
                    self.over = None;
                    Act::Stay
                }
                Formed::Send => {
                    let password = form.raw("password");
                    if password != form.raw("again") {
                        form.wrong("again", words.me_passwords_differ());
                        return Act::Stay;
                    }
                    if let Some(problem) = fastctx_types::password::problem(account.as_str(), &password) {
                        form.wrong("password", words.me_password_problem(&problem));
                        return Act::Stay;
                    }
                    form.working(ctx);
                    let change = AccountChange::SetPassword { target: account.clone(), password };
                    changes(hub.clone(), vec![(account.clone(), change)], words.me_password_done().into())
                }
            },
            Over::Sure(sure, confirm) => match confirm.key(key) {
                Answer::Nothing => Act::Stay,
                Answer::Left => {
                    self.over = None;
                    Act::Stay
                }
                Answer::Go => {
                    confirm.working();
                    match sure {
                        Sure::Logout(hub, accounts) => {
                            let all = accounts.iter().map(|account| (account.clone(), AccountChange::Logout)).collect();
                            changes(hub.clone(), all, String::new())
                        }
                        Sure::NotMe(hub, account, name) => {
                            let remove =
                                AccountChange::Remove { name: name.clone(), reason: "not me".into(), then: None };
                            let seen = AccountChange::Seen { name: name.clone() };
                            changes(
                                hub.clone(),
                                vec![(account.clone(), remove), (account.clone(), seen)],
                                String::new(),
                            )
                        }
                        Sure::NotMeCode(hub, account, revoke, names) => {
                            let mut all = Vec::new();
                            if let Some(token) = revoke {
                                all.push((account.clone(), AccountChange::RevokeToken { token: token.clone() }));
                            }
                            for name in names.iter() {
                                all.push((
                                    account.clone(),
                                    AccountChange::Remove { name: name.clone(), reason: "not me".into(), then: None },
                                ));
                                all.push((account.clone(), AccountChange::Seen { name: name.clone() }));
                            }
                            changes(hub.clone(), all, String::new())
                        }
                        Sure::RemoveDevice(hub, account, name) => {
                            let remove =
                                AccountChange::Remove { name: name.clone(), reason: "removed".into(), then: None };
                            changes(hub.clone(), vec![(account.clone(), remove)], String::new())
                        }
                        Sure::TakeBack(hub, by, machine, to) => {
                            let said = words.me_took_back(to.as_str(), machine.as_str());
                            let change = AccountChange::Share {
                                machine: machine.clone(),
                                to: to.clone(),
                                shared: false,
                                jobs: None,
                            };
                            changes(hub.clone(), vec![(by.clone(), change)], said)
                        }
                        Sure::StopActing(hub, account, machine) => {
                            let change = AccountChange::StopActing { machine: machine.clone() };
                            changes(hub.clone(), vec![(account.clone(), change)], String::new())
                        }
                    }
                }
            },
        }
    }

    /// What came of something done.
    pub(super) fn came(&mut self, ctx: &Ctx, came: Came) -> Act {
        match came {
            Came::Done(Ok(said)) => {
                self.over = None;
                self.said = (!said.is_empty()).then_some((said, false));
            }
            Came::Done(Err(why)) => {
                let why = crate::problem::said(&ctx.words, &why);
                match &mut self.over {
                    Some(Over::Password(_, _, form)) => form.failed(why),
                    Some(Over::Sure(_, confirm)) => confirm.failed(why),
                    _ => self.said = Some((why, true)),
                }
            }
        }
        Act::Stay
    }
}
