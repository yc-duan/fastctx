//! Conversation Markdown. The first input of a turn can arrive several
//! pages late. Keep offsets for display order and release each page's bodies
//! as soon as they have been projected.

mod document;

use self::document::{Document, Projection};
use crate::{Error, World, export_file};
use fastctx_platform::task::blocking;
use fastctx_types::ResidentId;
use fastctx_types::access::Written;
use fastctx_types::session::{Happened, SessionEvent, Speaker, ToolStatus, What};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::io::{self, BufWriter, Cursor, Write};
use std::path::Path;
use tempfile::SpooledTempFile;

const INLINE: usize = 4 << 20;

/// A complete, ordered reading. Large bodies live in a private temporary
/// file until the reader is written or dropped.
pub struct Prepared {
    resident: ResidentId,
    document: Document<SpooledTempFile>,
}

impl Prepared {
    /// No output is emitted before the final segment is verified.
    pub fn write_to(self, output: impl Write) -> io::Result<()> {
        self.document.write_to(&self.resident, output)
    }
}

/// Read the conversation for a stream such as standard output.
pub async fn prepare(world: &World, resident: ResidentId, machine: Option<Written>) -> Result<Prepared, Error> {
    project(world, resident, machine, tempfile::spooled_tempfile(INLINE)).await
}

async fn project(
    world: &World,
    resident: ResidentId,
    machine: Option<Written>,
    spool: SpooledTempFile,
) -> Result<Prepared, Error> {
    let mut watch = world
        .watch_held(
            resident.clone(),
            machine,
            fastctx_types::session::held::Held { text_only: true, ..Default::default() },
        )
        .await?;
    let start = (Order::new(&resident), Projection::new(BufWriter::new(spool)));
    let (_, projection) = super::ordered::fold(&mut watch, start, |(mut order, mut projection), events| {
        blocking(move || {
            order.add(&events, &mut projection)?;
            Ok((order, projection))
        })
    })
    .await?;
    let document = blocking(move || projection.finish()).await?;
    Ok(Prepared { resident, document })
}

/// Write a new Markdown file on the selected volume. A cancelled read, a
/// changed history or a full disk cannot leave a partially written target.
pub async fn save(world: &World, resident: ResidentId, machine: Option<Written>, path: &Path) -> Result<(), Error> {
    let directory = export_file::directory(path)?.to_path_buf();
    let spool = tempfile::spooled_tempfile_in(INLINE, &directory);
    let ready = project(world, resident, machine, spool).await?;
    let destination = path.to_path_buf();
    blocking(move || {
        let mut file = tempfile::Builder::new().prefix("export-").suffix(".md").tempfile_in(directory)?;
        ready.write_to(&mut file)?;
        file.as_file().sync_all()?;
        export_file::publish(file, &destination)
    })
    .await?;
    Ok(())
}

/// Only a clipboard request needs the entire rendered document in memory.
pub async fn read(world: &World, resident: ResidentId, machine: Option<Written>) -> Result<String, Error> {
    let prepared = prepare(world, resident, machine).await?;
    blocking(move || prepared.document.text(&prepared.resident)).await.map_err(Error::Io)
}

/// Render an already available history in the same order.
pub fn markdown(resident: &ResidentId, events: &[SessionEvent]) -> String {
    let mut projection = Projection::new(BufWriter::new(Cursor::new(Vec::new())));
    Order::new(resident).add(events, &mut projection).expect("writing Markdown to memory");
    projection.finish().and_then(|doc| doc.text(resident)).expect("reading Markdown from memory")
}

struct Order {
    agent: &'static str,
    answers: super::Answers,
    first: HashMap<String, usize>,
    heard: HashSet<String>,
    at: usize,
}

impl Order {
    fn new(resident: &ResidentId) -> Self {
        let agent = match resident.as_str().split('-').next() {
            Some("claude") => "Claude",
            Some("codex") => "Codex",
            Some("antigravity") => "Antigravity",
            _ => "Agent",
        };
        Self { agent, answers: super::Answers::default(), first: HashMap::new(), heard: HashSet::new(), at: 0 }
    }

    fn add(&mut self, events: &[SessionEvent], into: &mut Projection<impl Write>) -> io::Result<()> {
        for event in events {
            let mut order = self.at * 2 + 1;
            self.at += 1;
            let (speaker, text, tool) = match &event.happened {
                Happened::Heard { turn, from, text, .. } => {
                    // The first user input may be recorded after the opening
                    // steps, even on the next page. A later steer stays put.
                    if let Some(turn) = turn
                        && self.heard.insert(turn.clone())
                        && matches!(from, Some(Speaker::User { .. }))
                        && let Some(start) = self.first.get(turn)
                    {
                        order = start - 1;
                    }
                    let who = match from {
                        None | Some(Speaker::User { .. }) => Cow::Borrowed("You"),
                        Some(Speaker::World) => Cow::Borrowed("The World"),
                        Some(Speaker::Page { page }) => Cow::Owned(page.to_string()),
                        Some(Speaker::Resident { address }) => {
                            Cow::Owned(format!("{} ({})", address.resident, address.machine))
                        }
                    };
                    (who, Cow::Borrowed(text.as_str()), false)
                }
                Happened::Changed { change: fastctx_types::session::SessionChange::Metadata { metadata }, .. } => {
                    let Some(sound) = fastctx_types::session::generated::Sound::read(metadata) else { continue };
                    (Cow::Borrowed("Sound"), Cow::Owned(sound.description()), false)
                }
                Happened::Finished { turn, item } => {
                    self.first.entry(turn.clone()).or_insert(order);
                    match &item.what {
                        What::Message { text } if !text.trim().is_empty() && self.answers.message(turn, text) => {
                            (Cow::Borrowed(self.agent), Cow::Borrowed(text.as_str()), false)
                        }
                        What::Plan { text } => {
                            (Cow::Borrowed(self.agent), Cow::Owned(format!("**Plan**\n\n{text}")), false)
                        }
                        What::Tool(tool) => {
                            self.answers.tool(turn);
                            let failed = matches!(tool.status, ToolStatus::Failed | ToolStatus::Declined);
                            let detail = crate::shown::tool_detail(tool);
                            let line = format!("- {} {detail}{}", tool.name, if failed { " (failed)" } else { "" });
                            (Cow::Borrowed(self.agent), Cow::Owned(line), true)
                        }
                        _ => continue,
                    }
                }
                Happened::TurnEnded { turn, end } => {
                    let Some(text) = self.answers.end(turn, end) else { continue };
                    self.first.entry(turn.clone()).or_insert(order);
                    (Cow::Borrowed(self.agent), Cow::Borrowed(text), false)
                }
                _ => continue,
            };
            into.add(order, speaker, &text, tool)?;
        }
        Ok(())
    }
}
