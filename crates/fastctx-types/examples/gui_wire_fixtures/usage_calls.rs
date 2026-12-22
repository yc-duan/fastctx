use super::usage::Fixtures;
use fastctx_types::remote::{RemoteCall, RemoteReply};
use fastctx_types::usage::{Tokens, Usd};
use fastctx_types::usage_calls::*;
use fastctx_types::{Call, Reply};

pub fn fixtures() -> Fixtures {
    let at = "2026-10-20T12:00:00Z".parse().unwrap();
    let row = UsageCall {
        codex_rate: None,
        fast: None,
        cursor: CallCursor { at, key: "example-request".into() },
        who: None,
        model: Some("claude-sonnet-5-5".into()),
        effort: Some("medium".into()),
        tokens: Some(Tokens { input: 100, output: 50, ..Default::default() }),
        usd: Some(Usd(35)),
        source: CallSource::Agent,
        agent: Some("worker".into()),
        timing: CallTiming { started_at: Some(at), first_at: Some(at), ended_at: at, approximate: false },
        outcome: CallOutcome::Completed,
        phase: CallPhase::Finished,
        conversation: Some("claude-abcd".parse().unwrap()),
        turn: Some("turn-one".into()),
        purpose: Some("agent:worker".into()),
    };
    let private = UsageCall { conversation: None, turn: None, ..row.clone() };
    // A compaction the host made in the background, which it names.
    let compaction = UsageCall {
        model: Some("claude-opus-5-5".into()),
        fast: Some(FastBilling::Credits),
        source: CallSource::Background,
        agent: None,
        purpose: Some("compact".into()),
        cursor: CallCursor { at, key: "example-compaction".into() },
        ..row.clone()
    };
    let page = UsageCallsPage {
        rows: vec![row, private, compaction],
        next: Some(CallCursor { at, key: "next-page".into() }),
        total: Some(240),
        size: None,
        sum: Some(UsageCallsSum {
            credits: Some(Usd(35)),
            usd: Usd(105),
            input: 300,
            output: 150,
            ..Default::default()
        }),
    };
    let query = UsageCallsQuery {
        source: Some(CallSource::Agent),
        person: Some(CallPerson { account: None, with_machine: false }),
        from: Some(at),
        page: Some(2),
        ..Default::default()
    };
    let subscription = UsageCallsPage {
        rows: vec![UsageCall {
            codex_rate: Some(CodexRate { rates: Some([8000, 400, 40000]), multiplier: 1, speed_tenths: 20 }),
            model: Some("gpt-6.3-astra".into()),
            cursor: CallCursor { at, key: "subscription-call".into() },
            usd: Some(Usd(5600)),
            source: CallSource::Main,
            agent: None,
            purpose: None,
            conversation: Some("codex-abcd".parse().unwrap()),
            ..page.rows[0].clone()
        }],
        next: None,
        total: Some(1),
        size: Some(50),
        sum: None,
    };
    let machine = "laptop".parse().unwrap();
    let agent: fastctx_types::AgentName = "claude".parse().unwrap();
    let dir = std::path::PathBuf::from("/home/me/.claude");
    Fixtures {
        calls: vec![Call::AgentCalls { machine, agent: agent.clone(), dir: dir.clone(), query: query.clone() }],
        replies: vec![Reply::AgentCalls(Box::new(page.clone())), Reply::AgentCalls(Box::new(subscription))],
        remote_calls: vec![RemoteCall::AgentCalls { agent, dir, query }],
        remote_replies: vec![RemoteReply::AgentCalls(Box::new(page))],
    }
}
