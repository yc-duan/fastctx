//! Recent archive activity for the signed-in owner.
use fastctx_types::memories::{Overview, PERSONAL, Stage, WorkSource};
use serde_json::json;

pub(super) fn show(view: &Overview, key: &str, all: bool, changes: bool) -> anyhow::Result<()> {
    let visible = |source: &WorkSource| match &source.project {
        None => all || key == PERSONAL,
        Some(id) => (all || id.as_str() == key) && view.projects.iter().any(|p| p.id == *id),
    };
    let status = view.status.as_ref();
    let current = status
        .filter(|s| Some(s.settings) == view.version && s.stage == Stage::Running)
        .filter(|_| view.settings.as_ref().is_some_and(|s| s.on && s.import.is_none()))
        .and_then(|s| s.active.as_ref())
        .filter(|source| visible(source));
    let recent:Vec<_>=status.into_iter().flat_map(|s|s.recent.iter())
        .filter(|row|visible(&row.source))
        .filter(|row|!changes || row.added>0 || row.updated>0 || row.removed>0)
        .map(|row|{
            let project=row.source.project.as_ref().and_then(|id|view.projects.iter().find(|p|p.id==*id));
            let scope=if project.is_some(){'t'}else{'p'};
            let topics:Vec<_>=row.topics.iter().map(|id|format!("#{scope}{id}")).collect();
            json!({"at":row.at,"project":project,"source":row.source.kind,"added":row.added,"updated":row.updated,"removed":row.removed,"topics":topics})
        }).collect();
    println!("{}", serde_json::to_string_pretty(&json!({"active":current,"recent":recent}))?);
    Ok(())
}
