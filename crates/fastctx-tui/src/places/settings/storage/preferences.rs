//! Edit one revision of the active account. Individual device ranges
//! always take precedence over the default, except on the archive host.

use super::{Area, Dialog, Form, History, Menu, Storage, actions::Action, jobs};
use crate::{
    app::{Act, Ctx},
    kit::{fields::Field, panel::Item},
    pages::{List, quiet},
};
use fastctx_types::storage::{Device, Files, Policy};

fn choice(ctx: &Ctx, d: &Device, action: Action) -> Item<Action> {
    let w = &ctx.words;
    let where_ = if d.here {
        w.pick("本机", "Here")
    } else if d.online {
        w.pick("在线", "Online")
    } else {
        w.pick("离线", "Offline")
    };
    Item::new(d.name.to_string(), action).about(where_)
}

impl Storage {
    pub(super) fn store(&mut self, policy: Policy, ctx: &Ctx) -> Act {
        let Some(view) = self.content.view.clone() else { return Act::Stay };
        self.operation(jobs::save(view, policy, ctx.words))
    }
    pub(super) fn preference(&mut self, ctx: &Ctx, action: Action) -> Act {
        let Some(view) = &self.content.view else { return Act::Stay };
        let w = &ctx.words;
        let mut p = view.policy.clone();
        let show = match action {
            Action::Location => {
                let items = vec![
                    Item::new(w.pick("电脑就地保存", "Keep on sender"), Action::SetLocation(Files::Sender)),
                    Item::new(
                        w.pick("统一用存储电脑", "Use one storage computer"),
                        Action::SetLocation(Files::Designated),
                    ),
                    Item::new(w.pick("选择存储电脑", "Select storage computer"), Action::ChooseComputer),
                ];
                Menu::new(w.pick("文件存放位置", "File storage"), items)
                    .on(|a| matches!(a,Action::SetLocation(where_) if *where_==p.files))
                    .saying(vec![quiet(
                        ctx,
                        w.pick(
                            "手机直接发往存储电脑。只影响新文件。",
                            "Phones use the storage computer. Applies to new files.",
                        ),
                    )])
            }
            Action::SetLocation(files) => {
                p.files = files;
                return self.store(p, ctx);
            }
            Action::Computer(id) => {
                p.computer = id;
                return self.store(p, ctx);
            }
            Action::SetArchive(id) => {
                p.archive = id;
                return self.store(p, ctx);
            }
            Action::Archive | Action::ChooseComputer => {
                let archive = matches!(action, Action::Archive);
                let pick = |id| if archive { Action::SetArchive(id) } else { Action::Computer(id) };
                let title = if archive {
                    w.pick("长期保存电脑", "History computer")
                } else {
                    w.pick("存储电脑", "Storage computer")
                };
                let first = if archive {
                    w.pick("不指定", "No dedicated computer")
                } else {
                    w.pick("自动选择", "Automatic")
                };
                let mut items = vec![Item::new(first, pick(None))];
                items.extend(
                    view.devices.iter().filter(|d| d.computer).map(|d| choice(ctx, d, pick(Some(d.id.clone())))),
                );
                Menu::new(title, items).on(|a| match a {
                    Action::SetArchive(id) => *id == p.archive,
                    Action::Computer(id) => *id == p.computer,
                    _ => false,
                })
            }
            Action::PickDevice => {
                let items = view.devices.iter().map(|d| choice(ctx, d, Action::Device(d.id.clone()))).collect();
                Menu::new(w.pick("选择设备", "Choose device"), items)
                    .on(|a| matches!(a,Action::Device(id) if self.chosen_device().is_some_and(|d|d.id==*id)))
            }
            Action::Device(id) => {
                self.device = Some(id);
                self.marked.clear();
                self.list = List::default();
                return Act::Stay;
            }
            Action::Range | Action::DeviceRange => {
                let devices = matches!(action, Action::DeviceRange);
                let target = if devices { self.selected.first().and_then(|&i| view.devices.get(i)) } else { None };
                let current = target.map_or(Some(p.history), |d| p.devices.get(&d.id).copied());
                if devices && self.selected.iter().all(|&i| Some(&view.devices[i].id) == p.archive.as_ref()) {
                    return self.preference(ctx, Action::Archive);
                }
                let mut items = Vec::new();
                if devices {
                    items.push(
                        Item::new(w.pick("跟随默认", "Use default"), Action::SetRange(true, None))
                            .about(w.history_range(p.history)),
                    )
                }
                let modes = std::iter::once(History::OnDemand)
                    .chain([3, 7, 30, 90].map(|days| History::Recent { days }))
                    .chain([History::All]);
                items.extend(modes.map(|h| Item::new(w.history_range(h), Action::SetRange(devices, Some(h)))));
                let note = if devices {
                    w.pick(
                        "长期保存电脑始终保留全部对话。",
                        "The designated history computer always keeps all history.",
                    )
                } else {
                    w.pick("未单独设置的设备将跟随此选项。", "Applies to devices without an override.")
                };
                Menu::new(Area::History.name(w), items)
                    .on(|a| matches!(a,Action::SetRange(_,mode) if *mode==current))
                    .saying(vec![quiet(ctx, note)])
            }
            Action::SetRange(per_device, mode) => {
                if per_device {
                    for &i in &self.selected {
                        let id = &view.devices[i].id;
                        if Some(id) == p.archive.as_ref() {
                            continue;
                        }
                        if let Some(h) = mode {
                            p.devices.insert(id.clone(), h);
                        } else {
                            p.devices.remove(id);
                        }
                    }
                } else if let Some(h) = mode {
                    p.history = h;
                }
                return self.store(p, ctx);
            }
            Action::CacheLimits => {
                let fields = vec![
                    Field::text(
                        "age",
                        w.pick("闲置天数", "Inactive days"),
                        &p.cache_days.map(|n| n.to_string()).unwrap_or_default(),
                    )
                    .hint(w.pick(
                        "留空不限。仅清理超出历史范围的缓存。",
                        "Leave empty for no limit. Only inactive history outside your selection is cleared.",
                    )),
                    Field::text(
                        "size",
                        w.pick("每台设备的缓存上限（MiB）", "Cache per device (MiB)"),
                        &p.cache_mib.map(|n| n.to_string()).unwrap_or_default(),
                    ),
                ];
                self.dialog = Some(Dialog::Limits(Box::new(Form::new(
                    w.pick("历史缓存上限", "Cache limits"),
                    w.kit_save(),
                    fields,
                ))));
                return Act::Stay;
            }
            _ => return Act::Stay,
        };
        self.dialog = Some(Dialog::Options(if show.len() > 10 { show.finding() } else { show }));
        Act::Stay
    }

    pub(super) fn limits(&mut self, ctx: &Ctx, form: &mut Form) -> Act {
        let Some(view) = &self.content.view else { return Act::Stay };
        let mut p = view.policy.clone();
        let age = form.text("age");
        let size = form.text("size");
        let age = if age.is_empty() { None } else { Some(age.parse::<u16>().unwrap_or(0)) };
        let size = if size.is_empty() { None } else { Some(size.parse::<u64>().unwrap_or(0)) };
        if size == Some(0) || age == Some(0) {
            let key = if age == Some(0) { "age" } else { "size" };
            form.wrong(key, ctx.words.pick("请填写正整数或留空", "Use a positive integer or leave empty"));
            return Act::Stay;
        }
        p.cache_days = age;
        p.cache_mib = size;
        self.store(p, ctx)
    }
}
