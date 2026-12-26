//! What a conversation asks without stopping, where it works for another:
//! delivered to the goal's owner, or to the colleague's requester.

use crate::Node;
use fastctx_types::goals::{Owner, Status};
use fastctx_types::residents::{Delivery, Notice, Origin, Owing};
use fastctx_types::session::Item;
use fastctx_types::{Address, ResidentId};
use jiff::Timestamp;
use std::io;
use std::sync::Arc;

/// A durable identity for what was asked without stopping, so that a replay
/// of the turn does not say or deliver it again.
pub(crate) fn key(turn: &str, item: &Item) -> Option<String> {
    crate::asked::asked_without_stopping(item).map(|_| format!("async-question:{turn}:{}", item.id))
}

/// Only forward questions from an assigned turn. Direct conversations with
/// the user and locally owned goals keep their questions in the same chat.
pub(crate) async fn route(node: &Arc<Node>, id: &ResidentId, turn: &str, item: &Item, at: Timestamp) -> io::Result<()> {
    let owner = node
        .goals
        .views
        .lock()
        .get(id)
        .and_then(|view| view.goal.as_ref())
        .filter(|goal| goal.retired.is_none() && goal.status != Status::Complete)
        .map(|goal| (goal.owner.clone(), goal.account.clone()));
    let destination = match owner {
        Some((Owner::Conversation { address }, account)) => Some((address, Some(account))),
        Some((Owner::User, _)) => None,
        None => node.residents.about(id).and_then(|(about, _)| match about.origin {
            Origin::Colleague { asked_by, .. }
                if node.residents.readers(id, turn).iter().any(|reader| super::same(node, reader, &asked_by)) =>
            {
                Some((asked_by, None))
            }
            _ => None,
        }),
    };
    let Some((requester, account)) = destination else { return Ok(()) };
    let colleague = Address { machine: node.machine(), resident: id.clone() };
    let delivery = crate::speech::fixed_id("goal-question", &[&colleague.key(), &item.id, &requester.key()]);
    let text = super::words::question(&colleague, item);
    let questions = item
        .detail
        .as_ref()
        .and_then(|detail| detail.pointer("/fastctx_goal_question/questions").or_else(|| detail.get("questions")))
        .cloned();
    let owing = Owing {
        to: requester,
        delivery: Delivery {
            id: delivery.clone(),
            at,
            notice: Notice::Words {
                from: fastctx_types::session::Speaker::Resident { address: colleague.clone() },
                text,
                goal_report: None,
                goal_question: Some(Box::new(fastctx_types::goals::QuestionDelivery {
                    colleague,
                    id: delivery.to_string(),
                    account,
                    questions,
                })),
                told: None,
            },
        },
    };
    let directory = node.world.conversation(id);
    let (node, id, runtime) = (node.clone(), id.clone(), tokio::runtime::Handle::current());
    fastctx_platform::task::spawn_blocking(move || -> io::Result<()> {
        crate::inbox::storage::initialize(&directory)?;
        let bytes = fastctx_types::json_size(&owing)?;
        let paying = directory.clone();
        crate::records::write_then_at(
            &directory,
            fastctx_storage::Priority::Normal,
            bytes,
            move |rows| crate::inbox::owe_in(rows, &owing),
            move |_| {
                fastctx_platform::task::spawn_on(&runtime, async move {
                    crate::turns::pay(&node, &id, &paying).await;
                });
            },
        )
    })
    .await
    .map_err(io::Error::other)??;
    Ok(())
}
