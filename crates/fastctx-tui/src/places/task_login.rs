//! Common presentation for task runners. An assisted login is identified
//! by who offers it, not by another person's hostname or home directory.
use crate::{kit::panel::Item, words::Words};
use fastctx_types::memories::{Choice, Runner};
use std::collections::BTreeMap;

pub(super) fn source(w: &Words, runner: &Runner) -> String {
    if let Some(via) = runner.via.as_ref().filter(|via| via.grant.is_some()) {
        format!("{} {}", w.pick("协助来自", "Assisted by"), via.owner)
    } else {
        runner.machine.to_string()
    }
}

pub(super) fn place(w: &Words, runner: &Runner) -> String {
    format!("{} · {}", runner.host.label(), source(w, runner))
}

pub(super) fn hint(w: &Words, runner: &Runner) -> String {
    let Some(via) = &runner.via else { return runner.dir.display().to_string() };
    let warning = w.pick("任务材料会发往所选登录的电脑。", "Task material goes to the computer offering this login.");
    match &via.keeper {
        Some(k) => format!("{warning} {} {}", w.pick("同时需要在线：", "Also required online:"), k.machine),
        None => format!(
            "{warning} {}",
            w.pick(
                "可先保存，需有一台未整机共享的自有电脑才能运行。",
                "Save now; a private computer is needed to coordinate tasks."
            )
        ),
    }
}

pub(super) fn options(w: &Words, choices: Vec<Choice>) -> Vec<Item<Choice>> {
    let mut seen = BTreeMap::<String, usize>::new();
    choices
        .into_iter()
        .map(|choice| {
            let runner = &choice.runner;
            let label = if let Some(via) = runner.via.as_ref().filter(|via| via.grant.is_some()) {
                choice
                    .name
                    .as_deref()
                    .unwrap_or_else(|| {
                        if via.default_login {
                            w.pick("默认登录", "Default login")
                        } else {
                            w.pick("协助登录", "Assisted login")
                        }
                    })
                    .into()
            } else {
                choice.name.clone().unwrap_or_else(|| runner.dir.display().to_string())
            };
            let mut title = format!("{} · {label}", place(w, runner));
            let serial = seen.entry(title.clone()).or_default();
            *serial += 1;
            if *serial > 1 {
                title.push_str(&format!(" · {serial}"));
            }
            let note = hint(w, runner);
            Item::new(title, choice).about(note)
        })
        .collect()
}
