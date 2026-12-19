//! Keep the host available while source receipts and edits advance separately.
use super::{Archive, Directory, Runner, enabled};
use fastctx_types::memories::Stage;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

impl Runner<'_> {
    pub(super) async fn dispatch(
        &mut self,
        archive: &mut Archive,
        directory: &mut Directory,
        name: &str,
        input: Value,
        broadcast: &mut Instant,
    ) -> Result<Result<String, String>, String> {
        let library = self.library;
        if !enabled(self.node, library, self.selected.as_deref().unwrap_or_default())
            || !archive.valid(self.node, library)
        {
            return Err("the assignment or the source changed".into());
        }
        let migrating = library.settings.import.is_some();
        if name == "complete_migration" {
            if !migrating || input.as_object().is_none_or(|m| !m.is_empty()) {
                return Ok(Err("use complete_migration({}) during migration only".into()));
            }
            self.report.accepted(library).await?;
            return Ok(Ok(json!({"complete":true}).to_string()));
        }
        if name == "select_archive" {
            let key = input["key"].as_str().unwrap_or("");
            let result = archive.select(library, key, directory).await;
            if result.is_ok() {
                self.report.status.active = Some(fastctx_types::memories::WorkSource {
                    project: archive.project.as_ref().map(|p| p.id.clone()),
                    kind: fastctx_types::memories::SourceKind::Note,
                    direct: false,
                });
                self.report.save(library, Stage::Running).await?;
            }
            return Ok(result);
        }
        let result = match (name, input["kind"].as_str()) {
            ("browse", Some("originals")) if migrating => {
                Ok(self.imports.directory(self.feed, input["start"].as_u64().unwrap_or(0) as usize, 24_000).to_string())
            }
            ("browse", Some("original")) if migrating => crate::memories::import::Import::original(self, &input).await,
            ("browse", _) => archive.browse(self.node, library, self.feed, input).await,
            _ => archive.call(self.node, library, name, input).await,
        };
        if archive.publication_error {
            return Err("the memory update could not be confirmed".into());
        }
        if !enabled(self.node, library, self.selected.as_deref().unwrap_or_default())
            || !archive.valid(self.node, library)
        {
            return Err("the assignment or the source changed".into());
        }
        let mut save = false;
        if let Some(activity) = archive.activity.take() {
            self.report.activity(activity);
            directory.committed(archive.stamps());
            save = true;
        }
        if result.is_ok()
            && let Some(work) = &mut self.report.status.work
            && matches!(name, "revise" | "remove" | "write" | "edit" | "batch")
        {
            work.revisions = work.revisions.saturating_add(1);
        }
        while let Some(i) = archive.received.iter().position(|r| r.done) {
            let wake = archive.extract(i);
            self.feed.mail.retry(wake.key());
            self.report.status.failures = 0;
            save = true;
        }
        if save || broadcast.elapsed() > Duration::from_secs(4) {
            self.report.save(library, Stage::Running).await?;
            *broadcast = Instant::now();
        }
        Ok(result)
    }
}
