//! The names the relayed servers' tools are listed under: `<server>__<tool>`
//! in the letters, digits and underscores a model's function is named with,
//! short enough that Antigravity's own name for it, `mcp_fastctx_<name>`,
//! stays within the 64 characters a Gemini function name may have. No tool
//! of the World's own has two underscores together in its name.
//!
//! A tool keeps its name whatever else is listed, so that a name the model
//! was given never comes to mean another tool: a server and tool named only
//! with those characters, the server's name without two underscores
//! together (which says where the name splits), are named as they are where
//! that fits; any other is named by the start of that, cleaned, and a digest
//! of its server's and its own exact names.

/// The longest name: 64 less `mcp_fastctx_`.
pub(super) const LONGEST: usize = 52;

/// How many hexadecimal digits of a digest tell a cleaned name apart.
const DIGITS: usize = 8;

fn clean(text: &str) -> String {
    text.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect()
}

/// The name the tool `tool` of the server `server` is listed under.
pub(super) fn name(server: &str, tool: &str) -> String {
    let (server_clean, tool_clean) = (clean(server), clean(tool));
    let plain = format!("{server_clean}__{tool_clean}");
    if server_clean == server && tool_clean == tool && !server.contains("__") && plain.len() <= LONGEST {
        return plain;
    }
    let digest = fastctx_hands::files::content_hash(format!("{server}\0{tool}").as_bytes());
    // Cleaned, the name is all ASCII.
    format!("{}_{}", &plain[..plain.len().min(LONGEST - DIGITS - 1)], &digest[..DIGITS])
}
