//! A plan's summary and a goal's reviewer are configured from their
//! respective pages. No selection is inherited from another feature.

use super::Of;
use crate::{
    app::{Act, Ctx},
    kit::{
        fields::{Field, Form, Formed},
        panel::{Chose, Item, Menu},
        scroll::Scroll,
    },
    pages::Page,
    paint::{self, Row},
    text,
    view::{Ask, Got, Sub, View},
};
use crossterm::event::{KeyCode, KeyEvent};
use fastctx_client::background::request;
use fastctx_types::{
    AccountName, HubName,
    background::{Action, Answer, Role, View as Selection},
    memories::Choice,
};
use ratatui::{Frame, layout::Rect, text::Line};

pub(super) fn available(ctx: &Ctx, of: &Of) -> bool {
    let (Some(hub), Some(account)) = of.account(ctx) else { return false };
    ctx.world.as_ref().is_some_and(|world| {
        world.accounts.hubs.iter().any(|h| h.name == hub && h.background_codex && h.logins.contains(&account))
    })
}

pub(super) fn open(ctx: &Ctx, of: &Of, role: Role) -> Act {
    let (Some(hub), Some(account)) = of.account(ctx) else { return Act::Stay };
    if !available(ctx, of) {
        return Act::Stay;
    }
    assignment(ctx, hub, account, role, of.crumbs.clone(), Some(of.clone()))
}

pub(crate) fn assignment(
    ctx: &Ctx,
    hub: HubName,
    account: AccountName,
    role: Role,
    mut crumbs: Vec<String>,
    of: Option<Of>,
) -> Act {
    let name = match role {
        Role::Plan => ctx.words.pick("计划概览", "Plan summary"),
        Role::Goal => ctx.words.pick("目标复核", "Goal review"),
    };
    crumbs.push(name.to_owned());
    Act::Push(Page::View(Box::new(Assignment {
        account,
        hub,
        of,
        role,
        crumbs,
        selection: None,
        card: None,
        picking: None,
        form: None,
        note: None,
        busy: false,
        scroll: Scroll::default(),
    })))
}

struct Assignment {
    hub: HubName,
    account: AccountName,
    of: Option<Of>,
    role: Role,
    crumbs: Vec<String>,
    selection: Option<Selection>,
    card: Option<Box<crate::plan_brief::Update>>,
    picking: Option<Menu<Choice>>,
    form: Option<(Choice, Form)>,
    note: Option<String>,
    busy: bool,
    scroll: Scroll,
}

struct Came(Result<Answer, String>);

impl Assignment {
    fn ask(&mut self, action: Action) -> Ask {
        self.busy = true;
        let (hub, account) = (self.hub.clone(), self.account.clone());
        Ask::new(
            move |world| async move { Came(request(&world, &hub, &account, action).await.map_err(|e| e.to_string())) },
        )
    }
    fn configure(&mut self, ctx: &Ctx, choice: Choice) {
        let w = &ctx.words;
        let prior = self
            .selection
            .as_ref()
            .and_then(|v| v.settings.as_ref())
            .map(|s| &s.runner)
            .filter(|r| r.dir == choice.runner.dir && r.device == choice.runner.device);
        let automatic = || vec![(w.pick("自动", "Automatic").to_string(), String::new())];
        let mut models = automatic();
        models.extend(choice.models.iter().map(|id| (id.clone(), id.clone())));
        let mut levels = automatic();
        for e in choice.efforts.values().flatten() {
            if !levels.iter().any(|(_, v)| v == e) {
                levels.push((e.clone(), e.clone()));
            }
        }
        let mut fields = vec![
            Field::choice(
                "model",
                w.pick("型号", "Model"),
                models,
                prior.and_then(|r| r.model.as_deref()).unwrap_or(""),
            ),
            Field::choice(
                "effort",
                w.pick("推理强度", "Effort"),
                levels,
                prior.and_then(|r| r.effort.as_deref()).unwrap_or(""),
            ),
        ];
        if self.role == Role::Plan {
            let draw = self.selection.as_ref().and_then(|v| v.settings.as_ref()).is_none_or(|s| s.illustrated());
            fields.push(Field::toggle("illustrate", w.pick("绘制插图", "Draw illustrations"), draw));
        }
        self.form = Some((
            choice,
            Form::new(w.pick("选择登录", "Choose a login"), w.pick("保存并开启", "Save and enable"), fields),
        ));
    }

    fn note(&self, ctx: &Ctx) -> &'static str {
        let w = &ctx.words;
        match self.role {
            Role::Plan => w.pick(
                "计划智能体把新版计划整理成最多五个步骤。关闭绘制插图后只生成文字，节省绘图用量。此设置适用于本账号的所有对话，终端始终只显示文字。",
                "The plan agent summarizes each new plan in up to five steps. Turn off illustrations to skip drawing calls. Applies across this account. The terminal always displays text only.",
            ),
            Role::Goal => w.pick(
                "本网络中，此账号的所有对话共用这个设置。工作意外停止或智能体报告阻碍时，复核智能体会检查目标、计划和近期工作。使用所选登录的额度。关闭复核不影响目标。",
                "Applies to this account across the network. On an unexpected stop or blocker, the reviewer checks the goal, plan and recent work using this login’s allowance. Goals work without it.",
            ),
        }
    }
}

impl View for Assignment {
    fn start(&mut self, _: &Ctx) -> Vec<Ask> {
        vec![self.ask(Action::View { role: self.role })]
    }
    fn subs(&self, ctx: &Ctx, top: bool) -> Vec<Sub> {
        if top && self.role == Role::Plan {
            self.of.as_ref().and_then(|of| crate::plan_brief::subscribe(ctx, &of.address)).into_iter().collect()
        } else {
            Vec::new()
        }
    }
    fn typing(&self) -> bool {
        self.picking.is_some() || self.form.is_some()
    }
    fn got(&mut self, ctx: &Ctx, got: Got) -> Act {
        let got = match got.downcast::<crate::plan_brief::Update>() {
            Ok(card) => {
                self.card = Some(card);
                return Act::Stay;
            }
            Err(other) => other,
        };
        let Ok(event) = got.downcast::<Came>() else { return Act::Stay };
        let Came(reply) = *event;
        self.busy = false;
        self.note = None;
        match reply {
            Ok(Answer::View { view }) => self.selection = Some(view),
            Ok(Answer::Logins { choices }) if choices.is_empty() => {
                self.note = Some(ctx.words.pick("没有可用的工作台登录", "No eligible workbench login").to_string());
            }
            Ok(Answer::Logins { choices }) => {
                let items = choices
                    .into_iter()
                    .map(|c| {
                        let dir = c.runner.dir.display().to_string();
                        Item::new(format!("{} · {}", c.runner.machine, c.name.as_deref().unwrap_or(&dir)), c).about(dir)
                    })
                    .collect();
                self.picking = Some(Menu::new(ctx.words.pick("选择登录", "Choose login"), items).finding());
            }
            Ok(Answer::Saved) => {
                self.form = None;
                return Act::Ask(self.ask(Action::View { role: self.role }));
            }
            Err(error) => {
                let why = crate::problem::said(&ctx.words, &error);
                if let Some((_, form)) = &mut self.form {
                    form.failed(why);
                } else {
                    self.note = Some(why);
                }
            }
            _ => {}
        }
        Act::Stay
    }
    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        if let Some(menu) = &mut self.picking {
            match menu.key(&key) {
                Chose::Nothing => {}
                Chose::Left => self.picking = None,
                Chose::Took(choice) => {
                    self.picking = None;
                    self.configure(ctx, choice);
                }
            }
            return Act::Stay;
        }
        if let Some((choice, form)) = &mut self.form {
            match form.key(ctx, &key) {
                Formed::Left => self.form = None,
                Formed::Nothing => {}
                Formed::Send => {
                    let mut runner = choice.runner.clone();
                    let model = form.text("model");
                    let effort = form.text("effort");
                    if !effort.is_empty() && !choice.efforts.get(&model).is_some_and(|list| list.contains(&effort)) {
                        form.wrong("effort", ctx.words.pick("请选择型号支持的强度", "Choose a supported effort"));
                        return Act::Stay;
                    }
                    runner.model = (!model.is_empty()).then_some(model);
                    runner.effort = (!effort.is_empty()).then_some(effort);
                    let illustrate = (self.role == Role::Plan).then(|| form.on("illustrate"));
                    form.working(ctx);
                    let expected = self.selection.as_ref().and_then(|v| v.version);
                    return Act::Ask(self.ask(Action::Configure { role: self.role, expected, runner, illustrate }));
                }
            }
            return Act::Stay;
        }
        if self.scroll.key(&key) {
            return Act::Stay;
        }
        if matches!(key.code, KeyCode::Esc | KeyCode::Backspace) {
            return Act::Back;
        }
        if self.busy {
            return Act::Stay;
        }
        match key.code {
            KeyCode::Char('c') if self.selection.is_some() => Act::Ask(self.ask(Action::Logins)),
            KeyCode::Char('t') => {
                let Some(Selection { version: Some(version), settings: Some(settings) }) = &self.selection else {
                    return Act::Stay;
                };
                Act::Ask(self.ask(Action::Enable { role: self.role, expected: *version, on: !settings.on }))
            }
            KeyCode::Char('r') => Act::Ask(self.ask(Action::View { role: self.role })),
            _ => Act::Stay,
        }
    }
    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        use crate::design::Role as Ink;
        let w = &ctx.words;
        let look = &ctx.look;
        let parts = paint::frame(area);
        let mut rows = vec![];
        let mut add = |message: &str, ink| {
            rows.extend(text::wrap_plain(message, look.text(ink), parts.body.width as usize).into_iter().map(Row::new))
        };
        let s = self.selection.as_ref().and_then(|s| s.settings.as_ref());
        if let Some(s) = s {
            add(
                &format!(
                    "{} · {} · {}",
                    if s.on { w.kit_on() } else { w.kit_off() },
                    s.runner.machine,
                    s.runner.model.as_deref().unwrap_or(w.pick("自动选择", "Automatic"))
                ),
                Ink::Text,
            );
            add(&text::fit_tail(&s.runner.dir.display().to_string(), parts.body.width as usize), Ink::Muted);
            if self.role == Role::Plan {
                let format = if s.illustrated() {
                    w.pick("生成文字和插图", "Generate steps and illustrations")
                } else {
                    w.pick("仅生成文字", "Generate text only")
                };
                add(format, Ink::Muted);
            }
        } else if self.selection.is_some() {
            add(w.kit_off(), Ink::Text);
        }
        add(self.note(ctx), Ink::Muted);
        if self.busy {
            add(w.kit_working(), Ink::Faint);
        }
        if let Some(why) = &self.note {
            add(why, Ink::Wrong);
        }
        if let Some(of) = &self.of
            && let Some(card) = self.card.as_ref().and_then(|v| v.visible(ctx, &of.address))
        {
            rows.push(Row::blank());
            rows.extend(crate::plan_brief::lines(ctx, card, parts.body.width as usize).into_iter().map(Row::new));
        }
        let buffer = frame.buffer_mut();
        paint::header(buffer, parts.header, look, &self.crumbs, &Line::from(self.account.to_string()));
        self.scroll.draw(ctx, buffer, parts.body, &rows);
        let mut keys = vec![("c", w.pick("选择登录", "Choose login"))];
        if s.is_some() {
            keys.push(("t", w.pick("开关", "Toggle")));
        }
        keys.push(("r", w.pick("刷新", "Reload")));
        keys.push(("Esc", w.kit_back()));
        paint::footer(buffer, parts.footer, look, &keys);
        if let Some(menu) = &mut self.picking {
            menu.draw(ctx, frame, area);
        }
        if let Some((_, form)) = &mut self.form {
            form.draw_panel(ctx, frame, area, None);
        }
    }
}
