//! The editor does not register itself as the desktop app or change its
//! installation target. Local and remote node settings are shared.
use crate::Shell;
use fastctx_types::{
    Call, Reply,
    update::{Settings, State, UpdateCall},
};

include!("../../src/node_updates.rs");

async fn ask(shell: &Shell, call: UpdateCall) -> Result<State, String> {
    once(shell, call).await
}
