//! Host-specific selection and operations. The policy core has no host names.

use super::ReleaseReason;
use crate::Node;
use fastctx_types::{ipc::Failure, residents::About};
use std::sync::Arc;

pub(crate) enum Adapter {
    Claude,
    Codex,
    Antigravity,
}

pub(crate) enum Candidate {
    Worker(fastctx_hosts::claude::lifecycle::IdleWorker),
    Subscription,
    /// An Antigravity conversation's own process, idle.
    Process,
}

impl Adapter {
    pub(crate) fn for_conversation(about: &About) -> Option<Self> {
        match about.host.agent.as_str() {
            "claude" => Some(Self::Claude),
            "codex" => Some(Self::Codex),
            crate::antigravity::HOST => Some(Self::Antigravity),
            _ => None,
        }
    }

    pub(crate) async fn wake(
        &self,
        node: &Arc<Node>,
        about: &About,
        prompt: Option<(fastctx_types::NoticeId, String)>,
    ) -> Result<Option<String>, super::wake::WakeFailure> {
        let session = about.session.as_deref().ok_or_else(|| Failure::new("the host session is unknown"))?;
        match self {
            Self::Claude => {
                // Claude's wake reaches its session's files throughout, where
                // that may block.
                let (node, about, session) = (node.clone(), about.clone(), session.to_string());
                crate::blocking::on(async move {
                    match prompt {
                        Some((id, text)) => {
                            crate::claude::wake(&node, &about.id, about.home.as_deref(), &session, text, id).await?;
                        }
                        None => crate::claude::resume::connect(&node, &about.id).await?,
                    }
                    Ok(None)
                })
                .await
            }
            Self::Codex => {
                // Finding its host may read its host mode from its disk.
                let (finding, host) = (node.clone(), about.clone());
                let codex = fastctx_platform::task::blocking(move || finding.codex.of(&finding, &host)).await?;
                crate::codex::ensure_adopted(node, about, &codex, session).await?;
                codex.prepare(session).await.map_err(|error| Failure::new(error).into())
            }
            Self::Antigravity => {
                crate::antigravity::wake(node, about).await?;
                Ok(None)
            }
        }
    }

    pub(crate) fn delayed(&self) -> bool {
        matches!(self, Self::Claude)
    }

    pub(super) async fn idle_elapsed(&self, node: &Node, about: &About) -> bool {
        !matches!(self, Self::Codex) || super::recent::elapsed(node, about).await
    }

    pub(crate) async fn candidate(&self, node: &Arc<Node>, about: &About) -> Result<Option<Candidate>, Failure> {
        match self {
            Self::Claude => {
                crate::claude::lifecycle::idle(node, about).await.map(|worker| worker.map(Candidate::Worker))
            }
            Self::Codex => {
                let host = node.codex.of(node, about)?;
                Ok(about.session.as_ref().filter(|thread| host.releasable(thread)).map(|_| Candidate::Subscription))
            }
            // Its process is kept while its model works, and for as long
            // after it last acted as a Claude worker is (`retention`).
            Self::Antigravity => Ok(node
                .antigravity
                .live(&about.id)
                .filter(|conversation| conversation.running_turn().is_none())
                .filter(|_| node.residents.now(&about.id).is_some_and(|now| super::retention::rested(now.since, None)))
                .map(|_| Candidate::Process)),
        }
    }

    pub(crate) async fn release(
        &self,
        node: &Arc<Node>,
        about: &About,
        reason: ReleaseReason,
        candidate: Option<&Candidate>,
    ) -> Result<bool, Failure> {
        let Some(session) = &about.session else { return Ok(true) };
        match self {
            Self::Claude => {
                if let Some(Candidate::Worker(worker)) = candidate {
                    return crate::claude::lifecycle::collect(node, about, worker).await;
                }
                match reason {
                    ReleaseReason::Delete => {
                        crate::claude::management::retire(node, about.home.as_deref(), session).await?
                    }
                    _ => {
                        crate::claude::management::stop(
                            node,
                            about.home.as_deref(),
                            &about.id,
                            session,
                            matches!(reason, ReleaseReason::Sleep),
                        )
                        .await?
                    }
                }
                Ok(true)
            }
            // What Antigravity keeps of the session stays with it: an
            // archived or deleted conversation lets go of its process alone.
            Self::Antigravity => {
                crate::antigravity::release(node, &about.id);
                Ok(true)
            }
            Self::Codex => {
                // Not reached, nothing of the thread was touched.
                let host = node.codex.of(node, about).map_err(|failure| Failure { not_run: true, ..failure })?;
                match reason {
                    ReleaseReason::Archive => host.archive(session).await.map(|()| true).map_err(Failure::new),
                    // Said not to have run only where Codex surely did not
                    // delete it (`Failure::not_run`).
                    ReleaseReason::Delete => host.delete(session).await.map_err(|unconfirmed| {
                        if unconfirmed.perhaps {
                            Failure::new(unconfirmed.message)
                        } else {
                            Failure::not_run(unconfirmed.message)
                        }
                    }),
                    _ => host.sleep(session).await.map_err(Failure::new),
                }
            }
        }
    }
}
