//! Navigation, confirmations and local actions. Nothing is deleted by
//! entering a list, filtering it or marking rows.

use super::{Area, Ask, Cleared, Confirm, Form, Menu, Storage, Update, entries::days, jobs};
use crate::{
    app::{Act, Ctx},
    pages::Page,
    text,
};
use fastctx_client::storage;
use fastctx_types::{
    Address,
    data::{CopyHeld, DataCall, OUTPUT_DAYS},
    storage::{Files, History},
};

pub(super) enum Dialog {
    Options(Menu<Action>),
    Ask(Box<Confirm>, Action),
    Limits(Box<Form>),
}

#[derive(Clone)]
pub(super) enum Action {
    Go(Area),
    Sync,
    Item(usize),
    Open,
    Location,
    SetLocation(Files),
    ChooseComputer,
    Computer(Option<String>),
    Archive,
    SetArchive(Option<String>),
    Range,
    PickDevice,
    Device(String),
    DeviceRange,
    SetRange(bool, Option<History>),
    CacheLimits,
    Pin(bool),
    Move,
    MoveTo(String),
    Keep(bool),
    Release,
    ChooseTalk,
    NewTalk,
    Draft(Address),
    Delete,
    Remove,
    ClearAll,
    ClearSome,
    Clear(Vec<CopyHeld>),
    Viewer,
    CleanViewer,
    Period(bool),
    Days(bool, u32),
    SetDays(bool, u32),
}

impl Storage {
    pub(super) fn confirm(&mut self, title: &str, text: impl Into<String>, go: &str, action: Action) {
        self.dialog = Some(Dialog::Ask(Box::new(Confirm::new(title, text, go).grave()), action));
    }

    pub(super) fn act(&mut self, ctx: &Ctx, action: Action) -> Act {
        use Action::*;
        let w = &ctx.words;
        match action {
            Go(area) => return Self::page(self.crumbs(ctx), area, self.account.clone(), self.device.clone()),
            Sync => return Act::Push(Page::View(Box::new(super::super::sync::SyncPage::new(self.crumbs(ctx))))),
            Item(at) => {
                self.selected = if self.marked.is_empty() { vec![at] } else { self.marked.iter().copied().collect() };
                return self.items(ctx);
            }
            ClearAll => return self.count(None),
            ClearSome => {
                let keys = self.selected.iter().filter_map(|&at| self.content.history[at].cached.clone()).collect();
                return self.count(Some(keys));
            }
            Clear(keys) => {
                let Some(view) = self.content.view.clone() else { return Act::Stay };
                let w = *w;
                return self.operation(Ask::new(move |world| async move {
                    let result = storage::cached(&world, &view, Some(keys), true)
                        .await
                        .map_err(|e| e.to_string())
                        .and_then(|report| {
                            if let Some(reason) = report.failed {
                                return Err(reason);
                            }
                            Ok(format!(
                                "{} {} · {}",
                                w.pick("已清理", "Cleared"),
                                report.scopes,
                                text::size(report.bytes)
                            ))
                        });
                    Update::Done(result)
                }));
            }
            Viewer => self.confirm(
                w.pick("清理浏览缓存", "Clear viewer cache"),
                w.pick(
                    "只移除本机的预览与缓存。对话和文件原件都会保留。",
                    "Remove local previews and viewer cache. Conversations and originals stay.",
                ),
                w.pick("清理", "Clear"),
                CleanViewer,
            ),
            CleanViewer => return self.operation(jobs::local(DataCall::ClearCache, *w)),
            Period(guest) => {
                let mut values = OUTPUT_DAYS.to_vec();
                if guest {
                    values.insert(0, 0);
                }
                let items =
                    values.into_iter().map(|n| crate::kit::panel::Item::new(days(w, n), Days(guest, n))).collect();
                let current = self.period(guest);
                self.dialog = Some(Dialog::Options(
                    Menu::new(w.pick("保留期限", "Retention"), items).on(|a| matches!(a,Days(_,n) if *n==current)),
                ));
            }
            Days(guest, n) => {
                let old = self.period(guest);
                if n != old && n != 0 && (old == 0 || n < old) {
                    self.confirm(
                        w.pick("缩短保留期限", "Shorten retention"),
                        format!(
                            "{} · {}",
                            days(w, n),
                            w.pick(
                                "超过期限的文件将被清理，无法恢复。",
                                "Files already past the limit will also be removed permanently."
                            )
                        ),
                        w.kit_save(),
                        SetDays(guest, n),
                    );
                } else if old != n {
                    return self.act(ctx, SetDays(guest, n));
                }
            }
            SetDays(guest, days) => {
                let call = if guest { DataCall::GuestDays { days } } else { DataCall::OutputDays { days: Some(days) } };
                return self.operation(jobs::local(call, *w));
            }
            Open | Move | MoveTo(_) | Keep(_) | Release | ChooseTalk | NewTalk | Draft(_) | Pin(_) | Delete
            | Remove => {
                return self.item_action(ctx, action);
            }
            other => return self.preference(ctx, other),
        }
        Act::Stay
    }
    fn period(&self, guest: bool) -> u32 {
        self.content.space.as_ref().map_or(0, |space| {
            if guest { space.local.as_ref().and_then(|s| s.guest_days).unwrap_or_default() } else { space.output_days }
        })
    }

    fn count(&mut self, only: Option<Vec<CopyHeld>>) -> Act {
        let Some(view) = self.content.view.clone() else { return Act::Stay };
        self.operation(Ask::new(move |world| async move {
            Update::Review(storage::cached(&world, &view, only, false).await.map_err(|e| e.to_string()))
        }))
    }
    pub(super) fn review(&mut self, ctx: &Ctx, report: Cleared) {
        let w = &ctx.words;
        if report.keys.is_empty() {
            self.say(w.pick("没有可清理的缓存", "No eligible history"), false);
            return;
        }
        let note = w.pick(
            "对话和原件保留。以后查看这些内容可能需要来源电脑在线。",
            "Conversations and originals stay. Reopening may require their source online.",
        );
        let size = text::size(report.bytes);
        let count = report.scopes;
        let message = format!("{} {count} · {size}\n{note}", w.pick("可清理的对话缓存", "Cached conversations"));
        self.confirm(
            w.pick("清理本机历史缓存", "Clear local history cache"),
            message,
            w.pick("清理缓存", "Clear cache"),
            Action::Clear(report.keys),
        );
    }
}
