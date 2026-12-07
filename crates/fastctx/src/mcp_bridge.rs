//! `fastctx mcp-bridge`: the bridge a node starts for a session's MCP server
//! that one of the user's machines reaches on its behalf
//! (`fastctx_net::mcp_remote::bridge`).

use anyhow::{Context as _, bail};
use std::path::PathBuf;

pub(crate) fn run(spec: Option<PathBuf>, earlier: bool) -> anyhow::Result<()> {
    if earlier {
        bail!("this MCP server is reached through its machine's bridge: update Fastctx on that machine");
    }
    let spec = spec.context("--spec names what the bridge reaches")?;
    let text = std::fs::read(&spec).with_context(|| format!("reading {}", spec.display()))?;
    let spec: fastctx_net::mcp_remote::bridge::Spec =
        serde_json::from_slice(&text).with_context(|| format!("reading {}", spec.display()))?;
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?
        .block_on(fastctx_net::mcp_remote::bridge::run(spec))
        .map_err(anyhow::Error::msg)
}
