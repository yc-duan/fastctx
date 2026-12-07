//! What the node itself did, for the lab's record of what truly happened
//! (`fastctx_platform::real_order`): what it was asked on a local connection
//! and what it answered, each `now` it published, each event it showed to
//! whoever watches. Told at the last step before the thing leaves the node,
//! so that the record's order is the order things left in.

use std::sync::atomic::{AtomicU64, Ordering};

use fastctx_platform::real_order::{self, text};
use fastctx_types::ipc::Failure;
use fastctx_types::layout::ConversationDir;
use fastctx_types::residents::Now;
use fastctx_types::session::SessionEvent;
use fastctx_types::{Call, Reply, ResidentId};

static CONNECTIONS: AtomicU64 = AtomicU64::new(1);

/// A number for one local connection, by which what was asked on it and
/// what was answered are told as one.
pub(crate) fn connection() -> u64 {
    if real_order::on() { CONNECTIONS.fetch_add(1, Ordering::Relaxed) } else { 0 }
}

/// The marks a drill put in words (`#w12`), as a JSON array.
fn marks(serialized: &str) -> String {
    let (mut found, mut rest) = (Vec::<String>::new(), serialized);
    while let Some(at) = rest.find("#w") {
        let digits: String = rest[at + 2..].chars().take_while(char::is_ascii_digit).collect();
        let mark = format!("\"#w{digits}\"");
        if !digits.is_empty() && !found.contains(&mark) && found.len() < 8 {
            found.push(mark);
        }
        rest = &rest[at + 2..];
    }
    format!("[{}]", found.join(","))
}

/// The start of `serialized`, cut where it is long.
fn start(serialized: &str, bytes: usize) -> &str {
    let mut end = serialized.len().min(bytes);
    while !serialized.is_char_boundary(end) {
        end -= 1;
    }
    &serialized[..end]
}

pub(crate) fn asked(connection: u64, id: u64, kind: &str, call: &Call) {
    if !real_order::on() {
        return;
    }
    // A sign-in's code goes to its program alone, never to a record.
    let serialized = match call {
        Call::SignInAgentLogin { .. } => String::new(),
        _ => serde_json::to_string(call).unwrap_or_default(),
    };
    real_order::told(
        "asked",
        &format!(
            "\"conn\":{connection},\"id\":{id},\"call\":{},\"marks\":{},\"said\":{}",
            text(kind),
            marks(&serialized),
            text(start(&serialized, 400))
        ),
    );
}

pub(crate) fn answered(connection: u64, id: u64, kind: &str, reply: &Result<Reply, Failure>) {
    if !real_order::on() {
        return;
    }
    let (ok, serialized) = match reply {
        // What a sign-in's program said may hold what it was given.
        _ if kind == "sign_in_agent_login" => (reply.is_ok(), String::new()),
        Ok(reply) => (true, serde_json::to_string(reply).unwrap_or_default()),
        Err(failure) => (false, failure.message.clone()),
    };
    real_order::told(
        "answered",
        &format!(
            "\"conn\":{connection},\"id\":{id},\"call\":{},\"ok\":{ok},\"reply\":{}",
            text(kind),
            text(start(&serialized, 400))
        ),
    );
}

/// A conversation's `now` was published.
pub(crate) fn now(directory: &ConversationDir, now: &Now) {
    if !real_order::on() {
        return;
    }
    let conversation =
        directory.now().parent().and_then(|path| path.file_name()).map(|name| name.to_string_lossy().into_owned());
    real_order::told(
        "now",
        &format!(
            "\"conversation\":{},\"now\":{}",
            text(conversation.as_deref().unwrap_or_default()),
            serde_json::to_string(now).unwrap_or_else(|_| "null".into())
        ),
    );
}

/// An event is shown to whoever watches the conversation.
pub(crate) fn shown(id: &ResidentId, event: &SessionEvent) {
    if !real_order::on() {
        return;
    }
    let serialized = serde_json::to_string(event).unwrap_or_default();
    let event = if serialized.len() <= 800 { serialized } else { text(start(&serialized, 400)) };
    real_order::told("shown", &format!("\"conversation\":{},\"event\":{event}", text(id.as_str())));
}
