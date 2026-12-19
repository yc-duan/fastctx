//! What keeps the page on top current, and the work pages ask of the World.
//!
//! A page that shows who is where asks again every two seconds while it is
//! on top; it asks the next time only after the last answer came, so a slow
//! machine never piles asks up. A conversation is a watch, not an ask.
//! Leaving the page stops what fed it.

use std::time::Duration;

use fastctx_client::{Conversation, TownView, World};
use fastctx_types::{Address, TownName};
use tokio::sync::mpsc::UnboundedSender;
use tokio::task::JoinHandle;

use crate::app::{Around, Data, Done, Feed, Job};

/// How long a page that shows who is where waits between asks.
pub(crate) const EVERY: Duration = Duration::from_secs(2);

pub type Sender = UnboundedSender<(u64, Data)>;

pub struct Feeds {
    world: World,
    sender: Sender,
    running: Option<((u64, Feed), JoinHandle<()>)>,
}

impl Feeds {
    pub fn new(world: World, sender: Sender) -> Self {
        Self { world, sender, running: None }
    }

    /// Feeds `wanted`, and stops feeding anything else.
    pub fn follow(&mut self, wanted: Option<(u64, Feed)>) {
        if self.running.as_ref().map(|(running, _)| running) == wanted.as_ref() {
            return;
        }
        if let Some((_, task)) = self.running.take() {
            task.abort();
        }
        if let Some((page, feed)) = wanted {
            let (world, sender) = (self.world.clone(), self.sender.clone());
            let task = tokio::spawn(feed_page(world, sender, page, feed.clone()));
            self.running = Some(((page, feed), task));
        }
    }
}

impl Drop for Feeds {
    fn drop(&mut self) {
        if let Some((_, task)) = self.running.take() {
            task.abort();
        }
    }
}

async fn feed_page(world: World, sender: Sender, page: u64, feed: Feed) {
    if let Feed::Watch { resident, machine, town, .. } = feed {
        let owner = Address { machine: machine.clone(), resident: resident.clone() };
        tokio::join!(
            watch(world.clone(), sender.clone(), page, resident, machine),
            around(world, sender, page, owner, town),
        );
        return;
    }
    loop {
        if sender.send((page, ask(&world, &feed).await)).is_err() {
            return;
        }
        tokio::time::sleep(EVERY).await;
    }
}

async fn ask(world: &World, feed: &Feed) -> Data {
    let text = |error: fastctx_client::Error| error.to_string();
    match feed {
        Feed::Town { town, all } => {
            let (who, map) = tokio::join!(world.who(Some(town.clone()), *all), world.map(Some(town.clone())));
            Data::Town {
                view: who.map(|who| TownView::new(who, None)).map_err(text),
                map: map.map(Box::new).map_err(text),
            }
        }
        Feed::Choices => {
            let (nodes, towns, accounts) = tokio::join!(world.nodes(), world.towns(), world.accounts());
            // An assisting agent is offered when the accounts can be asked;
            // the machines and projects stand without it.
            let assisting = accounts
                .map(|accounts| {
                    accounts
                        .hubs
                        .iter()
                        .flat_map(|hub| {
                            hub.assists.iter().filter(|assist| hub.logins.contains(&assist.account)).map(|assist| {
                                crate::app::Assisting {
                                    machine: assist.machine.clone(),
                                    agent: assist.agent.clone(),
                                    home: assist.home.clone(),
                                    owner: hub
                                        .members
                                        .iter()
                                        .find(|member| member.name == assist.machine)
                                        .and_then(|member| member.home.clone()),
                                    to: fastctx_types::access::HubAccount {
                                        hub: hub.hub.clone(),
                                        account: assist.account.clone(),
                                    },
                                }
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            Data::Choices { nodes: nodes.map_err(text), towns: towns.map_err(text), assisting }
        }
        Feed::Watch { .. } => unreachable!("a watch is not asked"),
    }
}

async fn watch(
    world: World,
    sender: Sender,
    page: u64,
    resident: fastctx_types::ResidentId,
    machine: fastctx_types::MachineName,
) {
    let address = fastctx_types::Address { machine, resident };
    let (mut conversation, history) = match Conversation::open(&world, address.resident, address.machine.into()).await {
        Ok(watching) => watching,
        Err(error) => {
            let _ = sender.send((page, Data::Unwatched(Some(error.to_string()))));
            return;
        }
    };
    if sender.send((page, Data::History(history))).is_err() {
        return;
    }
    loop {
        let data = match conversation.update().await {
            Ok(fastctx_client::Update::Current) => Data::Current,
            Ok(fastctx_client::Update::Interrupted(interruption)) => {
                Data::Interrupted { why: interruption.why, since: interruption.since }
            }
            Ok(fastctx_client::Update::Moment(moment)) => Data::Event(moment.event),
            Ok(fastctx_client::Update::History(history)) => Data::History(history),
            Ok(fastctx_client::Update::Now { kept, .. }) => {
                let pending: Vec<_> =
                    kept.into_iter().filter_map(|item| item.undelivered.map(|failure| *failure)).collect();
                Data::Got(Box::new(pending))
            }
            Ok(fastctx_client::Update::Extended(history)) => {
                for event in history {
                    if sender.send((page, Data::Event(event))).is_err() {
                        return;
                    }
                }
                continue;
            }
            Err(error) => Data::Unwatched(Some(error.to_string())),
        };
        let ended = matches!(data, Data::Unwatched(_));
        if sender.send((page, data)).is_err() || ended {
            return;
        }
    }
}

/// What `owner` started that still runs and the colleagues it asked for,
/// asked as often as a page that shows who is where, of the machines that
/// would list them.
async fn around(world: World, sender: Sender, page: u64, owner: Address, town: Option<TownName>) {
    loop {
        let around = world
            .who(town.clone(), false)
            .await
            .map(|who| {
                let view = TownView::new(who, None);
                Around {
                    jobs: view.jobs_by(&owner).into_iter().cloned().collect(),
                    colleagues: view.colleagues_of(&owner).into_iter().cloned().collect(),
                }
            })
            .map_err(|error| error.to_string());
        if sender.send((page, Data::Around(around))).is_err() {
            return;
        }
        tokio::time::sleep(EVERY).await;
    }
}

/// A computer logged in to a hub is kept connected by a system service;
/// the node that served until now hands the World over to it.
pub(crate) async fn keep_connected(world: &World) -> Result<fastctx_install::service::Kept, String> {
    let kept = tokio::task::spawn_blocking(|| {
        let places = fastctx_install::apply::Places::here().map_err(|error| error.to_string())?;
        fastctx_install::service::keep_connected(&places).map(|(kept, _)| kept).map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| error.to_string())
    .and_then(|kept| kept);
    match kept {
        Ok(fastctx_install::service::Kept::Installed) => world
            .hand_over()
            .await
            .map(|()| fastctx_install::service::Kept::Installed)
            .map_err(|error| error.to_string()),
        other => other,
    }
}

/// What the pages of the newer kind follow (`crate::view`): each a task by
/// a name, begun when its page first names it and ended once it does not.
pub struct Subs {
    world: World,
    sender: Sender,
    running: std::collections::HashMap<(u64, String), JoinHandle<()>>,
}

impl Subs {
    pub fn new(world: World, sender: Sender) -> Self {
        Self { world, sender, running: std::collections::HashMap::new() }
    }

    /// Follows what is `wanted`, each for its page, and nothing else.
    pub fn follow(&mut self, wanted: Vec<(u64, crate::view::Sub)>) {
        let named: std::collections::HashSet<(u64, String)> =
            wanted.iter().map(|(page, sub)| (*page, sub.name.clone())).collect();
        self.running.retain(|key, task| {
            let kept = named.contains(key);
            if !kept {
                task.abort();
            }
            kept
        });
        for (page, sub) in wanted {
            let key = (page, sub.name.clone());
            if !self.running.contains_key(&key) {
                self.running.insert(key, sub.start(self.world.clone(), self.sender.clone(), page));
            }
        }
    }
}

impl Drop for Subs {
    fn drop(&mut self) {
        for task in self.running.values() {
            task.abort();
        }
    }
}

/// Follows the World as this computer's node holds it, told whole at first
/// and again after each change. A watch the node ended, as when it
/// restarts, is taken up again.
pub async fn world(world: World, sender: UnboundedSender<std::sync::Arc<fastctx_types::world::WorldNow>>) {
    loop {
        if let Ok(mut watch) = world.watch_world_known(Vec::new()).await {
            while let Ok(now) = watch.next().await {
                if sender.send(std::sync::Arc::new(now)).is_err() {
                    return;
                }
            }
        }
        tokio::time::sleep(EVERY).await;
    }
}

/// Follows the interface's optional parts this computer shows, which its
/// graphical interface may change too. A watch the node ended, as when it
/// restarts, is taken up again as pages ask again, every `EVERY`.
pub async fn features(world: World, sender: UnboundedSender<fastctx_types::features::Features>) {
    loop {
        if let Ok(mut watch) = world.watch_features().await {
            while let Ok(features) = watch.next().await {
                if sender.send(features).is_err() {
                    return;
                }
            }
        }
        tokio::time::sleep(EVERY).await;
    }
}

/// Does a job and sends its answer to the page that asked.
pub fn run(world: World, sender: Sender, page: u64, job: Job) {
    tokio::spawn(async move {
        let result = work(&world, job.clone()).await.map_err(Box::new);
        let _ = sender.send((page, Data::Done { job, result }));
    });
}

async fn work(world: &World, job: Job) -> Result<Done, fastctx_client::Error> {
    Ok(match job {
        // Words longer than an input box holds go as a text attachment, as the
        // input box sends them.
        // Named here, the words come back told by their delivery: the line
        // shown sending is matched to them by it (`Transcript::resaid`).
        Job::Talk { to, machine, text, .. } => {
            match world.talk_long(to, Some(machine.into()), text, Some(fastctx_client::attachments::words_id())).await {
                Ok((said, sent)) => Done::Said(said, sent),
                // Refused before anything could run (`not_run`): words that may
                // have gone — any other failure, a connection that broke, an
                // answer that did not come — are not offered to be sent again.
                Err(fastctx_client::Error::Call(fastctx_client::CallError::Failed(failure))) if failure.not_run => {
                    Done::Refused(failure.message)
                }
                Err(error) => return Err(error),
            }
        }
        Job::Stop { resident, machine } => {
            Done::Stopped(world.stop(resident, Some(machine.into()), None, None).await?.1)
        }
        Job::Attach { resident } => Done::Attachable(world.attach(resident).await?),
        Job::Open { agent, town, node, text, choices } => {
            let (said, first) =
                world.open_long(agent, town, node.map(Into::into), text, Default::default(), choices).await?;
            Done::Opened(said, first)
        }
        Job::OpenTown { town, fields } => Done::Record(Box::new(world.open_town(town, fields, None, None).await?)),
        Job::EditTown { town, fields } => Done::Record(Box::new(world.edit_town(Some(town), fields).await?)),
        Job::Conversations { on } => {
            world.set_feature(fastctx_types::features::Feature::Conversations, on).await?;
            Done::Changed
        }
    })
}
