//! The credentials a machine keeps for a server it bridges: a private file
//! of the account's on that machine, never sent anywhere but to the server
//! and its authorization server. Every bridge using the server reads it;
//! one refresh at a time happens under a lock file beside it, so a refresh
//! token used once is not used again by another. A refresh, once begun, is
//! carried through to the file even where the request that needed it is
//! dropped: an authorization server that turns its refresh tokens over has
//! used the old one up the moment it answers.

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
    /// The server's address they were granted for, as it was asked then:
    /// a bridge of another address never sends them.
    #[serde(default)]
    pub server: String,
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
    /// When the access token was granted, in seconds since the epoch; none
    /// as an earlier release kept it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub granted_at: Option<i64>,
}

impl Kept {
    /// Takes in what a token endpoint granted.
    pub fn granted(&mut self, granted: oauth::Granted) {
        let now = now();
        self.access_token = Some(granted.access_token);
        if granted.refresh_token.is_some() {
            self.refresh_token = granted.refresh_token;
        }
        self.expires_at = granted.expires_in.map(|seconds| now + i64::try_from(seconds).unwrap_or(i64::MAX / 2));
        self.granted_at = Some(now);
        if granted.scope.is_some() {
            self.scope = granted.scope;
        }
    }

    /// Whether the access token is sent as it is: until `EARLY` before it
    /// ends, or half its life before where it lives less than twice that,
    /// so a token granted for a minute is not refreshed for every request.
    fn fresh(&self) -> bool {
        let Some(end) = self.expires_at else { return self.access_token.is_some() };
        let early = self.granted_at.map_or(EARLY, |granted| ((end - granted) / 2).clamp(0, EARLY));
        self.access_token.is_some() && end - early > now()
    }
}

/// Whether `kept` holds an access token to send: fresh, and not `refused`,
/// the token the server just refused.
fn usable(kept: &Kept, refused: Option<&str>) -> bool {
    kept.fresh() && refused.is_none_or(|refused| kept.access_token.as_deref() != Some(refused))
}

/// `kept`, where it was granted for `server`: credentials granted for
/// another address are never sent.
fn ours(kept: Kept, server: &str) -> Result<Kept, String> {
    if kept.server == server { Ok(kept) } else { Err(format!("{AGAIN}: its address changed")) }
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

/// Takes the credentials at `path` away, under the lock a refresh holds: one
/// under way is not written back after them. None kept means none is under
/// way either, for a refresh holds the lock over credentials it read.
pub async fn forget(path: &Path) -> Result<(), String> {
    if !fastctx_platform::disk::exists(path).unwrap_or(true) {
        return Ok(());
    }
    let _held = lock(path).await?;
    remove(path)
}

/// `forget` without waiting: whether they are gone, or a refresh holds them
/// now.
pub fn forget_now(path: &Path) -> Result<bool, String> {
    if !fastctx_platform::disk::exists(path).unwrap_or(true) {
        return Ok(true);
    }
    let held = FileLock::try_acquire(&lock_of(path)).map_err(|e| format!("locking the server's credentials: {e}"))?;
    if held.is_none() {
        return Ok(false);
    }
    remove(path).map(|()| true)
}

fn remove(path: &Path) -> Result<(), String> {
    match fastctx_platform::disk::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("removing {}: {e}", path.display())),
    }
}

/// Waits until no refresh of the credentials at `path` is under way: what a
/// bridge does before it ends, so a refresh its host's leaving cut loose
/// from its request is kept.
pub async fn settle(path: &Path) {
    if fastctx_platform::disk::exists(path).unwrap_or(false) {
        let _held = lock(path).await;
    }
}

/// The access token to send to `server`: the one kept for it while it is
/// fresh and is not `refused`, the token the server just refused; else a
/// new one from the refresh token, kept before it is given. Credentials
/// granted for another address are never sent.
pub async fn bearer(client: &Arc<Client>, path: &Path, server: &str, refused: Option<&str>) -> Result<String, String> {
    let kept = ours(read(path)?.ok_or(AGAIN)?, server)?;
    if usable(&kept, refused) {
        return Ok(kept.access_token.expect("a fresh token"));
    }
    // The refresh goes on by itself: a request dropped while the token
    // endpoint answers leaves no used-up refresh token kept as the next.
    let (client, path, server) = (client.clone(), path.to_path_buf(), server.to_string());
    let refused = refused.map(str::to_string);
    fastctx_platform::task::spawn(async move { renew(&client, &path, &server, refused.as_deref()).await })
        .await
        .map_err(|error| format!("refreshing the server's credentials: {error}"))?
}

/// A new access token from the refresh token, under the lock, kept before it
/// is given; or the one another bridge kept while this one waited.
async fn renew(client: &Arc<Client>, path: &Path, server: &str, refused: Option<&str>) -> Result<String, String> {
    let _held = lock(path).await?;
    // Another bridge may have refreshed it while this one waited, or the
    // credentials been taken away.
    let mut kept = ours(read(path)?.ok_or(AGAIN)?, server)?;
    if usable(&kept, refused) {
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
