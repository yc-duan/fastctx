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
        if self.chapter == Chapter::Dream {
            let Some(dream) = &view.dream else { return Act::Stay };
            if key.code != KeyCode::Char('c') {
                let Some(schedule) = dream.schedule.as_ref() else { return Act::Stay };
                use fastctx_types::memories::dream::Change;
                let change = match key.code {
                    KeyCode::Char('t') => Change::Enable { on: !schedule.on },
                    KeyCode::Char('o') if schedule.active.is_some() || schedule.due(jiff::Timestamp::now()) => {
                        Change::Cancel
                    }
                    KeyCode::Char('o') if schedule.on => Change::Request,
                    _ => return Act::Stay,
                };
                return self.write(Action::Dream { expected: dream.version, change });
            }
        }
        if key.code == KeyCode::Char('i')
            && self.scope != PERSONAL
            && view.routing
            && let Some(expected) = view.version
        {
            return self.write(Action::ProjectRunner { expected, project: self.scope.clone(), runner: None });
        }
        let book = &reading.book;
        let selected = self.selected();
        if matches!(key.code, KeyCode::Enter | KeyCode::Char(' '))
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
                        Ok(_) => Err("missing workbench logins".into()),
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
                            "继续用所选智能体迁移笔记，保留已有记忆。",
                            "Resume migration using the existing archive.",
                        )
                    }
                } else if settings.on {
                    w.pick("保留已有内容，停止整理和引用。", "Stop organization and recall. Keep existing memories.")
                } else {
                    w.pick(
                        "记忆智能体按需读取私人对话和当前计划，使用所选登录的额度。",
                        "The agent can consult private chats and current plans using this login's allowance.",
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
                    w.pick("导出当前范围的文章", "Articles from this collection"),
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
                    w.pick("删除文章", "Delete article")
                };
                Over::Confirm(
                    action,
                    Confirm::new(
                        name,
                        w.pick("不影响原对话。", "Conversations are unaffected."),
                        w.pick("删除", "Delete"),
                    )
                    .grave(),
                )
            }
            KeyCode::Char('a') | KeyCode::Enter => {
                let prior = if key.code == KeyCode::Enter { selected } else { None };
                Over::Form(
                    Edit::Entry(prior.map(|e| e.id), book.version),
                    Form::new(
                        w.pick("编辑记忆", "Edit memory"),
                        w.pick("保存", "Save"),
                        vec![
                            Field::text("title", w.pick("主题", "Topic"), prior.map_or("", |e| &e.title)).needed(),
                            Field::text(
                                "description",
                                w.pick("简述", "Description"),
                                prior.map_or("", |e| &e.description),
                            ),
                            Field::lines("text", w.pick("内容", "Text"), prior.map_or("", |e| &e.text))
                                .needed()
                                .hint(w.pick("整理智能体可以继续修订。", "The organizer can revise this later.")),
                        ],
                    ),
                )
            }
            KeyCode::Char(' ') => return self.paper(),
            _ => return Act::Stay,
        };
        self.form = Some(form);
        Act::Stay
    }

    pub(super) fn choose_login(&mut self, ctx: &Ctx, logins: Vec<Choice>) {
        if logins.is_empty() {
            self.said = Some((
                ctx.words.pick("请在自有电脑为登录开启工作台", "Enable a workbench login on your own computer").into(),
                true,
            ));
            return;
        }
        let items = logins
            .into_iter()
            .map(|c| {
                let dir = c.runner.dir.display().to_string();
                Item::new(
                    format!("{}   {}   {}", c.runner.host.label(), c.runner.machine, c.name.as_deref().unwrap_or(&dir)),
                    c,
                )
                .about(dir)
            })
            .collect();
        self.form =
            Some(Over::Login(Menu::new(ctx.words.pick("选择工作台登录", "Choose a workbench login"), items).finding()));
    }

    pub(super) fn edit(&mut self, ctx: &Ctx, key: &KeyEvent) -> Act {
        let w = &ctx.words;
        let action = match self.form.as_mut().expect("the open memory form") {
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
                    let dream = self.chapter == Chapter::Dream;
                    let schedule = reading.view.dream.as_ref().and_then(|d| d.schedule.as_ref());
                    let prior = if dream {
                        schedule.map(|s| &s.runner)
                    } else {
                        reading.view.settings.as_ref().map(|s| s.for_scope(&self.scope))
                    };
                    let migrate = reading.view.intake.as_ref().is_some_and(|i| i.notes > 0);
                    let model = prior
                        .filter(|s| {
                            s.device == choice.runner.device
                                && s.dir == choice.runner.dir
                                && s.host == choice.runner.host
                        })
                        .and_then(|s| s.model.as_deref())
                        .unwrap_or("");
                    let mut choices = vec![(w.pick("自动", "Automatic").to_string(), String::new())];
                    choices.extend(choice.models.iter().map(|id| (id.clone(), id.clone())));
                    let effort = prior
                        .filter(|s| {
                            s.device == choice.runner.device
                                && s.dir == choice.runner.dir
                                && s.host == choice.runner.host
                        })
                        .and_then(|s| s.effort.as_deref())
                        .unwrap_or("");
                    let mut efforts = vec![(w.pick("自动", "Auto").to_string(), String::new())];
                    for value in choice.efforts.values().flatten() {
                        if !efforts.iter().any(|(_, v)| v == value) {
                            efforts.push((value.clone(), value.clone()));
                        }
                    }
                    let explanation = if dream {
                        w.pick("只整理已有档案。", "Only existing articles are reviewed.")
                    } else {
                        w.pick(
                            "可查阅私人工作台对话。按所选登录计量。",
                            "The selected login can consult private workbench conversations.",
                        )
                    };
                    let mut fields = vec![
                        Field::choice("model", w.pick("型号", "Model"), choices, model).hint(explanation),
                        Field::choice("effort", w.pick("推理强度", "Reasoning effort"), efforts, effort),
                    ];
                    if dream {
                        fields.extend(super::schedule::fields(ctx, schedule));
                    }
                    let expected =
                        if dream { reading.view.dream.as_ref().and_then(|d| d.version) } else { reading.view.version };
                    self.form = Some(Over::Form(
                        Edit::Configure(choice, expected, migrate),
                        Form::new(
                            if dream {
                                "Dream"
                            } else if migrate {
                                w.pick("迁移笔记，保留原文。开始后无法切回经典笔记。","Migrate notes. Originals are kept. Starting migration permanently replaces classic notes.")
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
                        let action = if self.chapter == Chapter::Dream {
                            let Some(calendar) = super::schedule::calendar(ctx, form) else { return Act::Stay };
                            Action::Dream {
                                expected: *expected,
                                change: fastctx_types::memories::dream::Change::Configure { runner, calendar },
                            }
                        } else if !*migrate
                            && self.scope != PERSONAL
                            && self.current.as_ref().is_some_and(|r| r.view.routing)
                            && let Some(expected) = *expected
                        {
                            Action::ProjectRunner { expected, project: self.scope.clone(), runner: Some(runner) }
                        } else if *migrate {
                            Action::Migrate { runner }
                        } else {
                            Action::Configure { expected: *expected, runner }
                        };
                        form.working(ctx);
                        Some(action)
                    }
                    Edit::Entry(id, expected) => {
                        let (title, text) = (form.text("title"), form.raw("text"));
                        let description = Some(form.text("description"));
                        form.working(ctx);
                        Some(Action::Save {
                            key: self.scope.clone(),
                            id: *id,
                            expected: *expected,
                            title,
                            description,
                            text,
                        })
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
