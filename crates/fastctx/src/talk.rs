//! `fastctx talk`: the user speaking to a resident anywhere in the World and
//! watching it (`world-colleagues.md`, 用户在任何地方和居民说话).
//!
//! With words, it says them as the user, shows what came before in the
//! session, and follows the turn they went into until it ends. Without
//! words, it watches the session and says each line typed, until input
//! ends. With `--open`, it first opens a session for the user. It is the
//! user's own voice, so it does not work in a command a resident runs.

mod files;

use std::collections::{HashMap, HashSet};
use std::io::{BufRead as _, Write as _};

use anyhow::{Context as _, bail};
use clap::Args;
use fastctx_client::{Conversation, Next, Said, World};
use fastctx_hands::told::turn_end;
use fastctx_types::residents::Landed;
use fastctx_types::session::{Happened, Part, SessionChange, SessionEvent, Speaker, StepStatus, ToolStatus, What};
use fastctx_types::{AgentName, ResidentId, TownName};

/// Talk to a resident on any machine, or open a session to talk to.
#[derive(Args)]
pub struct TalkArgs {
    /// Open a session for you first: `codex`, `claude` or `antigravity`.
    #[arg(long, value_name = "AGENT")]
    open: Option<String>,
    /// With --open: the town it works in.
    #[arg(long, requires = "open")]
    town: Option<String>,
    /// With --open: the machine it runs on; this one without it.
    #[arg(long, requires = "open")]
    node: Option<String>,
    /// With --open: the model, as the agent names it; its default without it.
    #[arg(long, requires = "open")]
    model: Option<String>,
    /// With --open: how hard it reasons, as the agent names it (low, medium,
    /// high); the model's default without it.
    #[arg(long, requires = "open")]
    effort: Option<String>,
    /// With --open: the account it works for, where more than one may open it.
    #[arg(long = "as", requires = "open")]
    account: Option<fastctx_types::AccountName>,
    /// With --open: the network of that account, where this computer is on several.
    #[arg(long, requires = "open")]
    hub: Option<fastctx_types::HubName>,
    /// With --open: the agent's login it runs in, by its directory on that
    /// machine; the default login without it.
    #[arg(long, requires = "open")]
    home: Option<std::path::PathBuf>,
    /// With --open: one of the account's MCP servers it runs without.
    #[arg(long = "without-mcp", value_name = "NAME", requires = "open")]
    without_mcp: Vec<String>,
    /// Keep this conversation out of memory intake. It can still read the archive.
    #[arg(long = "private", requires = "open")]
    private_chat: bool,
    /// Reuse this ID only to retry the identical message and files from
    /// this computer. Applies to a single send to an existing conversation.
    #[arg(long, conflicts_with = "open", value_name = "ID")]
    request_id: Option<String>,
    /// Send a local file with the message (repeat for several files).
    #[arg(long = "file", value_name = "PATH")]
    files: Vec<std::path::PathBuf>,
    /// The resident, such as codex-7f3a or codex-7f3a@laptop, then the words
    /// to say; with --open, only the words.
    args: Vec<String>,
}

pub fn run(args: TalkArgs) -> anyhow::Result<()> {
    let choices = choices(&args)?;
    if std::env::var_os("FASTCTX_RESIDENT").is_some() {
        anyhow::ensure!(args.request_id.is_none(), "--request-id names a user message from a terminal");
        anyhow::ensure!(args.files.is_empty(), "--file sends files with a user's message at a terminal");
        return crate::talk_between::run(args.open, args.town, args.node, args.model, args.effort, choices, args.args);
    }
    let world = World::here()?;
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
    runtime.block_on(async {
        let mut printer = Printer::default();
        if let Some(agent) = &args.open {
            let text = args.args.join(" ");
            if text.trim().is_empty() && args.files.is_empty() {
                bail!("say something to start the session with");
            }
            let options = fastctx_types::agents::SessionOptions {
                model: args.model.clone(),
                reasoning_effort: args.effort.clone(),
                ..Default::default()
            };
            // Words longer than an input box holds go as a text attachment,
            // as the input box sends them (design §28.49).
            let agent = AgentName::try_from(agent.as_str())?;
            let town = args.town.as_deref().map(TownName::try_from).transpose()?;
            let node = args.node.as_deref().map(fastctx_types::access::Written::parse).transpose()?;
            let said = if args.files.is_empty() {
                world.open_long(agent, town, node, text, options, choices).await?.0
            } else {
                let target = fastctx_types::attachments::UploadTarget::New { agent: agent.clone(), town: town.clone() };
                let operation = fastctx_client::attachments::words_id();
                let (text, files) = files::attach(&world, target, node.clone(), &choices, text, &args.files, &operation).await?;
                let to = files.first().expect("an opening with files").conversation().clone();
                match world.open_with_attachments(agent, town, node, text, options, files, choices).await {
                    Ok(said) => said,
                    Err(error) if error.is_unconfirmed() => bail!("{error}. Check {}@{} before opening again.",to.resident,to.machine),
                    Err(error) => return Err(error.into()),
                }
            };
            println!("=== opened {} on {} ===", said.to.resident, said.to.machine);
            let (mut conversation, taken) = Conversation::stream(
                &world,
                said.to.resident.clone(),
                Some(
                    args.node
                        .as_deref()
                        .map(fastctx_types::access::Written::parse)
                        .transpose()?
                        .unwrap_or_else(|| said.to.machine.clone().into()),
                ),
                Some(&said),
                |page| printer.events(page),
            )
            .await?;
            if !taken {
                printer.note(&gone(&said));
                return Ok(());
            }
            return follow(&mut conversation, &mut printer).await;
        }
        let (target, words) = args.args.split_first().context("name the resident to talk to")?;
        let (resident, machine) = match target.split_once('@') {
            Some((resident, machine)) => (resident.parse()?, Some(fastctx_types::access::Written::parse(machine)?)),
            None => (ResidentId::try_from(target.as_str())?, None),
        };
        if let Some(id) = &args.request_id {
            anyhow::ensure!(!words.is_empty() || !args.files.is_empty(), "--request-id needs a message or a file");
            anyhow::ensure!((1..=112).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b,b'_'|b'-')),
                "--request-id takes up to 112 letters, digits, hyphens or underscores");
        }
        let (mut conversation, _) = Conversation::stream(&world, resident.clone(), machine.clone(), None, |page| {
            printer.events(page);
        })
        .await?;
        if !words.is_empty() || !args.files.is_empty() {
            let text = words.join(" ");
            let request = args.request_id.unwrap_or_else(fastctx_client::attachments::words_id);
            let id = format!("cli-{request}");
            let sent = if args.files.is_empty() {
                world.talk_long(resident, machine, text, Some(id)).await
            } else {
                let target = fastctx_types::attachments::UploadTarget::Resident { resident: resident.clone() };
                let (text, files) = files::attach(&world, target, machine.clone(), &choices, text, &args.files, &id).await?;
                world.talk_with_attachments(resident, machine, text.clone(), files, None, Some(id)).await.map(|said|(said,text))
            };
            let (said,text) = match sent {
                Ok(pair) => pair,
                Err(error) if error.is_unconfirmed() => bail!(
                    "{error}. Check {target} first. To retry this same message from this computer, repeat it with --request-id {request}."
                ),
                Err(error) => return Err(error.into()),
            };
            if !conversation.said(&said, &text) {
                printer.note(&gone(&said));
                return Ok(());
            }
            follow(&mut conversation, &mut printer).await?;
            if let Landed::JoinedTurn { turn } = &said.landed
                && printer.interrupted.as_ref() == Some(turn)
            {
                printer.note(&format!(
                    "Before resending, check the conversation and run fastctx conversation queue {target}."
                ));
            }
            return Ok(());
        }
        // No words: say each line typed, and show everything until input
        // ends.
        let (lines, mut typed) = tokio::sync::mpsc::unbounded_channel::<String>();
        std::thread::spawn(move || {
            for line in std::io::stdin().lock().lines() {
                match line {
                    Ok(line) => {
                        if lines.send(line).is_err() {
                            return;
                        }
                    }
                    Err(_) => return,
                }
            }
        });
        loop {
            tokio::select! {
                next = conversation.next() => match next? {
                    Next::Moment(moment) => printer.event(&moment.event),
                    other => printer.watch(&other),
                },
                line = typed.recv() => match line {
                    Some(line) if line.trim().is_empty() => {}
                    Some(line) => {
                        let (said, _) = world.talk_long(resident.clone(), machine.clone(), line.clone(), None).await?;
                        if !conversation.said(&said, &line) {
                            printer.note(&gone(&said));
                        }
                    }
                    None => return Ok(()),
                },
            }
        }
    })
}

/// What a conversation opened here is given besides its first words.
fn choices(args: &TalkArgs) -> anyhow::Result<fastctx_types::agents::Choices> {
    // Named by its network alone, it is that network's one account here.
    let account = match (&args.account, &args.hub) {
        (Some(account), hub) => Some(crate::targets::account(hub.as_ref(), Some(account.clone()), None)?),
        (None, Some(hub)) => Some(crate::targets::account(Some(hub), None, None)?),
        (None, None) => None,
    };
    Ok(fastctx_types::agents::Choices {
        account,
        home: args.home.clone(),
        private_chat: args.private_chat,
        mcp_off: args.without_mcp.iter().cloned().collect(),
        ..Default::default()
    })
}

/// Shows what happens until the turn the words went into ends.
async fn follow(conversation: &mut Conversation, printer: &mut Printer) -> anyhow::Result<()> {
    // A repeated request can refer to a turn in the initial history.
    while conversation.following().is_some() {
        match conversation.next().await? {
            Next::Moment(moment) => {
                printer.event(&moment.event);
                if moment.answered {
                    return Ok(());
                }
            }
            other => printer.watch(&other),
        }
    }
    Ok(())
}

/// Where words are that went into no turn yet.
fn gone(said: &Said) -> String {
    let to = &said.to.resident;
    match &said.landed {
        Landed::Uncertain { why } => format!(
            "whether {to} received your words is unknown: {why}; they remain recorded and will not be submitted again"
        ),
        Landed::Waiting { why, answered } => {
            let wait = match why {
                Some(why) => format!("your words wait for {to}: {why}"),
                None => format!("your words wait to be handed to {to}"),
            };
            if *answered {
                format!("{wait}; the turn they go into can be followed with fastctx talk {to}")
            } else {
                format!("{wait}; its host does not tell the World when its turns end")
            }
        }
        _ => format!("your words went to {to} on {}", said.to.machine),
    }
}

/// Shows a session's events in the terminal as they come.
#[derive(Default)]
struct Printer {
    interrupted: Option<String>,
    answers: fastctx_client::conversation::Answers,
    /// Messages whose text has been shown piece by piece as it was written.
    streamed: HashMap<(String, String), String>,
    /// Items whose text is not shown as it grows: thinking and plans.
    quiet: HashSet<(String, String)>,
    /// Tools shown as they began; a history holds only how they finished.
    tools: HashSet<(String, String)>,
    /// Whether the cursor is in the middle of a line.
    open_line: bool,
    /// Why the watch is broken, while it is.
    broken: Option<String>,
}

impl Printer {
    /// Shows past events; returns the turns that ended among them.
    fn events(&mut self, events: &[SessionEvent]) {
        for event in events {
            self.event(event);
        }
    }

    fn event(&mut self, event: &SessionEvent) {
        match &event.happened {
            Happened::DeliveryUncertain { why, .. } => {
                self.line(&format!("── delivery acceptance is unknown: {why}; the original words remain recorded"))
            }
            Happened::TurnStarted { .. } => self.line("── turn started"),
            Happened::Heard { from, text, .. } => {
                let from = match from {
                    Some(Speaker::User { machine }) => format!("you, on {machine}"),
                    Some(Speaker::Resident { address }) => format!("{} on {}", address.resident, address.machine),
                    Some(Speaker::Page { page }) => page.to_string(),
                    Some(Speaker::World) => "the World".to_string(),
                    None => "words".to_string(),
                };
                self.line(&format!("> {from}: {text}"));
            }
            Happened::Began { turn, item } => match &item.what {
                What::Thinking { .. } | What::Plan { .. } => {
                    self.quiet.insert((turn.clone(), item.id.clone()));
                }
                What::Message { text } if !text.is_empty() => self.chunk((turn.clone(), item.id.clone()), text),
                What::Tool(tool) => {
                    self.answers.tool(turn);
                    self.tools.insert((turn.clone(), item.id.clone()));
                    self.line(&format!("  · {} {}", tool.name, fastctx_client::shown::tool_detail(tool)))
                }
                _ => {}
            },
            Happened::Grew { turn, item, part: Part::Text, text, .. }
                if !self.quiet.contains(&(turn.clone(), item.clone())) =>
            {
                self.chunk((turn.clone(), item.clone()), text);
            }
            Happened::Grew { .. } | Happened::Updated { .. } => {}
            // A change is shown when it says something of the session's
            // health; the rest is state for richer clients.
            Happened::Changed { change, .. } => {
                if matches!(change, SessionChange::Status { waiting_for_user: Some(true), .. }) {
                    self.line("  · waiting for you");
                } else if let Some(health) = change.health() {
                    self.line(&format!("  ! {}", health.text));
                }
            }
            Happened::Realtime { item, complete: true } => {
                if let Some(text) = item.get("text").and_then(serde_json::Value::as_str) {
                    self.line(text);
                }
            }
            Happened::Realtime { .. } | Happened::RealtimeGrew { .. } => {}
            Happened::Finished { turn, item } => match &item.what {
                What::Message { text } => {
                    // Claude's reply streams as a draft and ends under the
                    // name its record gives it, naming the draft.
                    let written = self.streamed.remove(&(turn.clone(), item.id.clone())).or_else(|| {
                        item.draft.as_ref().and_then(|draft| self.streamed.remove(&(turn.clone(), draft.clone())))
                    });
                    if !self.answers.message(turn, text) {
                        return;
                    }
                    if let Some(written) = written
                        && let Some(rest) = text.strip_prefix(&written)
                    {
                        print!("{rest}");
                        self.open_line = !text.ends_with('\n');
                        self.end_line();
                    } else {
                        self.line(text);
                    }
                }
                What::Plan { text } => self.line(&format!("── proposed plan\n{text}")),
                What::Tool(tool) => {
                    self.answers.tool(turn);
                    let detail = fastctx_client::shown::tool_detail(tool);
                    let failed = matches!(tool.status, ToolStatus::Failed | ToolStatus::Declined);
                    match (self.tools.remove(&(turn.clone(), item.id.clone())), failed) {
                        (_, true) => self.line(&format!("  ✗ {} {detail} failed", tool.name)),
                        (false, false) => self.line(&format!("  · {} {detail}", tool.name)),
                        (true, false) => {}
                    }
                }
                What::AgentActivity { path, activity, .. } => self.line(&format!("  · {path}: {activity}")),
                What::Compaction => self.line("── context compacted"),
                What::Other { host_kind } => self.line(&format!("  [{host_kind}]")),
                _ => {}
            },
            Happened::Steps { steps, .. } => {
                for step in steps {
                    let mark = match step.status {
                        StepStatus::Done => "✓",
                        StepStatus::Doing => "▸",
                        StepStatus::Pending => "·",
                    };
                    self.line(&format!("  {mark} {}", step.text));
                }
            }
            Happened::Context { .. } | Happened::Titled { .. } => {}
            Happened::TurnEnded { turn, end } => {
                self.interrupted = (end.how != fastctx_types::session::TurnHow::Completed).then(|| turn.clone());
                if let Some(text) = self.answers.end(turn, end) {
                    let shown = self
                        .streamed
                        .iter()
                        .filter(|((own, _), _)| own == turn)
                        .filter_map(|(_, shown)| text.strip_prefix(shown.as_str()))
                        .min_by_key(|rest| rest.len());
                    match shown {
                        Some(rest) => {
                            print!("{rest}");
                            self.open_line = !text.ends_with('\n');
                            self.end_line();
                        }
                        None => self.line(text),
                    }
                }
                self.streamed.retain(|(t, _), _| t != turn);
                self.quiet.retain(|(t, _)| t != turn);
                self.tools.retain(|(t, _)| t != turn);
                self.line(&format!("── {}", turn_end(end)));
            }
            Happened::Health { health, .. } => self.line(&format!("  ! {}", health.text)),
        }
    }

    fn chunk(&mut self, key: (String, String), text: &str) {
        self.streamed.entry(key).or_default().push_str(text);
        print!("{text}");
        self.open_line = !text.ends_with('\n');
        let _ = std::io::stdout().flush();
    }

    fn note(&mut self, text: &str) {
        self.line(&format!("=== {text} ==="));
    }

    /// That the watch broke and is being opened again, once for each
    /// reason; that it is back.
    fn watch(&mut self, next: &Next) {
        match next {
            Next::Interrupted(interruption) => {
                if self.broken.as_ref() != Some(&interruption.why) {
                    self.note(&format!("connection lost: {}; reconnecting", interruption.why));
                    self.broken = Some(interruption.why.clone());
                }
            }
            Next::Resumed => {
                if self.broken.take().is_some() {
                    self.note("reconnected");
                }
            }
            Next::Moment(_) => {}
        }
    }

    fn line(&mut self, text: &str) {
        self.end_line();
        println!("{text}");
    }

    fn end_line(&mut self) {
        if self.open_line {
            println!();
            self.open_line = false;
        }
    }
}
