//! What its owner does to a project beyond changing its record: sharing it
//! with other accounts of its network and taking that back, handing it over
//! to another account, and deleting it, with everything in it, after its
//! name is typed.

use crossterm::event::KeyEvent;
use fastctx_types::accounts::{AccountChange, HubAccounts, ProjectSeen};
use fastctx_types::town::MachineWho;
use fastctx_types::{AccountName, HubName};
use ratatui::Frame;
use ratatui::layout::Rect;

use super::project::ProjectPage;
use crate::app::{Act, Ctx};
use crate::kit::panel::{Answer, Chose, Confirm, Item, Menu};
use crate::text;
use crate::view::Ask;

pub(super) enum Over {
    Menu(Menu<&'static str>),
    /// The accounts it is or could be shared with: one chosen is given it,
    /// or has it taken back.
    Share(Menu<AccountName>),
    /// The account it is handed to.
    Transfer(Menu<AccountName>),
    TransferSure(Confirm, AccountName),
    Delete(Confirm),
}

/// What was asked of the hub, and how it came out.
pub(super) struct Came(Did, Result<(), String>);

enum Did {
    Shared,
    Moved,
    Deleted,
}

/// The project as the reader holds it: its network, how the hub tells it,
/// and the account of this computer's that owns it.
struct Hold<'a> {
    hub: &'a HubAccounts,
    project: &'a ProjectSeen,
    owner: AccountName,
}

impl ProjectPage {
    /// The project where one of this computer's accounts owns it.
    fn hold<'a>(&self, ctx: &'a Ctx) -> Option<Hold<'a>> {
        let world = ctx.world.as_ref()?;
        world.accounts.hubs.iter().find_map(|hub| {
            let project = hub.projects.iter().find(|project| project.name == self.town)?;
            hub.logins.contains(&project.owner).then(|| Hold { hub, project, owner: project.owner.clone() })
        })
    }

    /// Who shared it with this computer's account, where it is another's.
    pub(super) fn shared_by(&self, ctx: &Ctx) -> Option<AccountName> {
        let world = ctx.world.as_ref()?;
        world.accounts.hubs.iter().find_map(|hub| {
            let project = hub.projects.iter().find(|project| project.name == self.town)?;
            let lent = !hub.logins.contains(&project.owner)
                && project.granted.iter().any(|account| hub.logins.contains(account));
            lent.then(|| project.owner.clone())
        })
    }

    /// How many conversations are in it.
    fn talks(&self, ctx: &Ctx) -> usize {
        let Some(world) = &ctx.world else { return 0 };
        world
            .who
            .machines
            .iter()
            .filter_map(|machine| match machine {
                MachineWho::Answered { reply, .. } => Some(&reply.residents),
                _ => None,
            })
            .flatten()
            .filter(|resident| resident.town.as_ref() == Some(&self.town) && resident.removed.is_none())
            .count()
    }

    /// What its owner may do to it; nothing for a project of another's.
    pub(super) fn acts(&self, ctx: &Ctx) -> Vec<Item<&'static str>> {
        let words = &ctx.words;
        let Some(hold) = self.hold(ctx) else { return Vec::new() };
        let mut items = vec![
            Item::new(words.project_share(), "share").key('s'),
            Item::new(words.project_transfer(), "transfer").key('t'),
        ];
        if hold.hub.deletes_projects {
            items.push(Item::new(words.project_delete(), "delete").key('d').grave());
        }
        items
    }

    pub(super) fn open_acts(&mut self, ctx: &Ctx) {
        let items = self.acts(ctx);
        if !items.is_empty() {
            self.over = Some(Over::Menu(Menu::new(self.name(), items)));
        }
    }

    /// The accounts of its network other than its owner, those not locked.
    fn others(hold: &Hold<'_>) -> Vec<AccountName> {
        hold.hub
            .accounts
            .iter()
            .filter(|account| account.name != hold.owner && !account.locked)
            .map(|account| account.name.clone())
            .collect()
    }

    fn share_menu(&self, ctx: &Ctx) -> Option<Over> {
        let words = &ctx.words;
        let hold = self.hold(ctx)?;
        let items = Self::others(&hold)
            .into_iter()
            .map(|account| {
                let shared = hold.project.granted.contains(&account);
                let about = if shared { words.project_shared() } else { "" };
                Item::new(account.to_string(), account).about(about)
            })
            .collect();
        let said = vec![ratatui::text::Line::from(ratatui::text::Span::styled(
            words.project_share_what(),
            ctx.look.text(crate::design::Role::Muted),
        ))];
        Some(Over::Share(Menu::new(words.project_share_title(&self.name()), items).saying(said)))
    }

    fn change(&self, ctx: &Ctx, did: Did, change: AccountChange) -> Act {
        let Some(hold) = self.hold(ctx) else { return Act::Stay };
        let (hub, owner): (HubName, AccountName) = (hold.hub.name.clone(), hold.owner.clone());
        Act::Ask(Ask::new(move |world| async move {
            Came(did, world.account(Some(hub), owner, change).await.map(|_| ()).map_err(|error| error.to_string()))
        }))
    }

    pub(super) fn acts_key(&mut self, ctx: &Ctx, key: &KeyEvent) -> Act {
        let words = &ctx.words;
        let town = self.town.clone();
        let Some(over) = &mut self.over else { return Act::Stay };
        match over {
            Over::Menu(menu) => match menu.key(key) {
                Chose::Nothing => {}
                Chose::Left => self.over = None,
                Chose::Took("share") => self.over = self.share_menu(ctx),
                Chose::Took("transfer") => {
                    let Some(hold) = self.hold(ctx) else { return Act::Stay };
                    let items = Self::others(&hold)
                        .into_iter()
                        .map(|account| Item::new(account.to_string(), account))
                        .collect();
                    self.over = Some(Over::Transfer(Menu::new(words.project_transfer_title(&self.name()), items)));
                }
                Chose::Took(_) => {
                    let Some(hold) = self.hold(ctx) else { return Act::Stay };
                    let mut what = words.project_delete_what(self.talks(ctx));
                    if !hold.project.granted.is_empty() {
                        what = format!("{what}\n{}", words.project_delete_shared());
                    }
                    let name = self.name();
                    let confirm =
                        Confirm::new(words.project_delete_title(&name), what, words.talk_delete()).grave().typing(name);
                    self.over = Some(Over::Delete(confirm));
                }
            },
            Over::Share(menu) => match menu.key(key) {
                Chose::Nothing => {}
                Chose::Left => self.over = None,
                Chose::Took(account) => {
                    let Some(hold) = self.hold(ctx) else { return Act::Stay };
                    let shared = !hold.project.granted.contains(&account);
                    self.said = Some((words.kit_working().to_string(), false));
                    return self.change(ctx, Did::Shared, AccountChange::ShareProject { town, with: account, shared });
                }
            },
            Over::Transfer(menu) => match menu.key(key) {
                Chose::Nothing => {}
                Chose::Left => self.over = None,
                Chose::Took(account) => {
                    let confirm = Confirm::new(
                        words.project_transfer_title(&self.name()),
                        words.project_transfer_what(account.as_str()),
                        words.project_transfer_go(),
                    );
                    self.over = Some(Over::TransferSure(confirm, account));
                }
            },
            Over::TransferSure(confirm, account) => match confirm.key(key) {
                Answer::Nothing => {}
                Answer::Left => self.over = None,
                Answer::Go => {
                    confirm.working();
                    let to = account.clone();
                    return self.change(ctx, Did::Moved, AccountChange::MoveProject { town, to });
                }
            },
            Over::Delete(confirm) => match confirm.key(key) {
                Answer::Nothing => {}
                Answer::Left => self.over = None,
                Answer::Go => {
                    confirm.working();
                    return self.change(ctx, Did::Deleted, AccountChange::DeleteProject { town });
                }
            },
        }
        Act::Stay
    }

    pub(super) fn acts_paste(&mut self, pasted: &str) {
        match &mut self.over {
            Some(Over::TransferSure(confirm, _) | Over::Delete(confirm)) => confirm.paste(pasted),
            Some(Over::Share(menu) | Over::Transfer(menu)) => menu.paste(pasted),
            Some(Over::Menu(menu)) => menu.paste(pasted),
            None => {}
        }
    }

    pub(super) fn acts_came(&mut self, ctx: &Ctx, came: Came) -> Act {
        let words = &ctx.words;
        match came {
            // The list of who it is shared with is shown again as the World
            // tells it, which comes a moment later.
            Came(Did::Shared, Ok(())) => {
                self.over = None;
                self.said = Some((words.project_share_done().to_string(), false));
            }
            Came(Did::Moved, Ok(())) => {
                self.over = None;
                self.said = Some((words.project_transfer_done().to_string(), false));
            }
            Came(Did::Deleted, Ok(())) => return Act::Back,
            Came(_, Err(why)) => {
                let why = text::first_line(&why);
                match &mut self.over {
                    Some(Over::TransferSure(confirm, _) | Over::Delete(confirm)) => confirm.failed(why),
                    _ => {
                        self.over = None;
                        self.said = Some((why, true));
                    }
                }
            }
        }
        Act::Stay
    }

    pub(super) fn acts_draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        match &mut self.over {
            Some(Over::Menu(menu)) => menu.draw(ctx, frame, area),
            Some(Over::Share(menu) | Over::Transfer(menu)) => menu.draw(ctx, frame, area),
            Some(Over::TransferSure(confirm, _) | Over::Delete(confirm)) => confirm.draw(ctx, frame, area),
            None => {}
        }
    }
}
