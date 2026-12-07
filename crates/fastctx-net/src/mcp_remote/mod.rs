//! What a machine of the user's says to an MCP server it bridges for the
//! sessions (`fastctx_types::mcp_bridge`): HTTP to the server and to its
//! authorization server, the OAuth that authorizes it and the credentials
//! it keeps, and the bridge between a session's standard streams and the
//! server's transport.

pub mod bridge;
pub mod events;
pub mod http;
pub mod oauth;
pub mod tokens;
