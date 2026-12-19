//! Activity follows durable edits and source checkpoints. Usage comes
//! from the host and never determines how long a task may run.

use super::{Library, Node};
use fastctx_net::memories;
use fastctx_types::{
    memories::{Stage, Status, problems},
    session::TurnTokens,
};
use jiff::{SignedDuration, Timestamp};
use std::sync::Arc;

pub(super) struct Report {
    child: Option<tokio::sync::mpsc::Sender<fastctx_types::memories::Activity>>,
    version: Option<u64>,
    attempted: bool,
    pub status: Status,
}

impl Report {
    pub async fn open(library: &Library) -> Result<Self, String> {
        let key = library.settings.status_key(&library.device());
        let (version, status) = memories::read::<Status>(&library.link, &library.account().account, &key).await?;
        let status = status.unwrap_or_default();
        let mut report = Self { version, status, attempted: false, child: None };
        report.status.active_agents.clear();
        report.renew();
        if report.status.settings != library.revision {
            report.status.plain = false;
            report.status.retry = None;
            report.status.problem = None;
            report.status.failures = 0;
        }
        Ok(report)
    }

    pub fn child(tx: tokio::sync::mpsc::Sender<fastctx_types::memories::Activity>) -> Self {
        Self { version: None, attempted: false, status: Status::default(), child: Some(tx) }
    }

    pub fn include(&mut self, other: &Self) {
        self.renew();
        let incoming = &other.status;
        if self.status.day == incoming.day {
            self.status.requests = self.status.requests.saturating_add(incoming.requests);
            self.status.input = self.status.input.saturating_add(incoming.input);
            self.status.cached = self.status.cached.saturating_add(incoming.cached);
            self.status.output = self.status.output.saturating_add(incoming.output);
        }
        if incoming.model.is_some() {
            self.status.model = incoming.model.clone();
        }
    }

    fn renew(&mut self) {
        let today = Timestamp::now().strftime("%Y-%m-%d").to_string();
        if self.status.day != today {
            self.status.day = today;
            self.status.requests = 0;
            self.status.input = 0;
            self.status.cached = 0;
            self.status.output = 0;
        }
    }

    pub async fn save(&mut self, library: &Library, stage: Stage) -> Result<(), String> {
        if let Some(tx) = &self.child {
            for activity in self.status.recent.drain(..) {
                tx.send(activity).await.map_err(|_| "the organizer dispatcher closed")?;
            }
            return Ok(());
        }
        if !matches!(stage, Stage::Running) {
            self.status.active = None;
            self.status.work = None;
        }
        self.status.can_message = true;
        self.status.can_suggest = library.settings.import.is_none();
        self.status.at = Some(Timestamp::now());
        self.status.stage = stage;
        self.status.settings = library.revision;
        self.status.requested = library.settings.requested;
        self.version = Some(
            memories::write(
                &library.link,
                &library.account().account,
                &library.settings.status_key(&library.device()),
                self.version,
                &self.status,
            )
            .await?,
        );
        Ok(())
    }

    /// Persist the organizer's decision before asking the hub to switch.
    /// A disconnect between the writes resumes the handshake, not the model.
    pub async fn accepted(&mut self, library: &Library) -> Result<(), String> {
        self.status.import_complete = true;
        self.status.awaiting_completion = false;
        self.status.completed = Some(Timestamp::now());
        self.status.failures = 0;
        self.save(library, Stage::Ready).await
    }

    pub async fn finish_import(&mut self, library: &Library) -> Result<(), String> {
        self.status.import_complete = true;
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

    /// Back off real faults, independently of work volume.
    pub async fn failed(&mut self, library: &Library, error: &str) -> Result<(), String> {
        if self.attempted {
            self.status.failures = self.status.failures.saturating_add(1);
        }
        let reason = match error {
            "the selected Codex login is not installed" | "the Codex login is not available" | problems::LOGIN => {
                problems::LOGIN
            }
            "the requested model or effort is unavailable" | problems::MODEL => problems::MODEL,
            problems::LIMIT => problems::LIMIT,
            e if e.starts_with("this collection is full") => problems::FULL,
            _ => problems::UNFINISHED,
        };
        self.status.problem = Some(reason.into());
        self.status.retry =
            (self.status.failures < problems::MAX_FAILURES).then(|| Timestamp::now() + SignedDuration::from_secs(300));
        self.save(library, Stage::Failed).await
    }

    pub fn completed(&mut self) {
        self.attempted = false;
        self.status.failures = 0;
        self.status.completed = Some(Timestamp::now());
    }

    pub async fn working(&mut self, library: &Library) -> Result<(), String> {
        self.status.retry = None;
        self.status.problem = None;
        self.status.awaiting_completion = false;
        self.status.work = Some(Default::default());
        self.save(library, Stage::Running).await?;
        self.attempted = true;
        Ok(())
    }

    pub fn activity(&mut self, activity: fastctx_types::memories::Activity) {
        self.status.changed = activity.added + activity.updated + activity.removed;
        self.status.recent.insert(0, activity);
        self.status.recent.truncate(fastctx_types::memories::Activity::KEPT);
        self.status.failures = 0;
    }

    pub async fn settle(
        &mut self,
        node: &Arc<Node>,
        library: &Library,
        runner: &fastctx_types::memories::Runner,
        answer: fastctx_hosts::codex::background::Answer,
    ) -> Result<(), String> {
        self.renew();
        self.status.model = Some(answer.model.clone());
        for charge in &answer.charges {
            self.status.requests = self.status.requests.saturating_add(1);
            if let Some(TurnTokens::Codex { input_tokens, output_tokens, cached_input_tokens, .. }) =
                charge.tokens.as_ref()
            {
                self.status.input = self.status.input.saturating_add(*input_tokens);
                self.status.cached = self.status.cached.saturating_add(*cached_input_tokens);
                self.status.output = self.status.output.saturating_add(*output_tokens);
            }
        }
        let (writing, who, runner) = (node.clone(), library.account().clone(), runner.clone());
        fastctx_platform::task::blocking(move || {
            crate::usage::background(&writing, &who, &runner, &answer, "organize_memories")
                .map_err(|_| "Could not save memory usage.")?;
            Ok(())
        })
        .await
    }
}
