//! Review the selected rows. File deletion, conversation deletion and
//! clearing this device's cache are distinct operations.

use super::{
    Area, Ask, Conversation, Dialog, Menu, Storage, Update,
    actions::Action,
    jobs::{self, FileChange},
};
use crate::{
    app::{Act, Ctx},
    kit::panel::Item,
    pages::{Page, talk::TalkPage},
    places::file::{self, Held, Thing},
    text,
};
use fastctx_client::storage;
use fastctx_types::{Address, data::DataCall, town::MachineWho};

fn address(row: &Conversation) -> Address {
    Address { resident: row.resident.clone(), machine: row.machine.clone() }
}

impl Storage {
    pub(super) fn items(&mut self, ctx: &Ctx) -> Act {
        let Some(&at) = self.selected.first() else { return Act::Stay };
        let w = &ctx.words;
        let one = self.selected.len() == 1;
        let mut items = Vec::new();
        let title = match self.area {
            Area::Devices => return self.act(ctx, Action::DeviceRange),
            Area::Files => {
                if one {
                    items.push(Item::new(w.pick("打开或另存", "Open or save"), Action::Open).key('o'));
                }
                if ctx.conversations {
                    items.push(Item::new(w.pick("添加到对话草稿", "Add to a draft"), Action::ChooseTalk).key('a'));
                    items.push(Item::new(w.pick("用于新对话", "Use in new conversation"), Action::NewTalk).key('n'));
                }
                let keep = self.selected.iter().any(|&id| !self.content.files[id].file.kept);
                let label = if keep {
                    w.pick("单独保留", "Keep separately")
                } else {
                    w.pick("取消单独保留", "Stop keeping separately")
                };
                items.push(Item::new(label, Action::Keep(keep)).key('p'));
                items.push(Item::new(w.pick("移动原件", "Move originals"), Action::Move).key('m'));
                items.push(Item::new(w.pick("删除原件", "Delete originals"), Action::Delete).grave().key('d'));
                self.content.files[at].file.file.name.clone()
            }
            Area::History => {
                let Some(d) = self.chosen_device() else { return Act::Stay };
                if one && ctx.conversations {
                    items.push(Item::new(w.key_talk(), Action::Open).key('o'))
                }
                let pins = self.content.view.as_ref().and_then(|v| v.policy.pinned.get(&d.id));
                let add =
                    self.selected.iter().any(|&id| pins.is_none_or(|p| !p.contains(&self.content.history[id].key)));
                let label = if add {
                    w.pick("单独保留", "Pin history")
                } else {
                    w.pick("取消单独保留", "Unpin history")
                };
                items.push(Item::new(label, Action::Pin(add)).about(d.name.to_string()).key('p'));
                if d.here && self.selected.iter().all(|&id| self.content.history[id].cached.is_some()) {
                    items.push(Item::new(w.pick("清理本机缓存", "Clear local cache"), Action::ClearSome).key('c'));
                }
                items.push(Item::new(w.pick("删除对话", "Delete conversations"), Action::Delete).grave().key('d'));
                self.content.history[at].title.clone()
            }
            Area::Working | Area::Disk => return self.act(ctx, Action::Delete),
            Area::Overview => return Act::Stay,
        };
        let title = if one { title } else { format!("{} {}", w.pick("已选", "Selected"), self.selected.len()) };
        self.dialog = Some(Dialog::Options(Menu::new(title, items)));
        Act::Stay
    }

    pub(super) fn item_action(&mut self, ctx: &Ctx, action: Action) -> Act {
        let w = &ctx.words;
        let Some(&at) = self.selected.first() else { return Act::Stay };
        match action {
            Action::Delete => return self.warn(ctx),
            Action::Remove => return self.remove(ctx),
            _ => {}
        }
        let Some(view) = self.content.view.as_ref() else { return Act::Stay };
        let choice = match action {
            Action::Pin(add) => {
                let Some(device) = self.chosen_device() else { return Act::Stay };
                let mut p = view.policy.clone();
                let keys = p.pinned.entry(device.id.clone()).or_default();
                for &i in &self.selected {
                    let key = &self.content.history[i].key;
                    if add {
                        keys.insert(key.clone());
                    } else {
                        keys.remove(key);
                    }
                }
                return self.store(p, ctx);
            }
            Action::Open if self.area == Area::History => {
                let row = &self.content.history[at];
                if let Some(world) = &ctx.world {
                    for machine in &world.who.machines {
                        let MachineWho::Answered { reply, .. } = machine else { continue };
                        if let Some(r) = reply
                            .residents
                            .iter()
                            .find(|r| r.about.id == row.resident && r.about.machine == row.machine)
                        {
                            let page = TalkPage::new(
                                r.clone(),
                                row.project.as_ref().map(ToString::to_string),
                                Some(world.here.clone()),
                            );
                            return Act::Push(Page::Talk(Box::new(page)));
                        }
                    }
                }
                self.say(w.pick("对话暂不可用", "Conversation unavailable"), true);
                return Act::Stay;
            }
            Action::Open => {
                let entry = &self.content.files[at].file;
                let thing = Thing {
                    held: Held::Attachment(entry.download().into()),
                    name: entry.file.name.clone(),
                    mime: Some(entry.file.media_type.clone()),
                    size: Some(entry.file.size),
                };
                return file::things_page(self.crumbs(ctx), vec![thing], 0).map_or(Act::Stay, Act::Push);
            }
            Action::Move => {
                let targets: Vec<_> = view
                    .devices
                    .iter()
                    .filter(|d| {
                        d.online
                            && d.computer
                            && self.selected.iter().any(|&i| self.content.files[i].file.computer != d.id)
                    })
                    .map(|d| Item::new(d.name.to_string(), Action::MoveTo(d.id.clone())))
                    .collect();
                if targets.is_empty() {
                    self.say(w.pick("没有其他在线存储电脑", "No other storage computer online"), true);
                } else {
                    self.dialog = Some(Dialog::Options(Menu::new(w.pick("移动到", "Move to"), targets).finding()));
                }
                return Act::Stay;
            }
            Action::MoveTo(id) => FileChange::Move(id),
            Action::NewTalk => {
                let view = std::sync::Arc::new(view.clone());
                let files = self
                    .selected
                    .iter()
                    .map(|&i| crate::places::stored::Original {
                        view: view.clone(),
                        entry: std::sync::Arc::new(self.content.files[i].clone()),
                    })
                    .collect();
                return Act::Push(Page::View(Box::new(crate::places::new_talk::NewTalkPage::with_originals(
                    ctx, files,
                ))));
            }
            Action::ChooseTalk => {
                let view = view.clone();
                self.reading = true;
                return Act::Ask(Ask::new(move |world| async move {
                    Update::ChooseTalk(storage::histories(&world, &view).await.map_err(|e| e.to_string()))
                }));
            }
            Action::Draft(who) => FileChange::Draft(who),
            Action::Keep(false) if self.selected.iter().any(|&i| self.content.files[i].file.uses.is_empty()) => {
                self.confirm(
                    w.pick("取消单独保留", "Stop keeping separately"),
                    w.pick(
                        "没有关联对话的原件会被永久删除。",
                        "Originals with no linked conversations will be permanently deleted.",
                    ),
                    w.pick("取消保留并删除", "Unkeep and delete"),
                    Action::Release,
                );
                return Act::Stay;
            }
            Action::Release => FileChange::Keep(false),
            Action::Keep(value) => FileChange::Keep(value),
            _ => return Act::Stay,
        };
        self.change_files(ctx, choice)
    }

    fn change_files(&mut self, ctx: &Ctx, change: FileChange) -> Act {
        let Some(view) = self.content.view.clone() else { return Act::Stay };
        let entries = self.selected.iter().map(|&i| self.content.files[i].clone()).collect();
        self.operation(jobs::files(view, entries, change, ctx.words))
    }

    pub(super) fn choose_talk(&mut self, ctx: &Ctx, items: Vec<Conversation>) {
        let w = &ctx.words;
        let choices: Vec<_> = items
            .iter()
            .filter(|c| !c.archived)
            .map(|c| {
                Item::new(&c.title, Action::Draft(address(c))).about(c.machine.to_string()).also(c.resident.to_string())
            })
            .collect();
        if choices.is_empty() {
            self.say(w.pick("没有可用的对话", "No available conversation"), true);
        } else {
            self.dialog = Some(Dialog::Options(
                Menu::new(w.pick("添加到草稿，不发送", "Add to draft without sending"), choices).finding(),
            ));
        }
    }
}

impl Storage {
    fn warn(&mut self, ctx: &Ctx) -> Act {
        let w = &ctx.words;
        let count = self.selected.len();
        let (label, impact) = match self.area {
            Area::Disk | Area::History => {
                if self.area == Area::Disk
                    && let Some(space) = &self.content.space
                    && let Some(why) = self.selected.iter().find_map(|&i| space.conversations[i].held.clone())
                {
                    self.say(crate::problem::said(w, &why), true);
                    return Act::Stay;
                }
                (w.pick("删除对话","Delete conversations"),w.pick("对话及副本将从所有设备删除。没有单独保留且不再使用的原件也会删除。","Delete conversations and copies everywhere. Unused originals will also be removed unless kept separately."))
            }
            Area::Working => {
                let Some(local) = self.content.space.as_ref().and_then(|s| s.local.as_ref()) else { return Act::Stay };
                if self.selected.iter().any(|&i| local.rooms[i].busy) {
                    self.say(w.pick("选中的目录仍在使用中", "Selected folders are in use"), true);
                    return Act::Stay;
                }
                (
                    w.pick("清理临时文件", "Clear working files"),
                    w.pick(
                        "永久清空所选目录。对话和原件保留。",
                        "Empty the selected folders permanently. Conversations and originals stay.",
                    ),
                )
            }
            Area::Files => {
                let size =
                    self.selected.iter().map(|&i| self.content.files[i].file.file.size).fold(0u64, u64::saturating_add);
                let uses: usize = self.selected.iter().map(|&i| self.content.files[i].file.uses.len()).sum();
                let prompt = format!("{} · {count} · {}", w.pick("删除原件", "Delete originals"), text::size(size));
                self.confirm(
                    &prompt,
                    format!(
                        "{} {uses}\n{}",
                        w.pick("关联附件", "Attachments"),
                        w.pick(
                            "无法撤销，关联对话将不能再打开这些文件。",
                            "Linked conversations will lose access to these files permanently."
                        )
                    ),
                    w.pick("删除", "Delete"),
                    Action::Remove,
                );
                return Act::Stay;
            }
            _ => return Act::Stay,
        };
        self.confirm(&format!("{label} · {count}"), impact, label, Action::Remove);
        Act::Stay
    }

    fn remove(&mut self, ctx: &Ctx) -> Act {
        let call = match self.area {
            Area::Files => return self.change_files(ctx, FileChange::Delete),
            Area::History => {
                let Some(who) = self.account.clone() else { return Act::Stay };
                let entries = self.selected.iter().map(|&i| address(&self.content.history[i])).collect();
                return self.operation(jobs::delete(who, entries, ctx.words));
            }
            Area::Working => {
                let Some(local) = self.content.space.as_ref().and_then(|s| s.local.as_ref()) else { return Act::Stay };
                DataCall::ClearScratch { rooms: self.selected.iter().map(|&i| local.rooms[i].key.clone()).collect() }
            }
            Area::Disk => {
                let Some(space) = &self.content.space else { return Act::Stay };
                DataCall::Delete { names: self.selected.iter().map(|&i| space.conversations[i].name.clone()).collect() }
            }
            _ => return Act::Stay,
        };
        self.operation(jobs::local(call, ctx.words))
    }
}
