//! The list and its detail pane share the same selected item. Indices
//! address the loaded directory, never a filtered row number.
use super::{Area, Storage, actions::Action};
use crate::{app::Ctx, text, words::Words};
use fastctx_types::storage::{Files, Received};

pub(super) struct LineItem {
    pub action: Action,
    pub name: String,
    pub tail: String,
    pub detail: Vec<String>,
}

impl LineItem {
    pub(super) fn new(
        action: Action,
        name: impl Into<String>,
        tail: impl Into<String>,
        detail: impl Into<String>,
    ) -> Self {
        Self { action, name: name.into(), tail: tail.into(), detail: vec![detail.into()] }
    }
    pub(super) fn extra(mut self, note: impl Into<String>) -> Self {
        self.detail.push(note.into());
        self
    }
}

pub(super) fn days(w: &Words, n: u32) -> String {
    if n == 0 { w.pick("不自动清理", "Never").into() } else { format!("{} {}", n, w.pick("天", "days")) }
}

impl Storage {
    pub(super) fn entries(&self, ctx: &Ctx) -> Vec<LineItem> {
        let w = &ctx.words;
        let mut rows = match self.area {
            Area::Overview => self.overview(ctx),
            Area::Devices => self.devices(w),
            Area::History => self.history(w),
            Area::Files => self.files(w),
            Area::Disk => self.disk(w),
            Area::Working => self.working(w),
        };
        let query = self.narrow.query().trim().to_lowercase();
        if !query.is_empty() {
            rows.retain(|row| {
                row.name.to_lowercase().contains(&query)
                    || row.tail.to_lowercase().contains(&query)
                    || row.detail.iter().any(|s| s.to_lowercase().contains(&query))
            });
        }
        rows
    }
    fn overview(&self, ctx: &Ctx) -> Vec<LineItem> {
        let w = &ctx.words;
        let mut result = Vec::new();
        if let Some(view) = self.content.view.as_ref().filter(|v| v.supported) {
            let p = &view.policy;
            let name = |id: &String| {
                view.devices
                    .iter()
                    .find(|d| d.id == *id)
                    .map_or(w.pick("不可用", "Unavailable"), |d| d.name.as_str())
            };
            let place = p.computer.as_ref().or(view.default_computer.as_ref()).map_or(w.pick("未选择", "None"), name);
            let archive = p.archive.as_ref().map_or(w.pick("不指定", "None"), name);
            let location = if p.files == Files::Sender {
                w.pick("电脑就地保存", "On sender")
            } else {
                w.pick("统一存放", "One computer")
            };
            result.extend([
                LineItem::new(Action::Go(Area::Files),Area::Files.name(w),location,w.pick("查看、移动、保留、另存或复用原件。文件不会随对话历史自动复制。","Review, move, keep, save or reuse originals. No automatic file copies.")),
                LineItem::new(Action::Location,w.pick("文件存放位置","Upload location"),place,w.pick("手机直接上传到存储电脑。电脑可以就地保存或使用同一台存储电脑。设置只影响新文件。","Phones upload to the storage computer. Computers can keep their own uploads or send them there. Applies to new uploads.")),
                LineItem::new(Action::Go(Area::History),Area::History.name(w),w.pick("查看","Browse"),w.pick("查看历史，按设备单独保留对话或清理本机缓存。","Browse histories, keep individual conversations per device or clear local caches.")),
                LineItem::new(Action::Go(Area::Devices),Area::Devices.name(w),view.devices.len().to_string(),w.pick("选择每台设备自动保存的对话，或批量设置。","Choose the history for each device, individually or together.")),
                LineItem::new(Action::Archive,w.pick("长期保存电脑","History computer"),archive,w.pick("自动保存全部可读历史。删除对话及撤销访问权时，副本也会移除。","Keeps all readable history. Copies are removed on deletion or loss of access.")),
                LineItem::new(Action::Range,w.pick("默认历史范围","Default history"),w.history_range(p.history),w.pick("没有单独设置的设备跟随此选项。","Applies to devices without their own setting.")),
                LineItem::new(Action::CacheLimits,w.pick("历史缓存上限","Cache limits"),p.cache_mib.map(|n|text::size(n.saturating_mul(1048576))).unwrap_or_else(||w.pick("不限大小","Unlimited size").into()),w.pick("只有超出同步范围且未单独保留的历史会被清理。","Only histories outside the selected range and not individually pinned are cleared.")),
                LineItem::new(Action::ClearAll,w.pick("清理本机历史缓存","Clear history cache"),w.pick("先查看","Review"),w.pick("只影响本机缓存。对话、原件、计划与笔记保留。","Only the cache on this device. Conversations, originals, plans and notes stay.")),
            ]);
        }
        result.push(LineItem::new(
            Action::Go(Area::Disk),
            Area::Disk.name(w),
            w.here_open(),
            w.pick(
                "查看用量，设置保留期限，清理浏览缓存和临时文件。",
                "Check disk usage, set retention and clear the viewer cache or working files.",
            ),
        ));
        if let Some(who) = &self.account {
            let memory = ctx.world.as_ref().is_some_and(|world| {
                world
                    .accounts
                    .hubs
                    .iter()
                    .any(|h| h.hub == who.id && h.automatic_memory && !h.history.contains(&who.account))
            });
            result.push(LineItem::new(
                Action::Sync,
                w.here_sync(),
                w.here_open(),
                if memory {
                    w.pick(
                        "项目、记忆、计划、技能及偏好会自动同步。",
                        "Projects, memories, plans, skills and preferences sync automatically.",
                    )
                } else {
                    w.pick(
                        "项目、笔记、计划、技能及偏好会自动同步。",
                        "Projects, notes, plans, skills and preferences sync automatically.",
                    )
                },
            ));
        }
        result
    }

    fn devices(&self, w: &Words) -> Vec<LineItem> {
        let Some(view) = &self.content.view else { return vec![] };
        view.devices
            .iter()
            .enumerate()
            .map(|(i, d)| {
                let p = &view.policy;
                let range = w.history_range(p.history_on(&d.id));
                let mut tags = vec![if d.here {
                    w.pick("本机", "This device")
                } else if d.online {
                    w.pick("在线", "Online")
                } else {
                    w.pick("离线", "Offline")
                }];
                if p.archive.as_ref() == Some(&d.id) {
                    tags.push(w.pick("长期保存", "History computer"))
                }
                if p.computer.as_ref().or(view.default_computer.as_ref()) == Some(&d.id) {
                    tags.push(w.pick("存储电脑", "Storage computer"))
                }
                let count = p.pinned.get(&d.id).map_or(0, |s| s.len());
                LineItem::new(Action::Item(i), d.name.to_string(), range, tags.join(" · "))
                    .extra(format!("{} {count}", w.pick("单独保留", "Pinned")))
            })
            .collect()
    }

    fn files(&self, w: &Words) -> Vec<LineItem> {
        self.content
            .files
            .iter()
            .enumerate()
            .map(|(i, entry)| {
                let file = &entry.file;
                let way = match file.received {
                    Received::Local => w.pick("就地保存", "Local"),
                    Received::Direct => w.pick("直连", "Direct"),
                    Received::Relay => w.pick("中枢转发", "Hub relay"),
                };
                let tag = if file.kept {
                    w.pick("单独保留", "Kept")
                } else {
                    w.pick("随最后一段关联对话删除", "Removed with the last linked conversation")
                };
                let mut row = LineItem::new(
                    Action::Item(i),
                    &file.file.name,
                    format!("{}  {}", file.name, text::size(file.file.size)),
                    format!("{} · {way}", file.name),
                )
                .extra(format!("{} · {tag}", text::size(file.file.size)))
                .extra(file.original.id.to_string())
                .extra(format!("{}  {}", w.pick("关联附件", "Attachments"), file.uses.len()));
                for used in file.uses.iter().take(8) {
                    row = row.extra(used.conversation.tag());
                }
                row
            })
            .collect()
    }

    fn history(&self, w: &Words) -> Vec<LineItem> {
        let Some(view) = &self.content.view else { return vec![] };
        let mut rows = vec![LineItem::new(
            Action::PickDevice,
            w.pick("设备", "Device"),
            self.chosen_device().map_or("–", |d| d.name.as_str()),
            w.pick("选择单独保留这些对话的设备。", "Choose where to keep individual conversations."),
        )];
        let Some(device) = self.chosen_device() else { return rows };
        let pinned = view.policy.pinned.get(&device.id);
        let range = w.history_range(view.policy.history_on(&device.id));
        rows.extend(self.content.history.iter().enumerate().map(|(i, h)| {
            let status = if device.name == h.machine {
                w.pick("来源", "Source")
            } else if pinned.is_some_and(|s| s.contains(&h.key)) {
                w.pick("单独保留", "Pinned")
            } else if device.here && h.cached.is_some() {
                w.pick("缓存", "Cached")
            } else if device.here && h.readable {
                w.pick("本机有副本", "Local copy")
            } else {
                &range
            };
            let mut row = LineItem::new(Action::Item(i), &h.title, status, format!("{}@{}", h.resident, h.machine))
                .extra(format!(
                    "{} · {}",
                    h.agent,
                    h.project.as_ref().map_or(w.pick("无项目", "No project"), |p| p.as_str())
                ));
            if h.archived {
                row = row.extra(w.pick("已归档", "Archived"))
            }
            if h.bytes > 0 {
                row = row.extra(format!("{}  {}", w.pick("本机", "Here"), text::size(h.bytes)))
            }
            row
        }));
        rows
    }
}
