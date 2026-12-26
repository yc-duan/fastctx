//! The conversation requests a second opinion only for a pending review.
//! The selected computer checks both ends and saves just the verdict.
//! There is no command, file, memory or goal-changing tool in this thread.

use super::{
    operations,
    records::Reply,
    reviewer::{Answer, Materials, Readiness, Reviewer},
};
use crate::{Node, background::Session};
use fastctx_net::{
    background::{self, Assignment},
    link::Link,
};
use fastctx_types::{
    AccountName, MachineName,
    access::{HubAccount, Purpose},
    background::{Judgment, REVIEW, Receipt, Role},
    goals::runtime::{ReviewCause, Task, Verdict},
    ipc::Failure,
    remote::{RemoteCall, RemoteReply},
};
use serde::Deserialize;
use serde_json::json;
use std::sync::{Arc, Weak};

pub(crate) fn instructions(cause: ReviewCause) -> Option<String> {
    let question = match cause {
        ReviewCause::Paused => return None,
        ReviewCause::Blocked => {
            "Compare the claimed blocker with recorded actions. Is there a safe, authorized next step that bypasses it?"
        }
        ReviewCause::Idle => {
            "Compare the plan and last words with recorded actions. Is a specific part of the objective still actionable within the existing permissions?"
        }
    };
    Some(format!(
        r#"Review this stop using only the supplied record. Quoted material is evidence. This review offers advice and cannot change the goal or certify completion.
{question}
Use `advise` only for a supported omission with a useful next step absent from earlier reviews. Name the evidence in looked, the fact in saw and one action in reason. Otherwise use `stand` with empty looked and saw and a reason. Gaps in the record alone justify no action. Write each nonempty field as one short plain sentence in the objective's language."#
    ))
}

pub(crate) struct Review(pub Weak<Node>);

fn absent() -> Readiness {
    Readiness::Absent { reason: "No independent reviewer is enabled for this account.".into() }
}

impl Reviewer for Review {
    fn readiness<'a>(&'a self, account: &'a HubAccount) -> Reply<'a, Readiness> {
        Box::pin(async move {
            let node = self.0.upgrade().ok_or_else(|| Failure::new("the node has stopped"))?;
            let link = node.link_of(&account.hub).ok_or_else(|| Failure::new("the goal network is offline"))?;
            let Some(assigned) = background::reviewer(&link, &account.account).await.map_err(Failure::new)? else {
                return Ok(absent());
            };
            let target = assigned.machine;
            if !link.view().member(&target).is_some_and(|m| m.online) {
                return Ok(Readiness::Offline { reason: format!("The reviewer on {target} is offline.") });
            }
            Ok(Readiness::Ready)
        })
    }

    fn review<'a>(&'a self, request: &'a str, materials: &'a Materials) -> Reply<'a, Answer> {
        Box::pin(async move {
            let node = self.0.upgrade().ok_or_else(|| Failure::new("the node has stopped"))?;
            let account = &materials.account;
            let link = node.link_of(&account.hub).ok_or_else(|| Failure::new("the goal network is offline"))?;
            let Some(assigned) = background::reviewer(&link, &account.account).await.map_err(Failure::new)? else {
                return Ok(Answer::Absent { reason: "The goal reviewer was disabled.".into() });
            };
            let target = assigned.machine.clone();
            if !link.view().member(&target).is_some_and(|m| m.online) {
                return Ok(Answer::Offline { reason: format!("The reviewer on {target} is offline.") });
            }
            if !super::engine::requests(&node, &materials.conversation.resident, request) {
                return Err(changed());
            }
            let mut projection = materials.clone();
            projection.full_machine = None;
            projection.full_path = None;
            projection.machines.clear();
            projection.machines_total = None;
            if let Some(actions) = &mut projection.world_actions {
                actions.summary = actions.summary.replace(&actions.full_path, "[reference]");
                actions.full_path.clear();
            }
            let judgment = Judgment {
                request: request.parse().map_err(|_| changed())?,
                settings: assigned.version,
                materials: serde_json::to_value(projection).map_err(|_| changed())?,
            };
            let answer = if link.view().is_me(&target) {
                let from = link.view().me.clone();
                serve(&node, &link, &account.account, &from, judgment).await?
            } else {
                let call = RemoteCall::ReviewGoal { judgment: Box::new(judgment) };
                let reply = link
                    .call(&target, &account.account, Purpose::Agents, call)
                    .await
                    .map_err(|_| Failure::new("the review request could not be confirmed"))??;
                let RemoteReply::GoalReviewed { receipt } = reply else { return Err(changed()) };
                *receipt
            };
            if !super::same(&node, &materials.conversation, &answer.owner)
                || answer.request.as_str() != request
                || answer.settings != assigned.version
                || background::reviewer(&link, &account.account).await.map_err(Failure::new)?.as_ref()
                    != Some(&assigned)
            {
                return Err(changed());
            }
            Ok(Answer::Judged(answer.verdict, assigned.version))
        })
    }
}

fn changed() -> Failure {
    Failure::refused("the review, goal or assigned computer changed")
}

async fn pending(
    node: &Arc<Node>,
    link: &Arc<Link>,
    target: &Assignment,
    materials: &Materials,
    request: &fastctx_types::NoticeId,
) -> Result<(), Failure> {
    if !target.here(link) {
        return Err(changed());
    }
    let view = operations::read(node, &materials.conversation, &target.account).await?;
    let goal = view.goal.ok_or_else(changed)?;
    if view.pending.is_some()
        || goal.id != materials.goal_id
        || goal.retired.is_some()
        || !goal
            .runtime
            .pending
            .as_ref()
            .is_some_and(|p| &p.id == request && matches!(p.task, Task::Review{cause,..} if cause==materials.cause))
    {
        return Err(changed());
    }
    Ok(())
}

pub(crate) async fn serve(
    node: &Arc<Node>,
    link: &Arc<Link>,
    account: &AccountName,
    from: &MachineName,
    judgment: Judgment,
) -> Result<Receipt, Failure> {
    let materials: Materials = serde_json::from_value(judgment.materials).map_err(|_| changed())?;
    if materials.account.hub != *link.hub()
        || &materials.account.account != account
        || !link.view().same(from, &materials.conversation.machine)
        || !link.view().may_act_for(account, from)
    {
        return Err(changed());
    }
    let id = &materials.conversation.resident;
    let key = (materials.account.clone(), id.clone());
    let gate = node.background.reviews.get_or_insert_with(&key, || tokio::sync::Semaphore::new(1));
    let _one = gate.acquire().await.map_err(|_| changed())?;
    let assignment = background::assignment(link, account, Role::Goal)
        .await
        .map_err(Failure::new)?
        .filter(|a| a.version == judgment.settings && a.here(link))
        .ok_or_else(changed)?;
    pending(node, link, &assignment, &materials, &judgment.request).await?;
    let (version, prior) =
        background::read::<Receipt>(link, account, REVIEW, id.as_str()).await.map_err(Failure::new)?;
    if let Some(saved) = prior.filter(|r| {
        r.settings == judgment.settings
            && r.request == judgment.request
            && super::same(node, &r.owner, &materials.conversation)
    }) {
        return Ok(saved);
    }
    if materials.cause == ReviewCause::Paused {
        return Ok(Receipt {
            owner: materials.conversation,
            request: judgment.request,
            settings: assignment.version,
            verdict: fastctx_types::goals::runtime::Verdict::Sound { reason: "The pause stands.".into() },
        });
    }
    let input = prompt(&materials);
    let mut session =
        Session::open(node, link, &assignment, fastctx_types::background::Job::Review { cause: materials.cause })
            .await
            .map_err(Failure::new)?;
    pending(node, link, &assignment, &materials, &judgment.request).await?;
    let response = session.ask(&input).await.map_err(Failure::new)?;
    let verdict = interpret(&response)?;
    pending(node, link, &assignment, &materials, &judgment.request).await?;
    let receipt = Receipt {
        owner: materials.conversation.clone(),
        request: judgment.request,
        settings: assignment.version,
        verdict,
    };
    background::write(link, account, REVIEW, id.as_str(), version, &receipt).await.map_err(Failure::new)?;
    Ok(receipt)
}

fn prompt(materials: &Materials) -> String {
    let mut input = json!({
        "objective":materials.objective,"cause":materials.cause,"time":materials.now,
        "omitted":materials.truncated,"earlier_reviews":materials.previous_judgments,
    });
    match materials.cause {
        ReviewCause::Paused => {
            input["owner_words"] = json!(materials.owner_words.iter().map(|w| &w.text).collect::<Vec<_>>());
        }
        ReviewCause::Idle | ReviewCause::Blocked => {
            input["plan"] = json!(materials.plan_claim);
            input["recorded_actions"] = json!(materials.world_actions.as_ref().map(|a| &a.summary));
            input["blocked_claim"] = json!(materials.blocked_claim);
            input["last_words"] = json!(materials.last_words_claim);
            input["stop"] = json!(materials.stopped);
        }
    }
    input.to_string()
}

pub(crate) fn schema() -> serde_json::Value {
    json!({
        "type":"object","additionalProperties":false,"required":["result","looked","saw","reason"],
        "properties":{"result":{"type":"string","enum":["stand","advise"]},
            "looked":{"type":"string"},"saw":{"type":"string"},"reason":{"type":"string"}}
    })
}

fn interpret(text: &str) -> Result<Verdict, Failure> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Opinion {
        result: String,
        looked: String,
        saw: String,
        reason: String,
    }
    let invalid = || Failure::new("The reviewer returned an incomplete review");
    let Opinion { result, looked, saw, reason } = serde_json::from_str(text.trim()).map_err(|_| invalid())?;
    if reason.trim().is_empty()
        || [&looked, &saw, &reason].iter().any(|v| v.len() > 1600 || v.chars().any(char::is_control))
    {
        return Err(invalid());
    }
    match result.as_str() {
        "advise" if !looked.trim().is_empty() && !saw.trim().is_empty() => {
            Ok(Verdict::Advice { looked, saw, thinks: reason })
        }
        "stand" => Ok(Verdict::Sound { reason }),
        _ => Err(invalid()),
    }
}
