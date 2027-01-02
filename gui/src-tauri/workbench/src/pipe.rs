//! A bounded local pipe. A JSON line names every message; for binary reads
//! the next N bytes are the file response, not another JSON array or base64
//! string. A missing channel event invalidates the entire page generation.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::{path::PathBuf, sync::Arc};
use tokio::io::{AsyncWrite, AsyncWriteExt};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc, watch};

pub const INBOUND: u64 = 16 << 20;
const QUEUE: usize = 32 << 20;
const BINARY: usize = 65 << 20;

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Open {
        epoch: u64,
        #[serde(default)]
        documents: bool,
    },
    Close {
        epoch: u64,
    },
    Invoke {
        epoch: u64,
        id: u64,
        command: String,
        args: Map<String, Value>,
    },
    Chosen {
        epoch: u64,
        id: u64,
        paths: Vec<PathBuf>,
        error: Option<String>,
    },
}

impl Request {
    pub fn epoch(&self) -> u64 {
        match self {
            Self::Open { epoch, .. }
            | Self::Close { epoch }
            | Self::Invoke { epoch, .. }
            | Self::Chosen { epoch, .. } => *epoch,
        }
    }
}

#[derive(Clone)]
pub struct Output {
    send: mpsc::Sender<Packet>,
    budget: Arc<Semaphore>,
    binary: Arc<Semaphore>,
    lost: watch::Sender<()>,
}

pub struct Packet {
    header: Vec<u8>,
    body: Vec<u8>,
    _limit: OwnedSemaphorePermit,
}

#[derive(Serialize)]
struct Frame<'a, T> {
    epoch: u64,
    id: u64,
    kind: &'a str,
    value: T,
}

pub fn channel() -> (Output, mpsc::Receiver<Packet>, watch::Receiver<()>) {
    let (send, receiver) = mpsc::channel(512);
    let (lost, failed) = watch::channel(());
    let out = Output { send, lost, budget: Arc::new(Semaphore::new(QUEUE)), binary: Arc::new(Semaphore::new(1)) };
    (out, receiver, failed)
}

impl Packet {
    pub async fn write(&self, pipe: &mut (impl AsyncWrite + Unpin)) -> std::io::Result<()> {
        pipe.write_all(&self.header).await?;
        pipe.write_all(&self.body).await?;
        pipe.flush().await
    }
}

impl Output {
    pub fn post(&self, epoch: u64, id: u64, kind: &str, value: impl Serialize) -> Result<(), String> {
        let mut header = serde_json::to_vec(&Frame { epoch, id, kind, value })
            .map_err(|_| "Cannot encode this response.".to_owned())?;
        header.push(b'\n');
        if header.len() > QUEUE {
            return Err("This response is too large. Save the original instead.".into());
        }
        let sent = self
            .budget
            .clone()
            .try_acquire_many_owned(header.len() as u32)
            .ok()
            .and_then(|limit| self.send.try_send(Packet { header, body: vec![], _limit: limit }).ok());
        sent.ok_or_else(|| self.disconnect())
    }

    pub fn disconnect(&self) -> String {
        self.lost.send_replace(());
        "The editor stopped accepting messages.".into()
    }

    pub async fn binary(&self, epoch: u64, id: u64, body: Vec<u8>) -> Result<(), String> {
        if body.len() > BINARY {
            return Err("This file is too large to preview. Use Save As.".into());
        }
        let limit = self.binary.clone().acquire_owned().await.map_err(|_| self.disconnect())?;
        let mut header = serde_json::to_vec(&Frame { epoch, id, kind: "binary", value: body.len() })
            .map_err(|_| self.disconnect())?;
        header.push(b'\n');
        self.send.send(Packet { header, body, _limit: limit }).await.map_err(|_| self.disconnect())
    }
}
