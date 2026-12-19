//! One disposable JS realm in the organizer's own MCP process. Its only
//! imports are typed operations on the current assignment.
use super::{WorldDir, request};
use rquickjs::{CatchResultExt, Context, Function, Runtime};
use std::time::{Duration, Instant};

pub(super) async fn evaluate(world: WorldDir, grant: String, code: String) -> Result<String, String> {
    let handle = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || run(world, grant, code, handle))
        .await
        .map_err(|_| "the archive script worker stopped".to_string())?
}

fn run(world: WorldDir, grant: String, code: String, handle: tokio::runtime::Handle) -> Result<String, String> {
    let runtime = Runtime::new().map_err(|e| e.to_string())?;
    runtime.set_memory_limit(48 << 20);
    runtime.set_max_stack_size(384 << 10);
    // Contain runaway programs without limiting the organizer's lifetime.
    let began = Instant::now();
    runtime.set_interrupt_handler(Some(Box::new(move || began.elapsed() > Duration::from_secs(35))));
    let context = Context::full(&runtime).map_err(|e| e.to_string())?;
    context.with(|ctx| {
        let load = Function::new(ctx.clone(), move |name: String, data: String| -> String {
            let read = || -> Result<String, String> {
                let dream = std::env::var("FASTCTX_ARCHIVE_ROLE").as_deref() == Ok("dream");
                if matches!(name.as_str(), "run" | "complete_migration" | "reply")
                    || !fastctx_types::memories::archive_tools(dream).contains(&name.as_str())
                    || data.len() > fastctx_types::memories::TOOL_BYTES
                {
                    return Err("use a supported archive operation within the request size limit".into());
                }
                if began.elapsed() > Duration::from_secs(35) {
                    return Err("save the next cursor and continue the scan".into());
                }
                let input = serde_json::from_str(&data).map_err(|_| "malformed read request")?;
                handle.block_on(request(&world, grant.clone(), name, input))
            };
            match read() {
                Ok(text) => text,
                Err(reason) => serde_json::json!({"read_error":reason}).to_string(),
            }
        })
        .map_err(|e| e.to_string())?;
        ctx.globals().set("__read", load).map_err(|e| e.to_string())?;
        ctx.globals().set("__code", code).map_err(|e| e.to_string())?;
        let out = ctx
            .eval::<String, _>(include_str!("script.js"))
            .catch(&ctx)
            .map_err(|e| format!("archive script: {}", e.to_string().chars().take(600).collect::<String>()))?;
        if out.len() > 64 * 1024 {
            return Err("select fewer results or print just the fields you need".into());
        }
        Ok(out)
    })
}
