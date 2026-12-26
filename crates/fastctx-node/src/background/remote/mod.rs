//! Split a task, not an account. The archive and all publication checks
//! stay on a private computer. The selected login runs a restricted host,
//! with a new, in-memory tool capability tied to this one live exchange.
mod archive;
mod client;
mod server;
mod wire;

pub(super) use archive::Tools;
pub(crate) use archive::tool;
pub(super) use client::{Client, Pending};
pub(crate) use server::serve;

use fastctx_net::{link::Link, memories::routing};
use fastctx_types::{AccountName, MachineName, memories::Runner};

pub(super) fn destination(link: &Link, account: &AccountName, runner: &Runner) -> Option<MachineName> {
    let view = link.view();
    if !link.view_current()
        || !view.task_handoff
        || runner.via.is_none()
        || !fastctx_net::memories::private(&view, account, &view.me)
        || view.me()?.key.to_string() != runner.worker()
    {
        return None;
    }
    routing::execution(&view, account, runner).filter(|m| m.online).map(|m| m.name.clone())
}
