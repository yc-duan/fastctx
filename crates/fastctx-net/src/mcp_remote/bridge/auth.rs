//! The credentials a bridge sends: the headers kept for the server, with
//! `${…}` taken from the environment; what its headers helper prints; and
//! the OAuth access token kept for it, refreshed as it ends or is refused.

use super::Spec;
use crate::mcp_remote::http::Client;
use crate::mcp_remote::tokens;
use fastctx_types::mcp_bridge::expand;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// How long a headers helper may take.
const HELPER_WITHIN: Duration = Duration::from_secs(30);
/// The most a headers helper's output is read.
const HELPER_MOST: u64 = 1024 * 1024;

pub(super) struct Auth {
    name: String,
    url: String,
    fixed: Vec<(String, String)>,
    helper: Option<String>,
    helped: tokio::sync::Mutex<Option<Vec<(String, String)>>>,
    tokens: Option<PathBuf>,
    client: Arc<Client>,
}

/// Headers made for one request, and the token among them.
pub(super) struct Prepared {
    pub headers: Vec<(String, String)>,
    token: Option<String>,
}

/// The credentials a server refused, to be made anew.
#[derive(Clone, Default)]
pub(super) struct Refused {
    token: Option<String>,
}

impl Prepared {
    pub(super) fn refused(&self) -> Refused {
        Refused { token: self.token.clone() }
    }
}

impl Auth {
    pub(super) fn new(spec: &Spec, url: &str, client: Arc<Client>) -> Result<Self, String> {
        let mut fixed = Vec::new();
        for (name, value) in &spec.bridge.headers {
            fixed.push((name.clone(), expand(value, |name| std::env::var(name).ok())?));
        }
        let tokens = match (&spec.bridge.oauth, &spec.tokens) {
            (Some(_), Some(path)) => Some(path.clone()),
            (Some(_), None) => return Err("the server is authorized with OAuth, and no credentials were named".into()),
            (None, _) => None,
        };
        Ok(Self {
            name: spec.name.clone(),
            url: url.to_string(),
            fixed,
            helper: spec.bridge.headers_helper.clone(),
            helped: tokio::sync::Mutex::new(None),
            tokens,
            client,
        })
    }

    /// The headers for a request: those kept, those the helper prints over
    /// them, and the access token over both. `refused`, what the server
    /// refused last: the helper is run again and the token refreshed.
    pub(super) async fn headers(&self, refused: Option<&Refused>) -> Result<Prepared, String> {
        let mut headers = self.fixed.clone();
        if let Some(helper) = &self.helper {
            let mut helped = self.helped.lock().await;
            if helped.is_none() || refused.is_some() {
                *helped = Some(self.help(helper).await?);
            }
            for (name, value) in helped.clone().unwrap_or_default() {
                headers.retain(|(kept, _)| !kept.eq_ignore_ascii_case(&name));
                headers.push((name, value));
            }
        }
        let mut token = None;
        if let Some(path) = &self.tokens {
            let refused_token = refused.and_then(|refused| refused.token.as_deref());
            let bearer = tokens::bearer(&self.client, path, &self.url, refused_token).await?;
            headers.retain(|(kept, _)| !kept.eq_ignore_ascii_case("authorization"));
            headers.push(("Authorization".into(), format!("Bearer {bearer}")));
            token = Some(bearer);
        }
        Ok(Prepared { headers, token })
    }

    /// Runs the headers helper in the user's shell, as Claude Code runs it,
    /// and reads the JSON object of headers it prints.
    async fn help(&self, helper: &str) -> Result<Vec<(String, String)>, String> {
        #[cfg(windows)]
        let mut command = {
            // cmd.exe reads its line itself: the command goes to it as it
            // was written, not quoted again for a program's arguments.
            let mut command = tokio::process::Command::new("cmd");
            command.raw_arg(format!("/D /S /C \"{helper}\""));
            command
        };
        #[cfg(not(windows))]
        let mut command = {
            let mut command = tokio::process::Command::new("/bin/sh");
            command.arg("-c").arg(helper);
            command
        };
        command
            .env("CLAUDE_CODE_MCP_SERVER_NAME", &self.name)
            .env("CLAUDE_CODE_MCP_SERVER_URL", &self.url)
            .env("FASTCTX_MCP_SERVER_NAME", &self.name)
            .env("FASTCTX_MCP_SERVER_URL", &self.url)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true);
        let run = async {
            use tokio::io::AsyncReadExt as _;
            let mut child = command.spawn().map_err(|e| format!("running the headers helper: {e}"))?;
            let mut printed = Vec::new();
            if let Some(stdout) = child.stdout.take() {
                stdout
                    .take(HELPER_MOST)
                    .read_to_end(&mut printed)
                    .await
                    .map_err(|e| format!("reading the headers helper: {e}"))?;
            }
            let status = child.wait().await.map_err(|e| format!("running the headers helper: {e}"))?;
            Ok::<_, String>((status, printed))
        };
        let (status, printed) = tokio::time::timeout(HELPER_WITHIN, run)
            .await
            .map_err(|_| format!("the headers helper did not finish within {} s", HELPER_WITHIN.as_secs()))??;
        // What it says of a failure may hold the very secrets it makes: it
        // is not shown.
        if !status.success() {
            return Err(format!("the headers helper failed ({status})"));
        }
        let printed: serde_json::Value =
            serde_json::from_slice(&printed).map_err(|e| format!("the headers helper printed no JSON object: {e}"))?;
        let object = printed.as_object().ok_or("the headers helper printed no JSON object")?;
        let mut headers = Vec::new();
        for (name, value) in object {
            let value =
                value.as_str().ok_or_else(|| format!("the headers helper gave {name} a value that is not text"))?;
            if value.contains(['\r', '\n', '\0']) {
                return Err(format!("the headers helper gave {name} a line break"));
            }
            headers.push((name.clone(), value.to_string()));
        }
        Ok(headers)
    }
}
