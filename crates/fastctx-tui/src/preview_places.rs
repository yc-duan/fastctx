//! Scenes of the places whose states the development World cannot show:
//! a host's own agents under a conversation, pauses Claude's safety
//! classifier set and the conversations they sealed, and sentinels that
//! watched and woke. What they show is made up here.

use fastctx_types::access::{HubAccount, HubId};
use fastctx_types::collaboration::{Branch, NativeAgent, Tree};
use fastctx_types::risk::{Cause, PauseEvent, PauseState, Subject};
use fastctx_types::sentinel_control::Watched;
use fastctx_types::{AccountName, Address, AgentName, MachineName};
use jiff::{SignedDuration, Timestamp};
use serde_json::json;

use crate::app::Ctx;
use crate::pages::Page;
use crate::places::agents::Key;
use crate::places::agents::risk::RiskPage;
use crate::places::settings::watched::WatchedPage;
use crate::places::side::Of;
use crate::places::side::team::TeamPage;

fn address(resident: &str, on: &str) -> Address {
    Address { resident: resident.parse().expect("a resident id"), machine: on.parse().expect("a machine name") }
}

fn ago(now: Timestamp, minutes: i64) -> Timestamp {
    now - SignedDuration::from_mins(minutes)
}

fn millis(at: Timestamp) -> i64 {
    at.as_millisecond()
}

fn branch(address: Address, label: Option<&str>, born: Timestamp, agents: Vec<NativeAgent>) -> Branch {
    Branch {
        address,
        label: label.map(str::to_string),
        born_at: Some(born),
        now: None,
        goal: Ok(None),
        plan: None,
        agents,
        reading: false,
        unavailable: Vec::new(),
    }
}

/// A conversation that asked a colleague, with its host's own agents: two
/// done, one at work with two of its own under it, one that failed.
fn team(now: Timestamp) -> TeamPage {
    let agent =
        |id: &str, name: &str, task: &str, model: &str, state: &str, began: i64, ended: Option<i64>| NativeAgent {
            id: id.to_string(),
            name: Some(name.to_string()),
            task: Some(task.to_string()),
            model: Some(model.to_string()),
            state: Some(state.to_string()),
            started_at: Some(ago(now, began)),
            ended_at: ended.map(|ended| ago(now, ended)),
            duration_ms: ended.map(|ended| ((began - ended) * 60_000) as u64),
            ..NativeAgent::default()
        };
    let mut reading =
        agent("a3", "general-purpose", "核对三份笔记里的启动次序是否一致", "claude-sonnet-5-5", "running", 12, None);
    reading.children = vec![
        agent("a3-1", "Explore", "读节点的启动代码", "claude-haiku-5-5", "completed", 11, Some(9)),
        agent("a3-2", "Explore", "读系统全图里启动的一节", "claude-haiku-5-5", "running", 8, None),
    ];
    let agents = vec![
        agent("a1", "Explore", "找出所有调用 open_lines 的地方", "claude-haiku-5-5", "completed", 40, Some(37)),
        agent("a2", "Plan", "拟定把对话页拆成目录的步骤", "claude-opus-5-5", "completed", 33, Some(25)),
        reading,
        agent("a4", "Explore", "读 WSL 里的演练日志", "claude-haiku-5-5", "failed", 20, Some(19)),
    ];
    let tree = Tree {
        conversation: branch(address("claude-2b1c", "desktop"), None, ago(now, 90), agents),
        colleagues: vec![branch(
            address("codex-7f3a", "desktop"),
            Some("审查对话记录的排序"),
            ago(now, 30),
            Vec::new(),
        )],
    };
    let of = Of {
        crumbs: vec!["Mark 50 研发".into(), "Claude · desktop".into()],
        address: address("claude-2b1c", "desktop"),
    };
    TeamPage::showing(of, tree)
}

/// A Claude login with an account paused by the classifier, and the events:
/// one that stands, sealing two conversations, one let go.
fn risk(now: Timestamp) -> RiskPage {
    let hub = HubId::from_bytes([7, 1, 4, 2, 8, 5, 7, 1]);
    let lin = Subject::Account { hub: hub.clone(), account: "lin".parse().expect("an account"), opened: None };
    let pauses = vec![PauseState {
        subject: lin.clone(),
        version: 2,
        paused: true,
        since: ago(now, 50),
        cause: Cause::Event { event: "msg_01Hx".into() },
    }];
    let events: Vec<PauseEvent> = serde_json::from_value(json!([
        {
            "subject": lin,
            "at": ago(now, 50),
            "sealed": [
                { "resident": "claude-9a1e", "at": ago(now, 50), "name": "整理本周的周报", "archived": true },
                { "resident": "claude-41c2", "at": ago(now, 48), "archived": false }
            ]
        },
        {
            "subject": { "kind": "here" },
            "at": ago(now, 60 * 30),
            "let_go": { "at": ago(now, 60 * 28), "by": { "hub": hub, "account": "dyc" } },
            "sealed": [ { "resident": "claude-77c0", "at": ago(now, 60 * 30), "name": "排查同步", "archived": true, "gone": true } ]
        }
    ]))
    .expect("pause events");
    let key = Key {
        machine: "desktop".parse::<MachineName>().expect("a machine"),
        agent: "claude".parse::<AgentName>().expect("an agent"),
        dir: "C:/Users/me/.claude".into(),
    };
    let by = HubAccount { hub, account: "dyc".parse::<AccountName>().expect("an account") };
    RiskPage::new(vec!["智能体".into()], key, None, by, pauses, false, "风控").with_events(events)
}

/// Sentinels of the account: one watching a page, one that woke on its
/// time and was satisfied, one that could not watch any more.
fn watched(now: Timestamp) -> WatchedPage {
    let summary =
        |id: &str, kind: &str, tell: &str, condition: &str, phase: &str, owner: &str, reason: Option<&str>| {
            json!({
                "definition": {
                    "id": id, "hub": "test", "account": "dyc", "owner": address(owner, "desktop"),
                    "home": "desktop", "kind": kind, "generation": 1, "tell": tell,
                    "condition": condition, "at": [millis(ago(now, 10))]
                },
                "phase": phase,
                "plan": "Look at the page every few minutes; wake the owner when it says the run passed.",
                "latest": null,
                "reason": reason
            })
        };
    let wake = |minutes: i64, why: serde_json::Value, input: u64, output: u64| json!({ "at": millis(ago(now, minutes)), "why": why, "input": input, "output": output, "cached": input / 2, "requests": 2, "elapsed_ms": 4200 });
    let watched: Vec<Watched> = serde_json::from_value(json!([
        {
            "summary": summary("s-690e0370854e9901", "web", "CI 跑完时叫醒我", "the run on ci/beta33 has passed or failed", "watching", "claude-2b1c", None),
            "wakes": [ wake(180, json!({"kind": "started"}), 9200, 310), wake(60, json!({"kind": "due"}), 8800, 120), wake(5, json!({"kind": "due"}), 8900, 140) ]
        },
        {
            "summary": summary("s-690e0370854e9902", "local", "十分钟后回来看部署", "", "satisfied", "codex-7f3a", None),
            "wakes": [ wake(60 * 26, json!({"kind": "due"}), 0, 0) ]
        },
        {
            "summary": summary("s-690e0370854e9903", "web", "包发到镜像站时告诉我", "the mirror lists 1.0.1-beta.33", "unable", "claude-2b1c", Some("the mirror's page needs a login")),
            "wakes": [ wake(60 * 50, json!({"kind": "started"}), 7000, 260), wake(60 * 49, json!({"kind": "broken", "reason": "the mirror's page needs a login"}), 6900, 90) ]
        }
    ]))
    .expect("watched sentinels");
    WatchedPage::showing(vec!["设置".into()], "全部观测", watched)
}

pub(crate) fn scenes(ctx: &Ctx) -> Vec<(&'static str, Page)> {
    let now = ctx.now;
    vec![
        ("side-team-agents", Page::View(Box::new(team(now)))),
        ("agents-risk-events", Page::View(Box::new(risk(now)))),
        ("settings-watched", Page::View(Box::new(watched(now)))),
    ]
}
