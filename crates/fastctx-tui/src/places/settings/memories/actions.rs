//! Commands and version-bound forms for the memory browser.
use super::*;
use crate::kit::{
    fields::{Field, Formed},
    panel::{Answer as Confirmed, Chose, Item},
    save,
};
use crossterm::event::{KeyCode, KeyModifiers};

impl Memories {
    pub(super) fn actions(&mut self, ctx: &Ctx, key: &KeyEvent) -> Act {
        if self.chapter == Chapter::Archive && self.list.key(key, self.visible().len()) {
            return self.article();
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return Act::Stay;
        }
        if matches!(key.code, KeyCode::Esc | KeyCode::Char('q') | KeyCode::Backspace) {
            return Act::Back;
        }
        if key.code == KeyCode::Char('r') {
            self.fresh = true;
            return self.refresh();
        }
        if self.reading {
            return Act::Stay;
        }
        let Some(reading) = &self.current else { return Act::Stay };
        let w = &ctx.words;
        let view = &reading.view;
        if key.code == KeyCode::Char('b') && view.intake.as_ref().is_some_and(|i| i.used_classic) {
            let on = !self.classic(ctx);
            let who = self.who.clone();
            self.busy = true;
            return Act::Ask(Ask::new(move |world| async move {
                Came::Changed(
                    world.history_switch_write(Some(who.hub), Some(who.account), on).await.map_err(|e| e.to_string()),
                )
            }));
        }
        if view.settings.as_ref().is_none_or(|s| s.import.is_some())
            && !matches!(key.code, KeyCode::Char('c' | 't' | 'o'))
        {
            return Act::Stay;
        }
        let book = &reading.book;
        let selected = self.selected();
        if matches!(key.code, KeyCode::Enter | KeyCode::Char('v' | ' '))
            && let Some(heading) = selected.filter(|e| e.reference.is_some())
        {
            self.deferred = Some((heading.id, *key));
            return self.article();
        }
        let form = match key.code {
            KeyCode::Char('p') => {
                let mut items = vec![Item::new(w.pick("个人", "Personal"), PERSONAL.to_string())];
                items.extend(view.projects.iter().map(|p| Item::new(p.name.to_string(), p.id.to_string())));
                Over::Projects(Menu::new(w.pick("范围", "Scope"), items).on(|key| key == &self.scope).finding())
            }
            KeyCode::Char('c') => {
                self.busy = true;
                let who = self.who.clone();
                return Act::Ask(Ask::new(move |world| async move {
                    let result = request(&world, &who.hub, &who.account, Action::Logins).await;
                    Came::Logins(match result {
                        Ok(Answer::Logins { choices }) => Ok(choices),
                        Ok(_) => Err("missing Codex logins".into()),
                        Err(e) => Err(e.to_string()),
                    })
                }));
            }
            KeyCode::Char('t') => {
                let (Some(version), Some(settings)) = (view.version, &view.settings) else { return Act::Stay };
                let go = if settings.on { w.pick("关闭", "Turn off") } else { w.pick("开启", "Enable") };
                let text = if settings.import.is_some() {
                    if settings.on {
                        w.pick("暂停迁移并保留进度。", "Pause migration and keep progress.")
                    } else {
                        w.pick(
                            "继续用所选 Codex 迁移笔记和计划，跳过已整理的原件。",
                            "Resume migration with Codex and skip completed versions.",
                        )
                    }
                } else if settings.on {
                    w.pick("保留已有内容，停止整理和引用。", "Stop organization and recall. Keep existing memories.")
                } else {
                    w.pick(
                        "Codex 将把新的对话文字和计划发给模型服务商，使用所选登录的额度。",
                        "Codex sends new chat excerpts and plans to the model provider using this login's allowance.",
                    )
                };
                Over::Confirm(Action::Enable { expected: version, on: !settings.on }, Confirm::new(go, text, go))
            }
            KeyCode::Char('o') if view.settings.as_ref().is_some_and(|s| s.on) => {
                let Some(expected) = view.version else { return Act::Stay };
                return self.write(Action::Run { expected });
            }
            KeyCode::Char('e') => Over::Form(
                Edit::Export,
                save::form(
                    ctx,
                    "fastctx-memory",
                    "json",
                    w.pick("导出记忆", "Export memories"),
                    w.pick("包括当前范围的原话和来源", "Includes source quotes for this collection"),
                ),
            ),
            KeyCode::Char('/') => Over::Form(
                Edit::Search,
                Form::new(
                    w.pick("搜索记忆", "Search memories"),
                    w.pick("筛选", "Filter"),
                    vec![Field::text("query", w.pick("关键词", "Words"), &self.query)],
                ),
            ),
            KeyCode::Char('x' | 'X') => {
                let Some(expected) = book.version else { return Act::Stay };
                let action = if key.code == KeyCode::Char('X') {
                    Action::Clear { expected, key: self.scope.clone() }
                } else if let Some(item) = selected {
                    Action::Delete { id: item.id, expected, key: self.scope.clone() }
                } else {
                    return Act::Stay;
                };
                let name = if matches!(action, Action::Clear { .. }) {
                    w.pick("清空此范围", "Clear collection")
                } else {
                    w.pick("忘记此条", "Forget this memory")
                };
                Over::Confirm(
                    action,
                    Confirm::new(name, w.pick("原始资料会保留。", "Sources will be kept."), w.pick("删除", "Delete"))
                        .grave(),
                )
            }
            KeyCode::Char('a') | KeyCode::Enter => {
                let prior = if key.code == KeyCode::Enter { selected } else { None };
                Over::Form(
                    Edit::Entry(prior.map(|e| e.id), book.version),
                    Form::new(
                        w.pick("固定记忆", "Pin memory"),
                        w.pick("保存", "Save"),
                        vec![
                            Field::text("title", w.pick("主题", "Topic"), prior.map_or("", |e| &e.title)).needed(),
                            Field::lines("text", w.pick("内容", "Text"), prior.map_or("", |e| &e.text))
                                .needed()
                                .hint(w.pick("手动保存后 GPT 不会改写。", "GPT cannot replace your edits.")),
                        ],
                    ),
                )
            }
            KeyCode::Char(' ') => return self.paper(ctx),
            KeyCode::Char('v') => return self.places(ctx),
            _ => return Act::Stay,
        };
        self.form = Some(form);
        Act::Stay
    }

    pub(super) fn choose_login(&mut self, ctx: &Ctx, logins: Vec<Choice>) {
        if logins.is_empty() {
            self.said = Some((
                ctx.words.pick("请在自有电脑为 Codex 开启工作台", "Open a Codex workbench on your own computer").into(),
                true,
            ));
            return;
        }
        let items = logins
            .into_iter()
            .map(|c| {
                let dir = c.runner.dir.display().to_string();
                Item::new(format!("{} · {}", c.runner.machine, c.name.as_deref().unwrap_or(&dir)), c).about(dir)
            })
            .collect();
        self.form =
            Some(Over::Login(Menu::new(ctx.words.pick("选择 Codex 登录", "Choose Codex login"), items).finding()));
    }

    pub(super) fn edit(&mut self, ctx: &Ctx, key: &KeyEvent) -> Act {
        let w = &ctx.words;
        let action = match self.form.as_mut().expect("the open memory form") {
            Over::Sources(menu) => match menu.key(key) {
                Chose::Nothing => return Act::Stay,
                Chose::Left => None,
                Chose::Took(address) => {
                    self.form = None;
                    return self.visit(ctx, &address);
                }
            },
            Over::Projects(menu) => match menu.key(key) {
                Chose::Nothing => return Act::Stay,
                Chose::Left => None,
                Chose::Took(key) => {
                    self.journal.back = false;
                    self.scope = key;
                    self.current = None;
                    self.list = List::default();
                    self.query.clear();
                    self.dirty = true;
                    None
                }
            },
            Over::Login(menu) => match menu.key(key) {
                Chose::Nothing => return Act::Stay,
                Chose::Left => None,
                Chose::Took(choice) => {
                    let Some(reading) = &self.current else { return Act::Stay };
                    let prior = reading.view.settings.as_ref();
                    let migrate = reading.view.intake.as_ref().is_some_and(|i| i.notes > 0);
                    let model = prior
                        .filter(|s| s.runner.device == choice.runner.device && s.runner.dir == choice.runner.dir)
                        .and_then(|s| s.runner.model.as_deref())
                        .unwrap_or("");
                    let mut choices = vec![(w.pick("自动", "Automatic").to_string(), String::new())];
                    choices.extend(choice.models.iter().map(|id| (id.clone(), id.clone())));
                    let effort = prior
                        .filter(|s| s.runner.device == choice.runner.device && s.runner.dir == choice.runner.dir)
                        .and_then(|s| s.runner.effort.as_deref())
                        .unwrap_or("");
                    let mut efforts = vec![(w.pick("自动", "Auto").to_string(), String::new())];
                    for value in choice.efforts.values().flatten() {
                        if !efforts.iter().any(|(_, v)| v == value) {
                            efforts.push((value.clone(), value.clone()));
                        }
                    }
                    let fields = vec![
                        Field::choice("model", "GPT", choices, model).hint(w.pick(
                            "新消息、计划变更和轮末，Codex 会把本人对话文字和计划发给模型服务商，使用所选登录的额度。工具与附件不参与。",
                            "Codex sends private chat text and plans to the provider on new messages, plan changes and turn endings. It uses this login's allowance. Tools and attachments stay out.",
                        )),
                        Field::choice("effort",w.pick("推理强度","Reasoning effort"),efforts,effort),
                        Field::text(
                            "daily",
                            w.pick("每日轮数上限（UTC）", "Turns per UTC day"),
                            &prior.map_or(120, |s| s.daily).to_string(),
                        )
                        .needed(),
                    ];
                    self.form = Some(Over::Form(
                        Edit::Configure(choice, reading.view.version, migrate),
                        Form::new(
                            if migrate {
                                w.pick("迁移笔记和计划，保留原文。开始后无法切回经典笔记。","Migrate notes and plans. Originals are kept. Starting migration permanently replaces classic notes.")
                            } else if reading.view.intake.as_ref().is_some_and(|i| i.used_classic) {
                                w.pick(
                                    "开启记忆后无法切回经典笔记。",
                                    "Enabling memory permanently replaces classic notes.",
                                )
                            } else {
                                w.pick("记忆", "Memory")
                            },
                            if migrate {
                                w.pick("开始迁移", "Start migration")
                            } else {
                                w.pick("保存并开启", "Save and enable")
                            },
                            fields,
                        ),
                    ));
                    return Act::Stay;
                }
            },
            Over::Confirm(action, confirm) => match confirm.key(key) {
                Confirmed::Nothing => return Act::Stay,
                Confirmed::Left => None,
                Confirmed::Go => {
                    confirm.working();
                    Some(action.clone())
                }
            },
            Over::Form(edit, form) => match form.key(ctx, key) {
                Formed::Nothing => return Act::Stay,
                Formed::Left => None,
                Formed::Send => match edit {
                    Edit::Search => {
                        self.query = form.text("query");
                        self.fresh = true;
                        self.dirty = true;
                        self.list = List::default();
                        None
                    }
                    Edit::Configure(choice, expected, migrate) => {
                        let Ok(daily @ 1..=2000) = form.text("daily").parse::<u16>() else {
                            form.wrong("daily", w.pick("使用 1 到 2000 的整数", "Use an integer from 1 to 2000"));
                            return Act::Stay;
                        };
                        let mut runner = choice.runner.clone();
                        let model = form.text("model");
                        let effort = form.text("effort");
                        if !effort.is_empty()
                            && !choice.efforts.get(&model).is_some_and(|levels| levels.contains(&effort))
                        {
                            form.wrong(
                                "effort",
                                w.pick(
                                    "请先选取支持此强度的型号，或使用自动。",
                                    "Choose a model offering this effort, or use Auto.",
                                ),
                            );
                            return Act::Stay;
                        }
                        runner.effort = (!effort.is_empty()).then_some(effort);
                        runner.model = (!model.is_empty()).then_some(model);
                        form.working(ctx);
                        Some(if *migrate {
                            Action::Migrate { runner, daily }
                        } else {
                            Action::Configure { expected: *expected, runner, daily }
                        })
                    }
                    Edit::Entry(id, expected) => {
                        let (title, text) = (form.text("title"), form.raw("text"));
                        form.working(ctx);
                        Some(Action::Save { key: self.scope.clone(), id: *id, expected: *expected, title, text })
                    }
                    Edit::Export => {
                        let Some(reading) = &self.current else { return Act::Stay };
                        let path = save::whole_path(&form.text("path"));
                        let book = reading.book.clone();
                        form.working(ctx);
                        self.busy = true;
                        let who = self.who.clone();
                        return Act::Ask(Ask::new(move |world| async move {
                            Came::Exported(Pages::new(&world, &who.hub, &who.account, &book).export(&path).await)
                        }));
                    }
                },
            },
        };
        if let Some(action) = action {
            return self.write(action);
        }
        self.form = None;
        if self.dirty { self.refresh() } else { self.article() }
    }
}
