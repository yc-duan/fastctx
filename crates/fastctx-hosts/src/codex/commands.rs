//! Commands implemented with stable app-server methods. Goal mutations carry
//! the user's provenance (0.162 alpha); 0.160 ignores that additional field.
//! Contracts: app-server-protocol/protocol/v2/{thread,turn,model,config}.rs
//! at rust-v0.160.0, a956835d020762cb2b570053af06f643a11c0ecc.

use std::sync::Arc;

use serde_json::{Value, json};

use super::CodexHost;

impl CodexHost {
    pub async fn goal(self: &Arc<Self>, thread: &str, args: &str) -> Result<Value, String> {
        let args = args.trim();
        let (method, params) = match args {
            "" | "get" => ("thread/goal/get", json!({"threadId":thread})),
            "clear" => ("thread/goal/clear", json!({"threadId":thread,"origin":"user"})),
            _ => {
                let objective = args.strip_prefix("set ").unwrap_or(args).trim();
                if objective.is_empty() || objective == "set" {
                    return Err("/goal set takes an objective".into());
                }
                ("thread/goal/set", json!({"threadId":thread,"objective":objective,"status":"active","origin":"user"}))
            }
        };
        let server = self.server().await?;
        self.ensure_loaded(&server, thread).await?;
        server.request(method, params).await
    }

    pub async fn read_config(self: &Arc<Self>, thread: &str) -> Result<Value, String> {
        let cwd = self
            .lock()
            .threads
            .get(thread)
            .and_then(|entry| entry.spec.as_ref())
            .map(|spec| spec.cwd.clone())
            .ok_or("this thread's working directory is not known")?;
        self.server().await?.request("config/read", json!({"cwd":cwd,"includeLayers":true})).await
    }
}
