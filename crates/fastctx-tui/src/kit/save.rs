//! Local destinations for exports from a terminal.

use crate::{
    app::Ctx,
    kit::fields::{Field, Form},
};
use std::path::PathBuf;

pub(crate) fn suggest(stem: &str, suffix: &str) -> PathBuf {
    let folder = std::env::current_dir().unwrap_or_default();
    let mut path = folder.join(format!("{stem}.{suffix}"));
    let mut count = 1;
    while path.exists() && count < 100 {
        count += 1;
        path = folder.join(format!("{stem}-{count}.{suffix}"));
    }
    path
}

pub(crate) fn form(ctx: &Ctx, stem: &str, suffix: &str, title: &str, hint: &str) -> Form {
    let path = suggest(stem, suffix);
    let field = Field::text("path", ctx.words.talk_export_to(), &path.to_string_lossy()).needed().hint(hint);
    Form::new(title, ctx.words.talk_export_go(), vec![field])
}

/// Resolve a typed destination on the computer running the terminal.
pub(crate) fn whole_path(typed: &str) -> PathBuf {
    let typed = typed.trim();
    let path = match typed.strip_prefix('~').map(|rest| rest.trim_start_matches(['/', '\\'])) {
        Some(rest) if typed == "~" || typed.starts_with("~/") || typed.starts_with("~\\") => {
            std::env::home_dir().map(|home| home.join(rest)).unwrap_or_else(|| PathBuf::from(typed))
        }
        _ => PathBuf::from(typed),
    };
    if path.is_absolute() { path } else { std::env::current_dir().unwrap_or_default().join(path) }
}
