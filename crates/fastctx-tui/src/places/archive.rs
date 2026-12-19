//! Choose a new file for a local export and keep the destination editable on failure.

use crossterm::event::{KeyCode, KeyEvent};
use fastctx_client::{
    Error,
    archive::{self, Source},
};
use ratatui::{Frame, layout::Rect};

use crate::app::{Act, Ctx};
use crate::kit::{
    fields::{Form, Formed},
    save,
};
use crate::pages::Page;
use crate::view::{Ask, Got, View};
use std::path::PathBuf;

#[derive(Clone)]
enum Contents {
    Zip(Source),
    Report,
}

struct Export {
    source: Contents,
    crumbs: Vec<String>,
    form: Form,
    saved: bool,
}

pub(crate) fn open(ctx: &Ctx, crumbs: Vec<String>, source: Source) -> Act {
    let words = &ctx.words;
    let filename = source.filename();
    let stem = filename.trim_end_matches(".zip");
    let (title, hint) = match source {
        Source::Project { .. } => (
            words.pick("导出项目资料", "Export project"),
            words.pick("ZIP 内含可见的项目说明、须知、地址簿和当前笔记。对话、自动记忆和源码文件不在其中。",
                "A ZIP of the visible project record and current notes. Conversations, automatic memories and source files stay separate."),
        ),
        Source::Notes { .. } => (
            words.pick("导出这组笔记", "Export these notes"),
            words.pick("当前保存的笔记原文，每篇一个 Markdown 文件。已撤下的笔记和未保存的草稿不导出。",
                "One Markdown file per saved note. Retired notes and unsaved drafts stay out of the ZIP."),
        ),
    };
    let form = save::form(ctx, stem, "zip", title, hint);
    show(crumbs, form, Contents::Zip(source))
}

pub(crate) fn report_hint(words: &crate::words::Words) -> &'static str {
    words.pick("将版本、状态、耗时和恢复计数保存为本机 JSON 文件。不含账号、路径、日志和对话。",
        "Save local versions, status, timings and recovery counts as JSON. Excludes accounts, paths, logs and conversations.")
}

pub(crate) fn report(ctx: &Ctx, crumbs: Vec<String>) -> Act {
    let title = ctx.words.pick("保存诊断报告", "Save diagnostic report");
    let form = save::form(ctx, "fastctx-report", "json", title, report_hint(&ctx.words));
    show(crumbs, form, Contents::Report)
}

fn show(crumbs: Vec<String>, form: Form, source: Contents) -> Act {
    Act::Push(Page::View(Box::new(Export { source, crumbs, form, saved: false })))
}

struct Finished(PathBuf, Result<(), Error>);

impl View for Export {
    fn typing(&self) -> bool {
        !self.saved
    }

    fn paste(&mut self, _: &Ctx, value: String) -> Act {
        if !self.saved && !self.form.is_working() {
            self.form.paste(&value);
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        if self.saved {
            return if matches!(key.code, KeyCode::Enter | KeyCode::Esc | KeyCode::Char('q')) {
                Act::Back
            } else {
                Act::Stay
            };
        }
        if self.form.is_working() {
            return Act::Stay;
        }
        match self.form.key(ctx, &key) {
            Formed::Send => {
                let path = save::whole_path(&self.form.text("path"));
                let source = self.source.clone();
                self.form.working(ctx);
                Act::Ask(Ask::new(move |world| async move {
                    let result = match source {
                        Contents::Zip(source) => archive::save(&world, source, &path).await.map(|_| ()),
                        Contents::Report => {
                            let snapshot = fastctx_client::diagnostics::report(&world).await;
                            let path = path.clone();
                            tokio::task::spawn_blocking(move || fastctx_client::diagnostics::save(&snapshot, &path))
                                .await
                                .unwrap_or_else(|error| Err(std::io::Error::other(error)))
                                .map_err(Error::Io)
                        }
                    };
                    Finished(path, result)
                }))
            }
            Formed::Left => Act::Back,
            Formed::Nothing => Act::Stay,
        }
    }

    fn got(&mut self, ctx: &Ctx, got: Got) -> Act {
        let Ok(finished) = got.downcast::<Finished>() else { return Act::Stay };
        match finished.1 {
            Ok(()) => {
                self.saved = true;
                self.form.say(ctx.words.talk_exported(&finished.0.to_string_lossy()));
                self.form.finish_as(ctx.words.kit_close());
            }
            Err(Error::Io(error)) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                self.form.wrong("path", ctx.words.talk_export_exists())
            }
            Err(error) => self.form.failed(crate::problem::said(&ctx.words, &error.to_string())),
        }
        Act::Stay
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        self.form.draw_page(ctx, frame, area, &self.crumbs, None);
    }
}
