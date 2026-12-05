//! The credentials a machine keeps for a server it bridges: a private file
//! of the account's on that machine, never sent anywhere but to the server
//! and its authorization server. Every bridge using the server reads it;
//! one refresh at a time happens under a lock file beside it, so a refresh
//! token used once is not used again by another.

use super::http::Client;
use super::oauth::{self, Registered};
use fastctx_platform::lock::FileLock;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// A token this close to its end is refreshed before it is sent, in seconds.
const EARLY: i64 = 60;

/// What the server's next request needs: the user to authorize it again.
pub const AGAIN: &str = "the server needs authorizing again";

/// The credentials and the client they were granted to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    pub issuer: String,
    pub token_endpoint: String,
    pub resource: String,
    pub client: Registered,
    /// Where the browser comes back to, as the client was registered.
    pub redirect: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub access_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<String>,
    /// When the access token ends, in seconds since the epoch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<i64>,
}

impl Kept {
    /// Takes in what a token endpoint granted.
    pub fn granted(&mut self, granted: oauth::Granted) {
        self.access_token = Some(granted.access_token);
        if granted.refresh_token.is_some() {
            self.refresh_token = granted.refresh_token;
        }
        self.expires_at = granted.expires_in.map(|seconds| now() + i64::try_from(seconds).unwrap_or(i64::MAX / 2));
        if granted.scope.is_some() {
            self.scope = granted.scope;
        }
    }

    fn fresh(&self) -> bool {
        self.access_token.is_some() && self.expires_at.is_none_or(|end| end - EARLY > now())
    }
}

fn now() -> i64 {
    jiff::Timestamp::now().as_second()
}

fn lock_of(path: &Path) -> PathBuf {
    path.with_extension("lock")
}

pub fn read(path: &Path) -> Result<Option<Kept>, String> {
    match fastctx_platform::disk::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map(Some).map_err(|e| format!("reading {}: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("reading {}: {e}", path.display())),
    }
}

pub fn write(path: &Path, kept: &Kept) -> Result<(), String> {
    fastctx_platform::ensure_private_dir(path.parent().expect("a credentials directory")).map_err(|e| e.to_string())?;
    fastctx_platform::publish(
        path,
        &serde_json::to_vec_pretty(kept).expect("credentials serialize"),
        fastctx_platform::Permissions::Private,
    )
    .map_err(|e| format!("writing {}: {e}", path.display()))
}

/// Takes the lock beside `path` off the async threads.
pub async fn lock(path: &Path) -> Result<FileLock, String> {
    let lock = lock_of(path);
    if let Some(parent) = lock.parent() {
        fastctx_platform::ensure_private_dir(parent).map_err(|e| e.to_string())?;
    }
    fastctx_platform::task::spawn_blocking(move || FileLock::acquire(&lock))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("locking the server's credentials: {e}"))
}

/// The access token to send: the one kept while it is fresh and is not
/// `refused`, the token the server just refused; else a new one from the
/// refresh token, kept before it is given.
pub async fn bearer(client: &Arc<Client>, path: &Path, refused: Option<&str>) -> Result<String, String> {
    let usable = |kept: &Kept| match refused {
        None => kept.fresh(),
        Some(refused) => kept.access_token.as_deref().is_some_and(|token| token != refused) && kept.fresh(),
    };
    let kept = read(path)?.ok_or(AGAIN)?;
    if usable(&kept) {
        return Ok(kept.access_token.expect("a fresh token"));
    }
    let _held = lock(path).await?;
    // Another bridge may have refreshed it while this one waited.
    let mut kept = read(path)?.ok_or(AGAIN)?;
    if usable(&kept) {
        return Ok(kept.access_token.expect("a fresh token"));
    }
    let Some(refresh_token) = kept.refresh_token.clone() else {
        return Err(format!("{AGAIN}: its token ended and it gave no refresh token"));
    };
    let granted = oauth::refresh(client, &kept.token_endpoint, &kept.client, &refresh_token, &kept.resource)
        .await
        .map_err(|why| format!("{AGAIN}: {why}"))?;
    kept.granted(granted);
    write(path, &kept)?;
    Ok(kept.access_token.expect("a granted token"))
}
