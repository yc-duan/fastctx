//! A report the user can inspect before sharing. Only fixed fields and
//! measurements leave this module. No diagnostic text, log or scene is copied.

mod measures;

use crate::{CallError, Client, ConnectError, World};
use fastctx_types::{Call, Reply, world::LinkState};
use serde_json::{Value, json};
use std::path::Path;
use std::time::{Duration, Instant};
use tokio::time::timeout;

const WAIT: Duration = Duration::from_secs(3);

/// Return a partial report when the service cannot be reached. A device
/// uses its own connection summary and never calls a computer for this.
pub async fn report(world: &World) -> Value {
    let mut report = json!({
        "format": 1,
        "version": env!("CARGO_PKG_VERSION"),
        "platform": std::env::consts::OS,
        "architecture": std::env::consts::ARCH,
        "client_resident_bytes": fastctx_platform::memory::resident().ok(),
    });
    if let Some(device) = world.device() {
        let state = device.state();
        let mut online = 0;
        let mut connecting = 0;
        let mut stopped = 0;
        let mut longest = None;
        for hub in state.hubs {
            match hub.link {
                LinkState::Online { ms, .. } => {
                    online += 1;
                    longest = longest.max(ms);
                }
                LinkState::Connecting { .. } => connecting += 1,
                LinkState::Stopped { .. } => stopped += 1,
                LinkState::Alone => {}
            }
        }
        report["device"] = json!({
            "online": online, "connecting": connecting, "stopped": stopped, "max_round_trip_ms": longest,
        });
    } else {
        report["node"] = node(world).await;
    }
    report
}

/// Write the exact report once to a new local file.
pub fn save(report: &Value, path: &Path) -> std::io::Result<()> {
    let mut bytes = serde_json::to_vec_pretty(report)?;
    bytes.push(b'\n');
    fastctx_platform::publish_new(path, &bytes, fastctx_platform::Permissions::Private)
}

async fn node(world: &World) -> Value {
    let began = Instant::now();
    let connected = timeout(WAIT, world.running_node()).await;
    let elapsed = began.elapsed().as_millis() as u64;
    let mut client = match connected {
        Ok(Ok(client)) => client,
        Err(_) => return json!({"status":"timeout","connect_ms":elapsed}),
        Ok(Err(error)) => {
            let reason = match error {
                ConnectError::NoNode { .. } | ConnectError::KeptByService { .. } => "offline",
                ConnectError::Refused { mismatch: Some(_), .. } => "incompatible",
                ConnectError::Refused { .. } => "refused",
                ConnectError::Io { .. } | ConnectError::NodeDidNotStart { .. } => "io_error",
            };
            return json!({"status":reason, "connect_ms":elapsed});
        }
    };
    let mut node = json!({
        "status":"connected", "connect_ms":elapsed,
        "version":measures::version(&client.node_version),
    });
    let (readings, ended) = sample(&mut client, Call::DoctorReadings).await;
    node["readings"] = readings;
    // An unanswered request leaves this connection mid-frame.
    if !ended {
        node["checks"] = sample(&mut client, Call::DoctorChecks { machine: None }).await.0;
    }
    node
}

async fn sample(client: &mut Client, call: Call) -> (Value, bool) {
    let began = Instant::now();
    let result = timeout(WAIT, client.call(call)).await;
    let elapsed = began.elapsed().as_millis() as u64;
    let (mut sample, ended) = match result {
        Ok(Ok(Reply::DoctorReadings { readings, health, scenes })) => {
            (measures::process(&readings, &health, scenes.len()), false)
        }
        Ok(Ok(Reply::DoctorChecks { checks })) => (measures::checks(&checks), false),
        Ok(Ok(_)) => (json!({"status":"incompatible"}), true),
        Ok(Err(CallError::Failed(failure))) => {
            let status = if failure.is_refused() {
                "refused"
            } else if failure.is_busy() {
                "busy"
            } else if failure.code == Some(fastctx_types::ipc::FailureCode::Unsupported) {
                "unsupported"
            } else {
                "unavailable"
            };
            (json!({"status":status}), false)
        }
        Ok(Err(CallError::Broken(_))) => (json!({"status":"disconnected"}), true),
        Err(_) => (json!({"status":"timeout"}), true),
    };
    sample["elapsed_ms"] = elapsed.into();
    (sample, ended)
}
