//! `fastctx talk` in a conversation's shell: its words to another
//! conversation, said as its own and never as the user's, or a new
//! conversation it opens for the account it works for. The command returns
//! once the words have landed; the other's answer to words comes back to
//! the conversation as the end of the turn they went into.

use anyhow::{Context as _, bail};
use fastctx_types::access::Written;
use fastctx_types::agents::Choices;
use fastctx_types::residents::Landed;
use fastctx_types::{AgentName, Call, Reply, TownName};

pub(crate) fn run(
    open: Option<String>,
    town: Option<String>,
    node: Option<String>,
    model: Option<String>,
    effort: Option<String>,
    choices: Choices,
    args: Vec<String>,
) -> anyhow::Result<()> {
    if let Some(agent) = open {
        let text = args.join(" ");
        if text.trim().is_empty() {
            bail!("say what the new conversation starts with");
        }
        if choices.private_chat
            && !matches!(crate::ask::call(Call::Nodes)?.0,Reply::Nodes(v) if v.facts.as_ref().is_some_and(|f|f.private_chats))
        {
            bail!("{}", fastctx_types::memories::PRIVATE_UPGRADE);
        }
        let call = Call::Open {
            agent: AgentName::try_from(agent.as_str()).map_err(anyhow::Error::msg)?,
            town: town.map(TownName::try_from).transpose().map_err(anyhow::Error::msg)?,
            node: node.as_deref().map(Written::parse).transpose().map_err(anyhow::Error::msg)?,
            text,
            model,
            reasoning_effort: effort,
            attachments: Vec::new(),
            choices,
        };
        match crate::ask::call(call)?.0 {
            Reply::Opened { resident, landed } => {
                println!("opened {}@{}: {}", resident.resident, resident.machine, said(&landed, false));
                Ok(())
            }
            other => bail!("the node answered something else: {other:?}"),
        }
    } else {
        let (target, words) = args.split_first().context("name the conversation to talk to")?;
        let text = words.join(" ");
        if text.trim().is_empty() {
            bail!("say what to tell it");
        }
        let (to, machine) = crate::targets::conversation(target)?;
        let call = Call::Talk { to, machine, text, attachments: Vec::new(), files_on: None, id: None };
        match crate::ask::call(call)?.0 {
            Reply::Spoken { to, landed, .. } => {
                println!("told {}@{}: {}", to.resident, to.machine, said(&landed, true));
                Ok(())
            }
            other => bail!("the node answered something else: {other:?}"),
        }
    }
}

/// Where words landed, and, for words owed an answer, when it comes.
fn said(landed: &Landed, owed: bool) -> String {
    let answer = if owed { "; its answer comes to you as that turn ends" } else { "" };
    match landed {
        Landed::NewTurn { .. } => format!("it started a turn{answer}"),
        Landed::JoinedTurn { .. } => format!("they went into the turn it was in{answer}"),
        Landed::Waiting { why, .. } => {
            format!("they wait to be taken in{}", why.as_deref().map(|why| format!(": {why}")).unwrap_or_default())
        }
        Landed::Sent => "sent".to_string(),
        Landed::Handed { .. } => "handed to its session".to_string(),
        Landed::Uncertain { why } => format!("whether they were taken in is not known: {why}"),
    }
}
