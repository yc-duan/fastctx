//! A job chooses its prompt, output schema, permitted tools and ledger
//! purpose on the execution machine. Only task data crosses the link.
use fastctx_types::background::Job;
use serde_json::{Value, json};
use std::borrow::Cow;

pub(super) fn instructions(job: Job) -> Result<Cow<'static, str>, String> {
    Ok(match job {
        Job::Organize { project, migrating } => crate::memories::instructions(project, migrating).into(),
        Job::Headings => include_str!("../memories/headings.txt").into(),
        Job::Dream => include_str!("../memories/dream/instructions.txt").into(),
        Job::Summary { illustrate } => super::summarize::instructions(illustrate).into(),
        Job::Drawing => include_str!("illustrate.txt").into(),
        Job::Review { cause } => {
            crate::goals::review::instructions(cause).ok_or("a paused goal needs no review")?.into()
        }
    })
}

pub(super) fn schema(job: Job) -> Option<Value> {
    Some(match job {
        Job::Organize { .. } | Job::Dream => return None,
        Job::Headings => crate::memories::heading_schema(),
        Job::Summary { illustrate } => super::summarize::schema(illustrate),
        Job::Drawing => json!({"type":"object","additionalProperties":false,"required":["drawing"],
            "properties":{"drawing":{"type":"string"}}}),
        Job::Review { .. } => crate::goals::review::schema(),
    })
}
