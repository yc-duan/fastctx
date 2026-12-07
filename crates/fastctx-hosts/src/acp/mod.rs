//! Agents spoken to over the Agent Client Protocol (ACP v1): a program the
//! node starts for one conversation, which reads a JSON-RPC message a line on
//! its standard input and writes its own on its standard output. The
//! protocol is the agent's published interface; what the agent reports
//! comes out as the World's session events.
//!
//! Google Antigravity's CLI is the first host reached this way
//! (`antigravity`).

pub mod antigravity;
mod connection;
mod conversation;
mod translate;

pub use connection::Unanswered;
pub use conversation::{Conversation, Event, Launch, Opened, selected};

/// The error an ACP agent answers a session's opening with while it is not
/// signed in (`AUTH_REQUIRED` in the protocol's schema).
pub const AUTH_REQUIRED: i64 = -32000;

/// Where what the conversation has to say for the node's log goes.
pub type Log = std::sync::Arc<dyn Fn(String) + Send + Sync>;
