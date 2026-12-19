//! Bounded source reads for the local content timeline and for consumers
//! without a current asset timeline. Reuse the host projectors and merge
//! order used by the asset producer. Only event identities and a page need
//! to survive the merge.

use super::identity::{Identity, Numbering};
use super::spill::{Ahead, Spill};
use super::world::World;
use crate::{Node, talk};
use fastctx_types::{ResidentId, ipc::Failure, layout::ConversationDir, session::SessionEvent};
use std::sync::Arc;

const PAGE: u64 = 4 * 1024 * 1024;

pub(crate) struct History {
    spill: Spill,
    numbers: Numbering,
    pub(crate) ids: Vec<Identity>,
    offset: usize,
    pub(crate) unread: bool,
    pub(crate) unsettled: bool,
    pub(crate) unavailable: Vec<String>,
}

fn error(e: impl std::fmt::Display) -> Failure {
    Failure::new(e.to_string())
}

impl History {
    fn begin(mut spill: Spill) -> Result<Self, Failure> {
        spill.begin().map_err(error)?;
        Ok(Self {
            spill,
            numbers: Numbering::default(),
            ids: Vec::new(),
            offset: 0,
            unread: false,
            unsettled: false,
            unavailable: Vec::new(),
        })
    }

    fn push(&mut self, event: SessionEvent) -> Result<(), Failure> {
        let encoded = serde_json::to_vec(&event).map_err(error)?;
        let identity = self.numbers.next(&event, &encoded);
        self.ids.push(identity);
        self.spill.push_final(identity, event.at, encoded, None, None).map_err(error)
    }

    fn merged(
        &mut self,
        directory: &ConversationDir,
        agent: &str,
        world: &World,
        mut spill: Spill,
        keys: talk::merging::HostKeys,
        mut names: talk::merging::Names,
    ) -> Result<(), Failure> {
        let mut ahead = Ahead::default();
        talk::assemble_each(
            Some(directory),
            agent,
            talk::Recorded::Kept(world),
            keys,
            &mut names,
            &mut |index| ahead.take(index, &mut |from, alone| spill.hosted_from(from, alone)).map_err(error),
            &mut |event| self.push(event),
        )
    }

    fn ready(mut self) -> Result<Self, Failure> {
        self.numbers = Numbering::default();
        self.spill.flush().map_err(error)?;
        Ok(self)
    }

    pub(crate) fn next_encoded(&mut self) -> Result<Vec<super::spill::Final>, Failure> {
        if self.offset == self.ids.len() {
            return Ok(Vec::new());
        }
        let page = self.spill.finals(self.offset, 256, PAGE).map_err(error)?;
        if page.is_empty() {
            return Err(Failure::new("the history's work store ended before its last event"));
        }
        self.offset += page.len();
        Ok(page)
    }

    pub(crate) fn each(mut self, mut take: impl FnMut(SessionEvent)) -> Result<(), Failure> {
        loop {
            let page = self.next_encoded()?;
            if page.is_empty() {
                break;
            }
            for item in page {
                take(serde_json::from_slice(&item.record).map_err(error)?);
            }
        }
        Ok(())
    }

    pub(crate) async fn page(mut self) -> Result<(Self, Vec<SessionEvent>), Failure> {
        fastctx_platform::task::blocking(move || {
            let events = self
                .next_encoded()?
                .into_iter()
                .map(|item| serde_json::from_slice(&item.record).map_err(error))
                .collect::<Result<Vec<_>, _>>()?;
            Ok((self, events))
        })
        .await
    }
}

pub(crate) async fn read(node: &Arc<Node>, resident: &ResidentId) -> Result<History, Failure> {
    let (about, _) = node.residents.about(resident).ok_or_else(|| crate::forget::gone(node, resident))?;
    if !about.world_managed() {
        return Err(Failure::refused(crate::speech::OWN_SESSION));
    }
    let directory = node.world.conversation(resident);
    let root = node.world.assets().join(crate::assets::SPILL);
    let store = || Spill::new(root.clone(), resident.as_str());
    let output = store();
    let agent = about.host.agent.as_str();
    if agent == "claude"
        && let Some(read) = talk::history_kept(node, resident, store(), store(), None).await?
    {
        return fastctx_platform::task::blocking(move || {
            let mut history = History::begin(output)?;
            let placed = read.hosted.placed;
            history.unread = read.hosted.unread;
            history.unsettled = read.hosted.unsettled;
            history.unavailable = read.hosted.unavailable;
            let mut world = read.world.lock();
            world.view(None).map_err(error)?;
            history.merged(&directory, "claude", &world, placed.spill, placed.keys, placed.names)?;
            history.ready()
        })
        .await;
    }
    if let Some(mut world) = talk::recorded_kept(node, resident, store()).await? {
        return fastctx_platform::task::blocking(move || {
            let mut history = History::begin(output)?;
            world.view_as_recorded().map_err(error)?;
            world
                .each_event(&mut |mut event| {
                    crate::run_facts::attach(&directory, &mut event).map_err(|e| e.to_string())?;
                    history.push(event).map_err(|e| e.message)
                })
                .map_err(error)?;
            history.ready()
        })
        .await;
    }
    if agent == "codex"
        && let Some(thread) = about.session.as_ref()
        && crate::logins::workbench::reads_host(node, &about)
    {
        let _watch = node.watchers.watch_quietly(resident);
        crate::homes::available(node, &about)?;
        let codex = node.codex.of(node, &about)?;
        codex.flush_events(thread).await.map_err(error)?;
        let (source, work) = (directory.clone(), store());
        let (mut world, names, sent) = fastctx_platform::task::blocking(move || {
            crate::session_record::prepare(&source).map_err(crate::record_migration::failure)?;
            let mut world = World::read(work, &source, 0, &[]).map_err(error)?;
            world.view(None).map_err(error)?;
            let (names, sent) = world.name().map_err(error)?;
            Ok::<_, Failure>((world, names, sent))
        })
        .await?;
        let mut reading = crate::codex::follow::Reading::kept(node, resident, sent, names, store()).without_upload();
        let owner = fastctx_types::Address { machine: node.machine(), resident: resident.clone() };
        if codex.visit(thread, &owner, &mut reading).await.map_err(error)? {
            return fastctx_platform::task::blocking(move || {
                let mut history = History::begin(output)?;
                let (spill, kept) = reading.finish();
                world.view_beside(None, &|turn| kept.turns.contains(turn)).map_err(error)?;
                history.merged(&directory, "codex", &world, spill, kept.keys, kept.names)?;
                history.ready()
            })
            .await;
        }
    }
    // Earlier Codex threads can only be read with includeTurns.
    let read = talk::history_quietly(node, resident).await?;
    fastctx_platform::task::blocking(move || {
        let mut history = History::begin(output)?;
        history.unread = read.unread;
        history.unsettled = read.unsettled;
        history.unavailable = read.unavailable;
        for event in read.history {
            history.push(event)?;
        }
        history.ready()
    })
    .await
}
