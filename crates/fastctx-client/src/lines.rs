//! Live ownership of a line source, and cancellable independent requests.

use crate::{Client, Error, World};
use fastctx_types::access::Written;
use fastctx_types::lines::{Decoding, Reply as LinesReply, Request, Result as Answer};
use fastctx_types::{Call, Reply};
use std::collections::HashMap;

#[derive(Default)]
pub(crate) struct Sources {
    generation: u64,
    held: HashMap<(Written, String), (Written, Held)>,
}
pub(crate) enum Held {
    Local { _client: Client },
    Remote { _lease: fastctx_net::lines::Lease },
    Kept { cache: std::sync::Arc<crate::cache::Cache>, key: String, closed: tokio::sync::watch::Sender<()> },
}

impl World {
    pub fn close_line_sources(&self) {
        let mut sources = self.line_sources.lock();
        sources.generation += 1;
        sources.held.clear();
    }

    /// Open once, retain the returned machine/source pair, close on leaving
    /// the viewer. Dropping the last World also closes all owned sources.
    pub async fn open_lines(
        &self,
        machine: Option<Written>,
        path: String,
        decoding: Decoding,
    ) -> Result<LinesReply, Error> {
        // Artifact indexes of earlier releases carry no hub, so they cannot
        // identify the cached file of a hub-qualified source.
        if let Some(cache) = self.cache().cloned()
            && let Some(machine) = machine.clone()
            && machine.hub.is_none()
            && let Some(frozen) = cache.frozen(&machine.name, &path, &decoding)
        {
            return self.open_frozen_lines(cache, frozen, machine, path, decoding).await;
        }
        self.open_network_lines(machine, path, decoding).await
    }

    pub(crate) async fn open_network_lines(
        &self,
        machine: Option<Written>,
        path: String,
        decoding: Decoding,
    ) -> Result<LinesReply, Error> {
        let generation = self.line_sources.lock().generation;
        // The viewer keeps the same (executor, source) through reads, searches
        // and close. The lease pins the endpoint that actually opened it.
        let mut destination = machine.clone();
        let archive = decoding.output().and_then(|(_, archive)| archive).and_then(|archive| {
            let selected = machine.as_ref()?;
            (archive.executor == selected.name)
                .then(|| Written { name: archive.owner.machine.clone(), hub: selected.hub.clone() })
        });
        let mut direct = decoding.clone();
        let actual = match &mut direct {
            Decoding::Immutable { decoding, .. } => decoding.as_mut(),
            inner => inner,
        };
        if let Decoding::Output { archive, .. } = actual {
            *archive = None;
        }
        let (reply, held) = if let Some(home) = archive {
            match self.connect_lines(machine.clone(), path.clone(), direct).await {
                Ok(opened) => opened,
                Err(original) => {
                    let mut home = home;
                    if let Some(device) = self.device()
                        && let Some((_, Some(archive))) = decoding.output()
                    {
                        home = device.destination(&archive.owner.resident, &home).await?;
                    }
                    let opened = self.connect_lines(Some(home.clone()), path, decoding).await.map_err(|_| original)?;
                    // The archive may now be on a different host. The
                    // public handle stays with the original executor.
                    home.name = opened.0.machine.clone();
                    destination = Some(home);
                    opened
                }
            }
        } else {
            self.connect_lines(machine.clone(), path, direct).await?
        };
        let Answer::Opened { source, .. } = &reply.result else {
            return Err(Error::Unexpected("opened line source".into()));
        };
        let mut sources = self.line_sources.lock();
        if sources.generation != generation {
            return Err(Error::Other("the page owning this line source closed while it opened".into()));
        }
        let requested = machine.unwrap_or_else(|| reply.machine.clone().into());
        let endpoint = destination.unwrap_or_else(|| requested.clone());
        sources.held.insert((requested, source.clone()), (endpoint, held));
        Ok(reply)
    }

    async fn connect_lines(
        &self,
        machine: Option<Written>,
        path: String,
        decoding: Decoding,
    ) -> Result<(LinesReply, Held), Error> {
        if let Some(device) = self.device() {
            let machine = machine.ok_or_else(|| Error::Other("choose the machine holding the text file".into()))?;
            let (reply, lease) = device.open_lines(machine, path, decoding).await?;
            Ok((reply, Held::Remote { _lease: lease }))
        } else {
            let mut client = self.connect().await?;
            let reply = client.call(Call::Lines { machine, request: Request::Open { path, decoding } }).await?;
            let Reply::Lines(reply) = reply else {
                return Err(Error::Unexpected("line source".into()));
            };
            Ok((reply, Held::Local { _client: client }))
        }
    }

    /// Read, find, or await a growth notification. Cancellation drops the
    /// request's separate IPC/network call, leaving the source open.
    pub async fn lines(&self, machine: Written, request: Request) -> Result<LinesReply, Error> {
        let source = match &request {
            Request::Read { source, .. }
            | Request::Find { source, .. }
            | Request::Changed { source, .. }
            | Request::Close { source } => source,
            Request::Open { .. } => return Err(Error::Other("use open_lines to retain its owning connection".into())),
        };
        let closing = matches!(request, Request::Close { .. });
        let kept = {
            let sources = self.line_sources.lock();
            match sources.held.get(&(machine.clone(), source.clone())) {
                Some((_, Held::Kept { cache, key, closed })) => Some((cache.clone(), key.clone(), closed.subscribe())),
                _ => None,
            }
        };
        if let Some((cache, key, mut closed)) = kept {
            if closing {
                self.line_sources.lock().held.remove(&(machine.clone(), source.clone()));
                return Ok(LinesReply { machine: machine.name, result: Answer::Closed });
            }
            if matches!(request, Request::Changed { .. }) {
                let _ = closed.changed().await;
                return Err(Error::Other("the kept line source closed".into()));
            }
            return self.kept_lines(cache, key, machine, request).await;
        }
        let Some(destination) = self.line_sources.lock().destination(&machine, source) else {
            if closing {
                return Ok(LinesReply { machine: machine.name, result: Answer::Closed });
            }
            return Err(Error::Other("this World does not own the line source".into()));
        };
        let id = source.clone();
        if let Request::Read { source, start, count } = request {
            return self.read_lines(machine, source, start, count).await;
        }
        let answer = self.call(Call::Lines { machine: Some(destination), request }).await;
        if closing {
            self.line_sources.lock().held.remove(&(machine, id));
        }
        match answer?.0 {
            Reply::Lines(reply) => Ok(reply),
            _ => Err(Error::Unexpected("line reply".into())),
        }
    }
}

impl Sources {
    pub(crate) fn destination(&self, machine: &Written, source: &str) -> Option<Written> {
        self.held.get(&(machine.clone(), source.into())).map(|(at, _)| at.clone())
    }

    pub(crate) fn remove(&mut self, machine: &Written, source: &str) {
        self.held.remove(&(machine.clone(), source.to_string()));
    }
    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }
    pub(crate) fn keep(
        &mut self,
        generation: u64,
        machine: Written,
        source: String,
        cache: std::sync::Arc<crate::cache::Cache>,
        key: String,
    ) -> Result<(), Error> {
        if self.generation != generation {
            return Err(Error::Other("the page owning this line source closed while it opened".into()));
        }
        let (closed, _) = tokio::sync::watch::channel(());
        self.held.insert((machine.clone(), source), (machine, Held::Kept { cache, key, closed }));
        Ok(())
    }
}
