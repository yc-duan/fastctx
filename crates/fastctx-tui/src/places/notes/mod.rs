//! A history's documents, which the interface calls notes: listed
//! (`list`), and one of them read, written and taken care of (`note`). A
//! project's page and a conversation both lead here, each with the
//! histories it shows: a conversation in a project shows the project's and,
//! after it, what it wrote of its own before it joined.

pub mod list;
pub mod note;
mod words;

use fastctx_types::history::Scope;

use crate::app::Ctx;

/// Whether notes are on for an account this computer is logged in to, or
/// for the computer itself where it is in no network: where they are not,
/// no page leads here.
pub fn offered(ctx: &Ctx) -> bool {
    ctx.world.as_ref().is_some_and(|world| {
        if world.accounts.hubs.is_empty() {
            world.accounts.history
        } else {
            world.accounts.hubs.iter().any(|hub| !hub.history.is_empty())
        }
    })
}

/// One history shown.
#[derive(Clone)]
pub struct History {
    pub scope: Scope,
    /// What is said over its documents; nothing where the page's own name
    /// says whose they are.
    pub title: String,
}

/// The histories a place shows, and the way that led to them.
#[derive(Clone)]
pub struct Shelf {
    pub crumbs: Vec<String>,
    /// A new document is written into the first.
    pub histories: Vec<History>,
}

/// A document's text as the World keeps it: its header, then its body.
pub fn compose(name: &str, description: &str, body: &str) -> String {
    let description: String = description.split_whitespace().collect::<Vec<_>>().join(" ");
    format!("---\nname: {name}\ndescription: {description}\n---\n\n{}", body.trim_start_matches(['\r', '\n']))
}

/// Whether a save was refused because another version came first.
pub fn stale(why: &str) -> bool {
    why.contains("the document changed") || why.contains("has no version")
}
