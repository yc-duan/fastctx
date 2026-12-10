//! What an account writes to every agent of a family that works for it:
//! Claude Code reads it as its CLAUDE.md, Codex and Antigravity as their
//! AGENTS.md.

use fastctx_types::mcp::ProfileView;
use fastctx_types::profile::PROMPT_MOST;

use super::text_page::{Read, Saved, Text, TextPage, Ways};
use super::{Who, profile};
use crate::app::Ctx;
use crate::view::Ask;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Claude,
    /// Codex, and Antigravity, which reads what Codex does.
    Codex,
}

impl Family {
    pub fn file(self) -> &'static str {
        match self {
            Family::Claude => "CLAUDE.md",
            Family::Codex => "AGENTS.md",
        }
    }
}

/// The family's prompt as the profile has it: its own where it has one,
/// else the one every agent is given.
pub fn written(view: &ProfileView, family: Family) -> &str {
    let own = view.profile.prompts.as_ref().and_then(|prompts| match family {
        Family::Claude => prompts.claude.as_deref(),
        Family::Codex => prompts.codex.as_deref(),
    });
    own.unwrap_or(&view.profile.prompt)
}

/// The page a family's prompt is read and written on.
pub fn page(ctx: &Ctx, mut crumbs: Vec<String>, who: Who, family: Family) -> TextPage {
    let words = &ctx.words;
    crumbs.push(family.file().to_string());
    let whose = format!("{}  ·  {}", who.account, who.hub);
    // An older hub writes a family's own prompt away: there it is only read.
    let older = words.prompt_older_hub().to_string();
    let (reader, writer) = (who.clone(), who);
    let ways = Ways {
        read: Box::new(move || {
            let (who, older) = (reader.clone(), older.clone());
            Ask::new(move |world| async move {
                Read(profile::read(&world, &who).await.map(|view| Text {
                    text: written(&view, family).to_string(),
                    held: (!(view.kept && view.families)).then_some(older),
                }))
            })
        }),
        save: Box::new(move |text: String| {
            let who = writer.clone();
            Ask::new(move |world| async move {
                let written = profile::change(&world, &who, |profile| {
                    let prompts = profile.prompts.get_or_insert_with(Default::default);
                    match family {
                        Family::Claude => prompts.claude = Some(text.clone()),
                        Family::Codex => prompts.codex = Some(text.clone()),
                    }
                })
                .await;
                Saved(text, written.map(|_| ()))
            })
        }),
    };
    TextPage::new(crumbs, whose, family.file(), Some(PROMPT_MOST), ways).saying(
        words.prompt_reaches(family),
        words.prompt_none(),
        words.prompt_saved(family),
    )
}
