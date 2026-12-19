//! Keep limits on actual background turns, not on input notifications.
//! Reserve before the host request and settle only observed token deltas.

use super::{Library, Node};
use fastctx_net::memories;
use fastctx_types::{
    memories::{STATUS, Stage, Status, problems},
    session::TurnTokens,
};
use jiff::{SignedDuration, Timestamp};
use std::{sync::Arc, time::Duration};

pub(super) struct Report {
    version: Option<u64>,
    attempted: bool,
    pub status: Status,
}

impl Report {
    pub async fn open(library: &Library) -> Result<Self, String> {
        let (version, status) = memories::status(&library.link, &library.account().account).await?;
        let mut report = Self { version, status, attempted: false };
        report.renew();
        if report.status.settings != library.revision {
            report.status.retry = None;
            report.status.problem = None;
            report.status.failed_turns = 0;
        }
        Ok(report)
    }

    fn renew(&mut self) {
        let today = Timestamp::now().strftime("%Y-%m-%d").to_string();
        if self.status.day != today {
            self.status.day = today;
            self.status.runs = 0;
            self.status.requests = 0;
            self.status.joined = 0;
            self.status.input = 0;
            self.status.cached = 0;
            self.status.output = 0;
            self.status.unreported = 0;
            self.status.retry = None;
        }
    }

    pub async fn save(&mut self, library: &Library, stage: Stage) -> Result<(), String> {
        if !matches!(stage, Stage::Running) {
            self.status.active = None;
        }
        self.status.at = Some(Timestamp::now());
        self.status.stage = stage;
        self.status.settings = library.revision;
        self.status.requested = library.settings.requested;
        self.version =
            Some(memories::write(&library.link, &library.account().account, STATUS, self.version, &self.status).await?);
        Ok(())
    }

    /// The hub checks the same assignment and the last receipt together.
    /// Losing either reply only repeats this handshake, never a model turn.
    pub async fn finish_import(&mut self, library: &Library) -> Result<(), String> {
        self.status.import_complete = true;
        self.status.waiting_source = false;
        self.status.problem = None;
        self.status.retry = None;
        self.save(library, Stage::Ready).await?;
        let mut change = serde_json::to_value(&library.settings).map_err(|e| e.to_string())?;
        change["finish_import"] = serde_json::Value::Bool(true);
        memories::write(
            &library.link,
            &library.account().account,
            fastctx_types::memories::SETTINGS,
            Some(library.revision),
            &change,
        )
        .await?;
        Ok(())
    }

    pub fn limited(&mut self, library: &Library) -> Option<Duration> {
        self.renew();
        let now = Timestamp::now();
        if self.status.runs < library.settings.daily {
            return None;
        }
        let left = 86400 - now.as_second().rem_euclid(86400);
        self.status.retry = Some(now + SignedDuration::from_secs(left));
        Some(Duration::from_secs(left as u64))
    }

    /// A persistent model failure must not consume the entire allowance.
    /// Transport errors before a model turn do not count against this limit.
    pub async fn failed(&mut self, library: &Library, error: &str) -> Result<(), String> {
        if self.attempted {
            self.status.failed_turns = self.status.failed_turns.saturating_add(1);
        }
        let reason = match error {
            "the archivist left a wake unacknowledged" => problems::UNCONFIRMED,
            "the selected Codex login is not installed" | "the Codex login is not available" | problems::LOGIN => {
                problems::LOGIN
            }
            "the requested model or effort is unavailable" | problems::MODEL => problems::MODEL,
            problems::LIMIT => problems::LIMIT,
            e if e.starts_with("this collection is full") => problems::FULL,
            _ => problems::UNFINISHED,
        };
        self.status.problem = Some(reason.into());
        self.status.retry = (self.status.failed_turns < problems::MAX_FAILED_TURNS)
            .then(|| Timestamp::now() + SignedDuration::from_secs(300));
        self.save(library, Stage::Failed).await
    }

    pub fn completed(&mut self) {
        self.attempted = false;
        self.status.failed_turns = 0;
        self.status.completed = Some(Timestamp::now());
    }

    pub async fn reserve(&mut self, library: &Library) -> Result<(), String> {
        self.status.runs += 1;
        self.status.retry = None;
        self.status.problem = None;
        self.status.unreported += 1;
        self.save(library, Stage::Running).await?;
        self.attempted = true;
        Ok(())
    }

    pub async fn settle(
        &mut self,
        node: &Arc<Node>,
        library: &Library,
        answer: fastctx_hosts::codex::background::Answer,
    ) -> Result<(), String> {
        let mut measured = false;
        self.status.model = Some(answer.model.clone());
        for charge in &answer.charges {
            self.status.requests = self.status.requests.saturating_add(1);
            if let Some(TurnTokens::Codex { input_tokens, output_tokens, cached_input_tokens, .. }) =
                charge.tokens.as_ref()
            {
                measured = true;
                self.status.input = self.status.input.saturating_add(*input_tokens);
                self.status.cached = self.status.cached.saturating_add(*cached_input_tokens);
                self.status.output = self.status.output.saturating_add(*output_tokens);
            }
        }
        if measured {
            self.status.unreported = self.status.unreported.saturating_sub(1)
        }
        let (writing, who, dir) = (node.clone(), library.account().clone(), library.settings.runner.dir.clone());
        fastctx_platform::task::blocking(move || {
            crate::usage::organizer(&writing, &who, &dir, &answer).map_err(|_| "Could not save memory usage.")?;
            Ok(())
        })
        .await
    }
}
