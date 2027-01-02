//! Stream a WebView File without a second file on the device. The shell
//! asks for a single slice at a time, first to hash the immutable Blob and
//! then as the receiving computer consumes it. Each ticket works once.

mod document;

use crate::port::ipc::Channel;
use crate::{NotSaid, Shell};
use fastctx_client::World;
use fastctx_platform::sync::Mutex;
use fastctx_types::{
    ResidentId,
    access::Written,
    attachments::{Attachment, UploadFile, UploadTarget},
    composer::{Updated, UploadScope},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::time::Duration;
#[cfg(not(fastctx_editor))]
use tauri::ipc::InvokeBody;
use tokio::{
    io::{AsyncRead, AsyncWriteExt},
    sync::oneshot,
};

const SLICE: usize = 1024 * 1024;
static IN_FLIGHT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);

type Piece = Result<Vec<u8>, String>;
#[derive(Default)]
pub(crate) struct Uploads {
    running: Mutex<HashMap<String, oneshot::Sender<()>>>,
    waiting: Mutex<HashMap<u32, oneshot::Sender<Piece>>>,
    closed: tokio::sync::watch::Sender<u64>,
}

impl Uploads {
    pub(crate) fn close_page(&self) {
        self.closed.send_modify(|v| *v = v.wrapping_add(1));
        self.waiting.lock().clear();
        #[cfg(target_os = "android")]
        crate::android::clear_documents();
    }
}

#[derive(Serialize, Clone)]
pub(crate) struct Read {
    ticket: u32,
    offset: u64,
    length: usize,
    hashing: bool,
}

struct Ticket<'a>(&'a Uploads, u32);
impl Drop for Ticket<'_> {
    fn drop(&mut self) {
        self.0.waiting.lock().remove(&self.1);
    }
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Destination {
    New { target: UploadTarget },
    Composer { resident: ResidentId, scope: UploadScope },
}

#[derive(Deserialize)]
pub(crate) struct File {
    attempt: String,
    document: Option<String>,
    name: String,
    media_type: String,
    size: u64,
    machine: Option<Written>,
    destination: Destination,
}

#[derive(Serialize)]
pub(crate) struct Received {
    attachment: Attachment,
    #[serde(skip_serializing_if = "Option::is_none")]
    updated: Option<Result<Updated, String>>,
}

fn failed(message: impl ToString) -> NotSaid {
    NotSaid { message: message.to_string(), again: false }
}

/// Raw bytes on desktop. Android's JSON transport uses a bounded base64
/// string to avoid allocating one JSON value per byte of the slice.
#[cfg(not(fastctx_editor))]
#[fastctx_gui_command::command]
pub(crate) async fn upload_slice(
    uploads: crate::port::State<'_, Uploads>,
    request: tauri::ipc::Request<'_>,
) -> Result<(), String> {
    use base64::Engine as _;
    let ticket = match request.body() {
        InvokeBody::Raw(_) => {
            request.headers().get("ticket").and_then(|s| s.to_str().ok()).and_then(|s| s.parse().ok())
        }
        InvokeBody::Json(value) => value["ticket"].as_u64().and_then(|n| u32::try_from(n).ok()),
    }
    .ok_or("missing upload ticket")?;
    let waiting = uploads.waiting.lock().remove(&ticket).ok_or("the upload is no longer waiting")?;
    let bytes = match request.body() {
        InvokeBody::Raw(bytes) if bytes.len() <= SLICE => Ok(bytes.clone()),
        InvokeBody::Json(value) => match (&value["data"], &value["error"]) {
            (_, serde_json::Value::String(why)) => Err(why.clone()),
            (serde_json::Value::String(data), _) if data.len() <= SLICE.div_ceil(3) * 4 => {
                base64::engine::general_purpose::STANDARD.decode(data).map_err(|e| e.to_string())
            }
            _ => Err("invalid file slice".into()),
        },
        _ => Err("invalid file slice".into()),
    };
    waiting.send(bytes).map_err(|_| "the upload has ended".to_string())
}

#[cfg(fastctx_editor)]
#[crate::port::command]
pub(crate) fn upload_slice(
    uploads: crate::port::State<'_, Uploads>,
    ticket: u32,
    data: Option<String>,
    error: Option<String>,
) -> Result<(), String> {
    use base64::Engine as _;
    let waiting = uploads.waiting.lock().remove(&ticket).ok_or("the upload is no longer waiting")?;
    let bytes = match (data, error) {
        (_, Some(why)) => Err(why),
        (Some(data), _) if data.len() <= SLICE.div_ceil(3) * 4 => {
            base64::engine::general_purpose::STANDARD.decode(data).map_err(|e| e.to_string())
        }
        _ => Err("invalid file slice".into()),
    };
    waiting.send(bytes).map_err(|_| "the upload has ended".to_string())
}

struct Source<'a> {
    uploads: &'a Uploads,
    take: Channel<Read>,
    size: u64,
}

impl Source<'_> {
    async fn piece(&self, offset: u64, hashing: bool) -> Result<Vec<u8>, NotSaid> {
        let length = (self.size - offset).min(SLICE as u64) as usize;
        let (answer, reading) = oneshot::channel();
        let ticket = {
            let mut waiting = self.uploads.waiting.lock();
            loop {
                let key = u32::from_le_bytes(fastctx_net::sign::random().map_err(failed)?);
                if let std::collections::hash_map::Entry::Vacant(place) = waiting.entry(key) {
                    place.insert(answer);
                    break key;
                }
            }
        };
        let _ticket = Ticket(self.uploads, ticket);
        self.take.send(Read { ticket, offset, length, hashing }).map_err(failed)?;
        let bytes = tokio::time::timeout(Duration::from_secs(120), reading)
            .await
            .map_err(|_| failed("the file picker stopped responding"))?
            .map_err(|_| failed("the window closed during upload"))?
            .map_err(failed)?;
        if bytes.len() != length {
            return Err(failed("the selected file changed while it was being read"));
        }
        Ok(bytes)
    }

    async fn digest(&self) -> Result<(String, Option<Vec<u8>>), NotSaid> {
        let mut digest = Sha256::new();
        let mut at = 0;
        let mut single = None;
        while at < self.size {
            let piece = self.piece(at, true).await?;
            digest.update(&piece);
            at += piece.len() as u64;
            if self.size <= SLICE as u64 {
                single = Some(piece);
            }
        }
        Ok((format!("{:x}", digest.finalize()), single))
    }

    async fn feed(&self, mut pipe: tokio::io::DuplexStream) -> Result<(), NotSaid> {
        let mut at = 0;
        while at < self.size {
            let piece = self.piece(at, false).await?;
            pipe.write_all(&piece).await.map_err(failed)?;
            at += piece.len() as u64;
        }
        pipe.shutdown().await.map_err(failed)
    }
}

impl File {
    async fn send(
        &self,
        world: &World,
        description: UploadFile,
        source: impl AsyncRead + Unpin,
    ) -> Result<Received, NotSaid> {
        match &self.destination {
            Destination::New { target } => {
                let attachment = world
                    .upload(target.clone(), self.machine.clone(), description, source)
                    .await
                    .map_err(crate::uploading::not_uploaded)?;
                Ok(Received { attachment, updated: None })
            }
            Destination::Composer { resident, scope } => {
                let reply = world
                    .upload_composer(resident.clone(), self.machine.clone(), description, scope.clone(), source)
                    .await
                    .map_err(crate::uploading::not_uploaded)?;
                Ok(Received { attachment: reply.attachment, updated: Some(reply.updated.map_err(|e| e.message)) })
            }
        }
    }
}

struct Running<'a>(&'a Uploads, String);
impl Drop for Running<'_> {
    fn drop(&mut self) {
        self.0.running.lock().remove(&self.1);
    }
}

/// Stop only the attempt named by this page. The completion of another
/// attempt using the same durable operation is independent.
#[crate::port::command]
pub(crate) fn cancel_upload(uploads: crate::port::State<'_, Uploads>, attempt: String) {
    if let Some(stop) = uploads.running.lock().remove(&attempt) {
        let _ = stop.send(());
    }
}

#[fastctx_gui_command::command]
pub(crate) async fn upload_file(
    shell: crate::port::State<'_, Shell>,
    uploads: crate::port::State<'_, Uploads>,
    file: File,
    take: Channel<Read>,
) -> Result<Received, NotSaid> {
    let mut closed = uploads.closed.subscribe();
    let (stop, stopped) = oneshot::channel();
    {
        let mut running = uploads.running.lock();
        if running.contains_key(&file.attempt) {
            return Err(failed("this file is being sent"));
        }
        running.insert(file.attempt.clone(), stop);
    }
    let _running = Running(&uploads, file.attempt.clone());
    let run = async {
        let _running = IN_FLIGHT.acquire().await.map_err(failed)?;
        let world = shell.world();
        #[cfg(target_os = "android")]
        crate::android::readiness::wait(&world, file.machine.as_ref()).await.map_err(failed)?;
        if let Some(token) = &file.document {
            return document::send(&world, &file, token, &take).await;
        }
        let source = Source { uploads: &uploads, take, size: file.size };
        let (sha256, single) = source.digest().await?;
        let media_type = if file.media_type.is_empty() {
            fastctx_client::attachments::media_type_of(&file.name).into()
        } else {
            file.media_type.clone()
        };
        let description = UploadFile { name: file.name.clone(), media_type, size: file.size, sha256 };
        let mut again = crate::uploading::Retries::default();
        loop {
            let result = if let Some(body) = &single {
                file.send(&world, description.clone(), body.as_slice()).await
            } else {
                let (reader, writer) = tokio::io::duplex(SLICE);
                let upload = file.send(&world, description.clone(), reader);
                tokio::pin!(upload);
                tokio::select! {
                    biased;
                    result=&mut upload=>result,
                    sent=source.feed(writer)=>{sent?;upload.await}
                }
            };
            match result {
                Err(error)
                    if error.again
                        && matches!(file.destination, Destination::New { target: UploadTarget::Sent { .. } }) =>
                {
                    again.pause(&world, file.machine.as_ref(), error.message).await?;
                }
                other => return other,
            }
        }
    };
    tokio::select! {
        _=stopped=>Err(failed("the attachment was removed")),
        _ = closed.changed()=>Err(failed("the window closed during upload")),
        result=run=>result,
    }
}
