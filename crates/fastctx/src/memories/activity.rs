//! A signed-in reader sees current citations and the same limited
//! journal as the app. Resolve a topic against its own collection version.

use fastctx_client::memories::Pages;
use fastctx_types::memories::{Collection, Overview, PERSONAL, Selection, Stage, WorkSource};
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

pub(super) async fn source(pages: &Pages<'_>, collection: &Collection, query: &str, number: u32) -> anyhow::Result<()> {
    let selected = Selection::parse(query);
    anyhow::ensure!(
        matches!(selected, Selection::Topic { .. }),
        "name one topic, e.g. fastctx memory search '#p42' --source 1"
    );
    let heading = collection
        .entries
        .iter()
        .find(|entry| selected.visible(collection.project.is_none(), entry) && entry.current(jiff::Timestamp::now()))
        .ok_or_else(|| anyhow::anyhow!("no current topic with this id in the selected archive"))?;
    let topic = pages.item(heading).await.map_err(anyhow::Error::msg)?;
    let citation = topic
        .evidence
        .get(number as usize - 1)
        .ok_or_else(|| anyhow::anyhow!("topic {} has no citation {number}", topic.id))?;
    let source =
        json!({"id":topic.id,"title":topic.title,"number":number,"source":citation.source(),"citation":citation});
    println!("{}", serde_json::to_string_pretty(&source)?);
    Ok(())
}
