//! The installed Claude Code's menu and the actions on a single login.

use crate::app::Ctx;
use crate::kit::panel::{Item, Menu};
use fastctx_types::logins::{
    Login,
    models::{DiscoveryIssue, ModelChange},
};
use ratatui::text::Line;

pub(super) fn status(ctx: &Ctx, login: &Login) -> Option<String> {
    let w = &ctx.words;
    let state = login.model_discovery.as_ref()?;
    let version = login.launcher.as_ref().and_then(|l| l.version.as_deref()).unwrap_or("–");
    let mut info = vec![format!("Claude Code {version}")];
    if let Some(time) = state.last_success {
        info.push(w.read_ago(&w.ago(time, ctx.now)));
    }
    if let Some(issue) = state.issue {
        info.push(
            match issue {
                DiscoveryIssue::Timeout => w.pick("探测超时", "Discovery timed out"),
                DiscoveryIssue::Missing => w.pick("未找到程序", "Program missing"),
                DiscoveryIssue::Unsupported => w.pick("版本不支持探测", "Unsupported version"),
                DiscoveryIssue::Invalid => w.pick("无法解析配置或清单", "Invalid settings or list"),
                DiscoveryIssue::Denied => w.pick("权限不足", "Permission denied"),
                DiscoveryIssue::Unavailable => w.pick("探测失败", "Discovery failed"),
            }
            .to_string(),
        );
        if state.last_success.is_some() {
            info.push(w.pick("已保留上次结果", "Previous results kept").to_owned());
        }
    } else if state.last_success.is_none() {
        info.push(w.pick("正在获取清单", "Loading models").to_owned());
    }
    Some(info.join(" · "))
}

pub(super) fn menu(ctx: &Ctx, login: &Login) -> Menu<Option<ModelChange>> {
    let w = &ctx.words;
    let mut items = Vec::new();
    let mut notes = Vec::new();
    if let Some(info) = status(ctx, login) {
        notes.push(Line::from(info));
        items.push(Item::new(w.pick("重新探测", "Refresh models"), Some(ModelChange::Refresh)));
    }
    items.push(Item::new(w.login_model_add(), None));
    let edits = login.model_edits.as_ref();
    for model in &login.models {
        let manual = edits.is_some_and(|e| e.added.contains(&model.model));
        let source = match (manual, model.discovered) {
            (true, true) => w.pick("手动添加 · 已探测", "Added · detected"),
            (false, true) => w.pick("自动探测", "Detected"),
            (true, false) => w.pick("手动添加", "Added"),
            (false, false) => "",
        };
        items.push(
            Item::new(
                w.new_place_remove(&model.display_name),
                Some(ModelChange::Remove { model: model.model.clone() }),
            )
            .about(source)
            .also(&model.model),
        );
    }
    if edits.is_some_and(|e| !e.is_empty()) {
        items.push(Item::new(w.login_model_reset(), Some(ModelChange::Reset)));
    }
    Menu::new(w.login_models(), items).saying(notes)
}
