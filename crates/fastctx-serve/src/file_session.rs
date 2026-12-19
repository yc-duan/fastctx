//! File-only 0.x registrations keep their original scope across an upgrade.
//! A new connection through apply is the point where a user can opt into run.

use fastctx_hands::legacy_files;
use fastctx_types::layout::WorldDir;
use serde_json::{Value, json};

pub async fn serve_files(world: WorldDir, writes_off: bool) -> anyhow::Result<()> {
    let mut tools = vec![
        tool(
            "inspect_local_file",
            "Read an absolute file_path or ordered text ranges in files. Lines start at 1. limit defaults each range. Use view=hex for byte rows. A Partial status names what remains; character resumes a long line.",
            &[],
            json!({"file_path":s(), "files":{"type":"array","minItems":1,"maxItems":32,"items":{"type":"object","required":["path"],"additionalProperties":false,"properties":{
                 "path":s(),"offset":positive(),"limit":positive(),"character":positive(),"encoding":s()}}}, "offset":positive(), "limit":positive(),"character":positive(),"encoding":s(),
                 "pages":s(),"pdf_mode":s(),"view":s()}),
        ),
        tool(
            "glob",
            "List local files by glob pattern. A leading ! excludes paths. Omit path for the working directory.",
            &["pattern"],
            json!({"pattern":globs(),"path":s(),"filter_mode":s(),"sort":s(),"output_mode":s(),"offset":n(),"limit":n()}),
        ),
        tool(
            "grep",
            "Search local files using a regular expression. output_mode: files_with_matches, content, count, or summary.",
            &["pattern"],
            json!({"pattern":s(),"path":s(),"glob":globs(),"type":s(),"output_mode":s(),"case_insensitive":b(),
                "line_numbers":b(),"only_matching":b(),"before_context":n(),"after_context":n(),"context":n(),
                "multiline":b(),"head_limit":n(),"offset":n(),"encoding":s(),"fallback_encoding":s()}),
        ),
    ];
    if !writes_off {
        tools.push(tool(
            "replace",
            "Replace matches in local files. Use dry_run to preview and max_replacements to guard the total.",
            &["path", "pattern", "replacement"],
            json!({"path":s(),"pattern":s(),"replacement":s(),"glob":globs(),
                "literal":b(),"case_insensitive":b(),"dot_all":b(),"max_replacements":n(),"dry_run":b(),
                "encoding":s(),"fallback_encoding":s()}),
        ));
    }
    crate::restricted::serve(tools, move |name, args| {
        let world = world.clone();
        async move {
            tokio::task::spawn_blocking(move || legacy_files::dispatch(&world, &name, args))
                .await
                .map_err(|e| format!("the file operation stopped: {e}"))?
        }
    })
    .await
}

fn tool(name: &str, description: &str, required: &[&str], properties: Value) -> Value {
    json!({"name":name, "description":description, "inputSchema":{"type":"object","required":required,
        "properties":properties,"additionalProperties":false}, "annotations":{"readOnlyHint":name != "replace",
        "openWorldHint":false, "destructiveHint":name == "replace"}})
}

fn s() -> Value {
    json!({"type":"string"})
}
fn n() -> Value {
    json!({"type":"integer","minimum":0})
}
fn positive() -> Value {
    json!({"type":"integer","minimum":1})
}
fn b() -> Value {
    json!({"type":"boolean"})
}
fn globs() -> Value {
    json!({"oneOf":[s(),{"type":"array","items":s()}]})
}
