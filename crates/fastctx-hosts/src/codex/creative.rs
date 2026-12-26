//! A turn can give imagegen and Sound original files without mounting the
//! computer where Codex runs. The app-server sees only this turn's sealed
//! inputs through the read subset of its executor protocol.

mod reader;

use super::{CodexHost, server::AppServer};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use fastctx_platform::sync::Mutex;
use serde_json::json;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::sync::OnceCell;

const ROOT: &str = "/fastctx-media";
const ENDED: &str = "the Codex turn ended; prepare the reference again in the current turn";

pub(super) struct Inputs {
    turn: String,
    mounted: OnceCell<Mount>,
}

struct Mount {
    files: reader::Files,
    listener: tokio::task::JoinHandle<()>,
    _slot: Slot,
}

impl Drop for Mount {
    fn drop(&mut self) {
        self.listener.abort();
    }
}

// environment/add replaces by name. Reuse the names (but never a server,
// credential, file name or open handle) to bound the app-server registry.
static OCCUPIED: AtomicU64 = AtomicU64::new(0);
struct Slot(u32);

impl Slot {
    fn take() -> Result<Slot, String> {
        OCCUPIED
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |used| (used != u64::MAX).then(|| used | (used + 1)))
            .map(|used| Self(used.trailing_ones()))
            .map_err(|_| "too many turns are using media references at once".to_string())
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        OCCUPIED.fetch_and(!(1 << self.0), Ordering::Release);
    }
}

fn random() -> Result<String, String> {
    let mut bytes = [0; 24];
    getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

impl Mount {
    async fn attach(server: &AppServer, thread: &str, turn: &str) -> Result<Self, String> {
        let slot = Slot::take()?;
        let id = format!("fastctx-media-{}-{}", server.pid(), slot.0);
        let token = random()?;
        let files = Arc::new(Mutex::new(HashMap::new()));
        let listener =
            tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await.map_err(|e| e.to_string())?;
        let url = format!("ws://{}", listener.local_addr().map_err(|e| e.to_string())?);
        let task = fastctx_platform::task::spawn(reader::serve(listener, token.clone(), files.clone()));
        let mount = Self { files, listener: task, _slot: slot };
        server
            .request(
                "environment/add",
                json!({
                    "environmentId":id,"execServerUrl":url,"authBearerToken":token,"connectTimeoutMs":3500
                }),
            )
            .await
            .map_err(|_| "this Codex app-server could not register a private media reader; check the CLI version")?;
        // Establish the connection, including bearer authentication, before
        // changing the turn. Never fall back to a local execution environment.
        let info = server
            .request("environment/info", json!({"environmentId":id}))
            .await
            .map_err(|_| "Codex could not connect to the private media reader")?;
        if info["cwd"] != format!("file://{ROOT}") {
            return Err("Codex did not confirm the private media reader".into());
        }
        let response = server
            .request(
                "turn/settings/update",
                json!({
                    "threadId":thread,"turnId":turn,"environments":[{"environmentId":id,"cwd":ROOT}]
                }),
            )
            .await
            .map_err(|e| format!("Codex could not select the media reader for this turn: {e}"))?;
        if response["status"] != "applied" {
            return Err(ENDED.into());
        }
        Ok(mount)
    }
}

impl CodexHost {
    /// Inputs are visible from the next model step, never from the same
    /// in-flight code cell. A later turn must request its own references.
    pub async fn prepare_media(
        &self,
        thread: &str,
        turn: &str,
        file: std::fs::File,
        extension: &str,
    ) -> Result<String, String> {
        if !matches!(extension, "png" | "jpg" | "webp" | "gif" | "dat") {
            return Err("unsupported media reference".into());
        }
        let (server, inputs) = {
            let mut state = self.lock();
            let server = state.server.as_ref().ok_or(ENDED)?.0.clone();
            let entry = state.threads.get_mut(thread).ok_or(ENDED)?;
            if entry.turn.as_deref() != Some(turn) || entry.spec.as_ref().is_none_or(|s| s.native_resume) {
                return Err(ENDED.into());
            }
            if entry.creative.as_ref().is_some_and(|s| s.turn != turn) {
                entry.creative = None;
            }
            let inputs = entry
                .creative
                .get_or_insert_with(|| Arc::new(Inputs { turn: turn.to_owned(), mounted: OnceCell::new() }))
                .clone();
            (server, inputs)
        };
        let mount = tokio::time::timeout(
            Duration::from_secs(15),
            inputs.mounted.get_or_try_init(|| Mount::attach(&server, thread, turn)),
        )
        .await
        .map_err(|_| "Codex did not confirm its media reader in time")??;
        if self.running_turn(thread).as_deref() != Some(turn) {
            return Err(ENDED.into());
        }
        let path = format!("{ROOT}/{}.{extension}", random()?);
        let size = file.metadata().map_err(|e| e.to_string())?.len();
        let mut files = mount.files.lock();
        if files.len() >= 32 || files.values().map(|f| f.size).sum::<u64>() + size > 128 << 20 {
            return Err("too many originals in one turn; start a new turn for the next batch".into());
        }
        files.insert(format!("file://{path}"), Arc::new(reader::Original { file: Mutex::new(file), size }));
        Ok(path)
    }
}
