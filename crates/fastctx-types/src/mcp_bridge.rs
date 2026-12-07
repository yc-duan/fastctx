//! An MCP server a machine of the user's reaches for the sessions that use
//! it (`design-3`, 5): whatever its transport and however it is authorized,
//! a session sees a program on that machine speaking stdio (`fastctx
//! mcp-bridge`), started for it as a command server is, and the account's
//! list names it as a command server on that machine. What the machine
//! keeps of it, its headers' values and its credentials among it, never
//! leaves the machine.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// How the bridge speaks to the server.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Transport {
    /// Streamable HTTP, from MCP 2025-03-26 on.
    #[default]
    Http,
    /// The older HTTP with server-sent events, MCP 2024-11-05.
    Sse,
    /// MCP over a WebSocket, sub-protocol `mcp`.
    #[serde(rename = "websocket")]
    WebSocket,
}

impl Transport {
    pub fn word(self) -> &'static str {
        match self {
            Self::Http => "http",
            Self::Sse => "sse",
            Self::WebSocket => "websocket",
        }
    }
}

/// A server the bridge reaches, as the machine that bridges it keeps it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BridgeMcp {
    pub url: String,
    #[serde(default, skip_serializing_if = "is_http")]
    pub transport: Transport,
    /// Sent with every request. `${NAME}` and `${NAME:-default}` in a value,
    /// as in the address, are taken from the machine's environment.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
    /// A command run on the machine that prints a JSON object of header
    /// names to values, sent over `headers` with every request; run again
    /// when the server refuses what it gave.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub headers_helper: Option<String>,
    /// The user authorizes the server with OAuth, on this machine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oauth: Option<OAuth>,
}

fn is_http(transport: &Transport) -> bool {
    *transport == Transport::Http
}

/// How the bridge is an OAuth client of the server.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OAuth {
    /// A client registered with the server's authorization server
    /// beforehand; registered as it is first authorized when none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_secret: Option<String>,
    /// The scopes asked for; those the server says it needs when none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    /// The loopback port the browser comes back to: any free one when none,
    /// the one it was registered with for a client registered beforehand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub callback_port: Option<u16>,
}

/// What a machine says of a server it bridges: its address and transport,
/// the names of its headers, its OAuth client, and how it stands
/// authorized; never a header's value, the helper or a secret.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BridgeSaid {
    pub url: String,
    #[serde(default, skip_serializing_if = "is_http")]
    pub transport: Transport,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub headers: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub helper: bool,
    pub auth: AuthState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oauth: Option<OAuthSaid>,
}

/// The OAuth client a bridged server is authorized as, but for its secret:
/// whether it has one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OAuthSaid {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub callback_port: Option<u16>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub secret: bool,
}

/// How a bridged server stands authorized.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthState {
    /// It is not authorized with OAuth.
    None,
    /// The user authorized it, and its credentials are kept.
    Authorized,
    /// An authorization was begun and is not finished.
    Authorizing,
    /// The user is to authorize it.
    Needed,
}

impl BridgeMcp {
    pub fn said(&self, auth: AuthState) -> BridgeSaid {
        BridgeSaid {
            url: self.url.clone(),
            transport: self.transport,
            headers: self.headers.keys().cloned().collect(),
            helper: self.headers_helper.is_some(),
            auth: if self.oauth.is_some() { auth } else { AuthState::None },
            oauth: self.oauth.as_ref().map(|oauth| OAuthSaid {
                client_id: oauth.client_id.clone(),
                scope: oauth.scope.clone(),
                callback_port: oauth.callback_port,
                secret: oauth.client_secret.is_some(),
            }),
        }
    }

    /// This server as an edit gives it over `before`, whose secrets it was
    /// not shown: at the same address, a header it names with no value, the
    /// headers helper and the OAuth client it leaves out, and the secret of
    /// the same client it leaves out stay as `before` kept them. At another
    /// address it is as given: no secret follows to another server.
    pub fn over(mut self, before: &BridgeMcp) -> Self {
        if self.url != before.url {
            return self;
        }
        if self.oauth.is_none() {
            self.oauth.clone_from(&before.oauth);
        }
        for (name, value) in &mut self.headers {
            if value.is_empty()
                && let Some(kept) = before.headers.get(name)
            {
                value.clone_from(kept);
            }
        }
        if self.headers_helper.is_none() {
            self.headers_helper.clone_from(&before.headers_helper);
        }
        if let (Some(oauth), Some(kept)) = (self.oauth.as_mut(), before.oauth.as_ref())
            && oauth.client_secret.is_none()
            && oauth.client_id == kept.client_id
        {
            oauth.client_secret.clone_from(&kept.client_secret);
        }
        self
    }

    /// Whether the bridge can reach it as written; the address is checked
    /// as it will be once its `${…}` are taken from the environment.
    pub fn validate(&self) -> Result<(), String> {
        let shown = expand(&self.url, |_| Some("x".into()))?;
        let schemes: &[&str] = match self.transport {
            Transport::Http | Transport::Sse => &["https://", "http://"],
            Transport::WebSocket => &["wss://", "ws://"],
        };
        if !self.url.starts_with("${") && !schemes.iter().any(|scheme| shown.starts_with(scheme)) {
            return Err(format!("a {} MCP server is at a {} address", self.transport.word(), schemes.join(" or ")));
        }
        for (name, value) in &self.headers {
            if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_!#$%&'*+.^`|~".contains(&b)) {
                return Err(format!("{name} cannot name a header"));
            }
            if value.contains(['\0', '\r', '\n']) {
                return Err(format!("the header {name} holds a line break or NUL"));
            }
            expand(value, |_| Some("x".into()))?;
        }
        if self.headers_helper.as_ref().is_some_and(|helper| helper.trim().is_empty() || helper.contains('\0')) {
            return Err("the headers helper names no command".into());
        }
        Ok(())
    }
}

/// `text` with each `${NAME}` and `${NAME:-default}` taken from `lookup`, as
/// Claude Code takes them in its MCP configuration; a name not set, without
/// a default, is an error that names it.
pub fn expand(text: &str, lookup: impl Fn(&str) -> Option<String>) -> Result<String, String> {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("${") {
        out.push_str(&rest[..at]);
        let after = &rest[at + 2..];
        let end = after.find('}').ok_or_else(|| format!("{text} opens a ${{ it does not close"))?;
        let inner = &after[..end];
        let (name, default) = match inner.split_once(":-") {
            Some((name, default)) => (name, Some(default)),
            None => (inner, None),
        };
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return Err(format!("{inner} cannot name an environment variable"));
        }
        match lookup(name).filter(|value| !value.is_empty()).or_else(|| default.map(str::to_string)) {
            Some(value) => out.push_str(&value),
            None => return Err(format!("the environment variable {name} is not set")),
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}
