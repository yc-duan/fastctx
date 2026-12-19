//! Select measurements by their complete public names. Dynamic labels,
//! machine or account details and free-form last-error fields stay local.

use fastctx_types::{
    call_diagnostics::Ages,
    checks::{Checks, LAGGING_LIBRARIES},
    health::Health,
    readings::Readings,
};
use serde_json::{Map, Value, json};

const COUNTS: &[&str] = &[
    "sync.applied",
    "sync.committed.sent",
    "sync.round.began",
    "sync.round.woken",
    "sync.source.missed",
    "sync.report.deferred",
    "replicas.directory",
    "replicas.conversation.discovered",
    "replicas.all.done",
    "replicas.edits.direct",
    "replicas.edits.deferred",
    "replicas.edits.retried",
    "replicas.edits.recovered",
    "node.handovers.unreadable",
    "node.terminal_settlements.retried",
    "node.remote_routes.at_capacity",
    "node.attachments.at_capacity",
    "codex.steering.drafts_restored",
    "codex.steering.notices_restored",
    "timeline.onward.disagreed",
    "timeline.claude.from_the_start",
    "jobs.output.collected",
    "jobs.output.interrupted",
    "jobs.output.resumed_bytes",
    "jobs.output.unavailable",
    "residents.contended",
    "residents.waited_us",
    "link.calls.at_once",
    "link.calls.in_turn",
];

const TIMINGS: &[&str] = &[
    "call.nodes",
    "call.book",
    "call.project",
    "call.history",
    "call.plan_read",
    "call.plan_write",
    "call.goal",
    "call.goal_command",
    "call.timeline",
    "call.timeline_preview",
    "call.talk",
    "call.control",
    "call.agent_logins",
    "call.agent_calls",
    "call.agent_usage",
    "call.risk_pause",
    "call.manage",
    "call.profile",
    "call.data",
    "timeline.page.here",
    "timeline.page.served",
    "timeline.page.copy",
    "timeline.page.remote",
    "link.calls.started",
    "tasks.poll",
    "tasks.in_place",
    "locks.shared",
];

pub(super) fn version(name: &str) -> Option<String> {
    let parsed = fastctx_types::update::release(name)?;
    let core = format!("{}.{}.{}", parsed.major, parsed.minor, parsed.patch);
    if parsed.pre.is_empty() {
        return Some(core);
    }
    let beta = parsed.pre.strip_prefix("beta.")?.parse::<u64>().ok()?;
    Some(format!("{core}-beta.{beta}"))
}

fn ages(a: Ages) -> Value {
    json!({"count":a.count,"oldest_s":a.oldest_seconds,"overdue":a.overdue})
}

pub(super) fn process(readings: &Readings, health: &Health, scene_count: usize) -> Value {
    let counters: Map<_, _> =
        COUNTS.iter().filter_map(|&name| readings.count(name).map(|n| (name.into(), n.into()))).collect();
    let timings: Map<_, _> = TIMINGS
        .iter()
        .filter_map(|&name| {
            let time = readings.timing(name).filter(|t| t.count > 0)?;
            Some((
                name.into(),
                json!({
                    "count":time.count, "p50":time.p50_us, "p99":time.p99_us, "max":time.max_us,
                }),
            ))
        })
        .collect();
    let calls = health.calls.map(|summary| {
        json!({
            "requests":ages(summary.requests), "operations":ages(summary.operations),
            "subscriptions":ages(summary.subscriptions), "unknown":ages(summary.unknown),
        })
    });
    let migration = health.migrating.as_ref().map(|m| {
        json!({
            "remaining":m.remaining, "failed":m.failed, "damaged":m.damaged,
        })
    });
    json!({
        "status":"ok", "busy":health.busy, "held_up_ms":health.held_up_ms, "stuck_tasks":health.stuck,
        "near_limit_percent":health.near.as_ref().map(|near| near.used),
        "damaged_store":health.damaged.is_some(), "migration":migration, "open_calls":calls,
        "resident_bytes":readings.level("process.resident").filter(|n| *n >= 0),
        "retained_scenes":scene_count, "counts":counters, "timings_us":timings,
    })
}

pub(super) fn checks(checks: &Checks) -> Value {
    let faults = &checks.faults;
    let uptime = checks.started.map(|at| (jiff::Timestamp::now().as_second() - at.as_second()).max(0));
    let found = checks.reconcilers.found.values().copied().fold(0u64, u64::saturating_add);
    json!({
        "status":"ok", "uptime_s":uptime,
        "lagging_libraries":checks.broken.get(LAGGING_LIBRARIES).copied().unwrap_or(0),
        "cumulative":{
            "task_faults":faults.tasks, "lost":faults.lost, "restarted":faults.restarted,
            "locks_left":faults.locks_left, "usage_index_mismatches":faults.usage_index_differed,
            "startup_faults":checks.start.faults, "reconciliation_findings":found,
        }
    })
}
