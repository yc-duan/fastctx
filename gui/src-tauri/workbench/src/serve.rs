//! One private stdio stream per workbench instance. The lifetime connection is
//! independent of the page, so replacing the page cannot orphan the node.

use crate::{
    connection::Connection,
    pipe::{self, Output, Request},
    port::Invocation,
    window::Page,
};
use std::{sync::Arc, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, BufReader},
    task::JoinSet,
};

const SAFE_NUMBER: u64 = 1 << 53;

struct Session {
    epoch: u64,
    previous: u64,
    documents: bool,
    page: Option<Arc<Page>>,
    tasks: JoinSet<()>,
    output: Output,
    connection: Connection,
}

impl Session {
    fn new(connection: Connection, output: Output, documents: bool) -> Self {
        Self { epoch: 0, previous: 0, documents, page: None, tasks: JoinSet::new(), output, connection }
    }

    fn close(&mut self) {
        self.tasks.abort_all();
        if let Some(page) = self.page.take() {
            page.close(self.documents);
        }
    }

    fn accept(&mut self, request: Request) -> Result<(), String> {
        match request {
            Request::Open { epoch, .. } => {
                if epoch <= self.epoch || epoch >= SAFE_NUMBER {
                    return Err("Invalid page generation.".into());
                }
                self.close();
                self.epoch = epoch;
                self.previous = 0;
                if self.documents {
                    self.tasks.spawn(crate::access::protect(self.connection.world(), self.output.clone(), epoch));
                }
                self.page = Some(Arc::new(Page::open(
                    self.connection.clone(),
                    self.output.clone(),
                    epoch,
                    self.connection.cache()?,
                )));
            }
            Request::Close { epoch } if epoch == self.epoch => self.close(),
            Request::Chosen { epoch, id, paths, error } if epoch == self.epoch => {
                if let Some(page) = self.page.as_ref() {
                    page.handle.dialogs.chosen(id, paths, error);
                }
            }
            Request::Invoke { epoch, id, command, args } if epoch == self.epoch => {
                if id <= self.previous || id >= SAFE_NUMBER || command.len() > 96 {
                    return Err("Invalid editor request number or name.".into());
                }
                self.previous = id;
                let Some(page) = self.page.clone() else { return Err("The editor page has closed.".into()) };
                let output = self.output.clone();
                if self.documents && !crate::access::document_command(&command) {
                    return output.post(epoch, id, "error", "This channel is only for documents.");
                }
                let Some(handler) = crate::registered(&command) else {
                    return output.post(epoch, id, "error", "Unknown editor command.");
                };
                // Reserve headroom for acknowledgements and file slices.
                let internal = matches!(
                    command.as_str(),
                    "unwatch"
                        | "cancel_upload"
                        | "cancel_read"
                        | "watch_delivery_ack"
                        | "watch_delivery_resend"
                        | "upload_slice"
                        | "composer_document_input"
                );
                if self.tasks.len() >= (if internal { 240 } else { 176 }) {
                    return output.post(epoch, id, "error", "Too many pending editor operations.");
                }
                let call = Invocation { id, page, parameters: args };
                self.tasks.spawn(async move {
                    if let Err(error) = handler(call).await {
                        let _ = output.post(epoch, id, "error", error);
                    }
                });
            }
            _ => {}
        }
        Ok(())
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.close();
    }
}

pub(super) async fn run() -> Result<(), String> {
    let (output, mut packets, mut lost) = pipe::channel();
    let mut input = BufReader::new(tokio::io::stdin());
    let mut stdout = tokio::io::stdout();
    let connection = Connection::open()?;
    let client = connection.connect().await?;
    output.post(0, 0, "ready", connection.status(&client))?;
    let mut session = Session::new(connection.clone(), output.clone(), false);
    let mut documents = Session::new(connection.clone(), output.clone(), true);
    let mut lease = Box::pin(async move {
        let mut client = client;
        loop {
            client.closed().await;
            tokio::time::sleep(Duration::from_millis(250)).await;
            client = match connection.reconnect().await {
                Ok(client) => client,
                Err(error) => return Err(error),
            };
            output.post(0, 0, "node", connection.status(&client))?;
        }
    });
    let mut previous = Vec::new();
    loop {
        let room = pipe::INBOUND.saturating_sub(previous.len() as u64);
        if room == 0 {
            return Err("Oversized editor input.".into());
        }
        let mut part = (&mut input).take(room);
        tokio::select! {
            _ = lost.changed() => return Err("The editor stopped reading.".into()),
            result = &mut lease => return result,
            Some(packet) = packets.recv() => packet.write(&mut stdout).await.map_err(|e| e.to_string())?,
            Some(result) = documents.tasks.join_next() => if let Err(error) = result && !error.is_cancelled() {
                return Err("An editor document stopped unexpectedly.".into());
            },
            Some(result) = session.tasks.join_next() => if let Err(error) = result && !error.is_cancelled() {
                return Err("An editor operation stopped unexpectedly.".into());
            },
            received = part.read_until(b'\n', &mut previous) => {
                if received.map_err(|e| e.to_string())? == 0 {
                    return Ok(());
                }
                if !previous.ends_with(b"\n") {
                    return Err("Incomplete editor input.".into());
                }
                let request: Request = serde_json::from_slice(&previous).map_err(|_| "Invalid editor input.".to_owned())?;
                previous.clear();
                if previous.capacity() > 512 * 1024 {
                    previous.shrink_to(16 * 1024);
                }
                let files = match request {
                    Request::Open { documents: files, epoch } => {
                        if epoch <= session.epoch.max(documents.epoch) {
                            return Err("Repeated editor generation.".into());
                        }
                        files
                    }
                    _ => request.epoch() == documents.epoch && documents.epoch != 0,
                };
                if files { documents.accept(request)?; } else { session.accept(request)?; }
            }
        }
    }
}
