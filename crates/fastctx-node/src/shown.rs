//! The World as an interface shows it (`fastctx_types::world::WorldNow`),
//! read from what this computer holds, asking no machine: its own residents
//! as they are, the other machines' as their hubs last told what is afoot
//! on them, the machines hub by hub as the views have them, with what each
//! said of itself when it last connected, the projects kept here, and the
//! accounts (`world-network.md`, 近况). Of the residents and jobs, only
//! those that work for an account logged in here are in it, wherever they
//! run (`world-gui.md`, 界面的结构).

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use fastctx_net::link::{Elsewhere, Status};
use fastctx_types::access::{Acting, HubId, Purpose};
use fastctx_types::ipc::Failure;
use fastctx_types::town::{MachineWho, WhoReply, WhoScope, WorldWho};
use fastctx_types::world::{Node as NodeView, NodesReply, WorldNow};
use fastctx_types::{MachineName, ResidentId};

use crate::Node;

/// How long after a change the World is worked out again for those who
/// watch it, gathering the changes that come with it: a job's output
/// changes it many times a second, and a network's machines come and go in
/// bursts. Each time reads every resident here.
const SETTLE: Duration = Duration::from_secs(1);

/// How long the World is held back for what the hubs tell of the other
/// machines to come whole (`ready`): past it the World is told as it is
/// known, and told again as the rest comes, so that a session that never
/// says all is told cannot keep an interface from showing anything.
const READY_WITHIN: Duration = Duration::from_secs(3);

/// The World as the interfaces watching it are told it, worked out once for
/// them all and only while one watches; none until it is worked out anew.
pub(crate) struct Shown {
    told: tokio::sync::watch::Sender<Option<Arc<WorldNow>>>,
    /// Whether what was told is the World as it is: nothing changed since it
    /// was worked out. A caller asking for it once is answered with it then.
    fresh: AtomicBool,
    started: AtomicBool,
    /// Rung when an interface starts watching.
    watched: tokio::sync::Notify,
}

impl Default for Shown {
    fn default() -> Self {
        Self {
            told: tokio::sync::watch::channel(None).0,
            fresh: AtomicBool::new(false),
            started: AtomicBool::new(false),
            watched: tokio::sync::Notify::new(),
        }
    }
}

/// Follows the World as `Shown` tells it.
pub(crate) fn watch(node: &Arc<Node>) -> tokio::sync::watch::Receiver<Option<Arc<WorldNow>>> {
    let watching = node.world_shown.told.subscribe();
    if !node.world_shown.started.swap(true, Ordering::AcqRel) {
        let node = node.clone();
        fastctx_platform::task::spawn(async move { publish(node).await });
    }
    node.world_shown.watched.notify_one();
    watching
}

/// Works the World out after each change while an interface watches it.
async fn publish(node: Arc<Node>) {
    let mut residents = node.residents.changes();
    let mut shown = node.shown.subscribe();
    let mut jobs = node.jobs.subscribe();
    // The copies here filling in: a machine away is listed from them.
    let mut copies = node.assets.as_ref().map(|assets| assets.metadata_moved.subscribe());
    let told = &node.world_shown.told;
    // What could not be read is read again in a moment: the interfaces go
    // on showing what they were told, and the log says why, once a reason.
    let mut failing: Option<String> = None;
    let mut stale = true;
    // Since when the hubs' sessions have not all told what is afoot whole.
    let mut unready: Option<tokio::time::Instant> = None;
    loop {
        if told.receiver_count() == 0 {
            // Nobody watches: nothing is worked out, and what was told is
            // let go once it is out of date, so whoever watches next waits
            // for the World as it is then.
            tokio::select! {
                () = node.world_shown.watched.notified() => {}
                changed = residents.changed() => if changed.is_err() { return },
                changed = shown.changed() => if changed.is_err() { return },
                job = jobs.recv() => {
                    if matches!(job, Err(tokio::sync::broadcast::error::RecvError::Closed)) {
                        return;
                    }
                }
                () = copies_moved(&mut copies) => {}
            }
            if told.receiver_count() == 0 {
                told.send_replace(None);
            }
            node.world_shown.fresh.store(false, Ordering::Release);
            stale = true;
            continue;
        }
        if stale {
            if told.borrow().is_some() {
                tokio::time::sleep(SETTLE).await;
            }
            residents.borrow_and_update();
            shown.borrow_and_update();
            if let Some(copies) = copies.as_mut() {
                copies.borrow_and_update();
            }
            while jobs.try_recv().is_ok() {}
            // Once shown, link and permission changes must not wait for a new afoot snapshot.
            let held = if told.borrow().is_some() || ready(&node) {
                unready = None;
                false
            } else {
                unready.get_or_insert_with(tokio::time::Instant::now).elapsed() < READY_WITHIN
            };
            if !held {
                match now(&node).await {
                    Ok(world) => {
                        failing = None;
                        told.send_if_modified(|current| {
                            if current.as_deref() == Some(&world) {
                                return false;
                            }
                            *current = Some(Arc::new(world));
                            true
                        });
                        node.world_shown.fresh.store(true, Ordering::Release);
                    }
                    Err(failure) => {
                        if failing.as_deref() != Some(failure.message.as_str()) {
                            node.log.line(format_args!(
                                "reading the World for an interface: {}; reading it again in a moment",
                                failure.message
                            ));
                            failing = Some(failure.message);
                        }
                        tokio::time::sleep(Duration::from_secs(1)).await;
                        continue;
                    }
                }
            }
            stale = held;
        }
        // Held back, it is told at the latest when the wait is over.
        let until = unready.filter(|_| stale).map(|since| since + READY_WITHIN);
        tokio::select! {
            () = async { tokio::time::sleep_until(until.expect("a wait")).await }, if until.is_some() => {}
            () = node.world_shown.watched.notified() => {}
            changed = residents.changed() => if changed.is_err() { return } else { stale = true },
            changed = shown.changed() => if changed.is_err() { return } else { stale = true },
            job = jobs.recv() => {
                if matches!(job, Err(tokio::sync::broadcast::error::RecvError::Closed)) {
                    return;
                }
                stale = true;
            }
            () = copies_moved(&mut copies) => stale = true,
        }
        // Something changed since it was told: it is worked out anew first.
        if stale {
            node.world_shown.fresh.store(false, Ordering::Release);
        }
    }
}

/// Waits until a conversation's metadata came into the copies here; never,
/// where this machine keeps no assets or the library is gone.
async fn copies_moved(copies: &mut Option<tokio::sync::watch::Receiver<u64>>) {
    let Some(receiver) = copies.as_mut() else { return std::future::pending().await };
    if receiver.changed().await.is_err() {
        *copies = None;
        std::future::pending::<()>().await;
    }
}

pub(crate) async fn now(node: &Arc<Node>) -> Result<WorldNow, Failure> {
    now_known(node, &[]).await
}

/// The World as the interfaces watching it were last told, while nothing
/// has changed since: one asking for it once takes that, worked out once
/// for all, rather than reading every resident again.
pub(crate) fn current(node: &Node) -> Option<Arc<WorldNow>> {
    let shown = &node.world_shown;
    if shown.told.receiver_count() == 0 || !shown.fresh.load(Ordering::Acquire) {
        return None;
    }
    shown.told.borrow().clone()
}

/// As `current`, with the presence of the machines a caller already knows
/// worked out for them: everything else of it is the same whatever they
/// know, so the residents are not read again for it.
pub(crate) fn current_known(node: &Node, known: &[String]) -> Option<WorldNow> {
    let mut world = (*current(node)?).clone();
    if !known.is_empty() {
        world.machine_presence = fastctx_net::machine_presence::of(&node.links(), &world.who, known);
    }
    Some(world)
}

pub(crate) async fn now_known(node: &Arc<Node>, known: &[String]) -> Result<WorldNow, Failure> {
    let here = node.machine();
    let towns = crate::ledger::query::held(node).await?;
    let mut machines = vec![MachineWho::Answered { observation: None, reply: this(node).await? }];
    machines.extend(elsewhere(node));
    let mut who = WorldWho {
        machine: here.clone(),
        scope: WhoScope::World { towns: towns.clone() },
        you: None,
        machines,
        history: None,
        others: Vec::new(),
        involved: Vec::new(),
    };
    who.join_assignments();
    let machine_presence = fastctx_net::machine_presence::of(&node.links(), &who, known);
    Ok(WorldNow { here, who, nodes: nodes(node), towns, accounts: crate::world::accounts(node), machine_presence })
}

/// Whether what the hubs told of the other machines is as each session on
/// now first gave it: until then the World is held back, for no longer than
/// `READY_WITHIN`, so that it does not show the other machines' residents
/// gone for a moment.
pub(crate) fn ready(node: &Node) -> bool {
    node.links().iter().all(|link| link.afoot_ready())
}

/// This computer's own residents and jobs that work for an account logged
/// in here, and how many agents are at work or waiting here, whosever they
/// are, save those of its logins assisting other accounts.
async fn this(node: &Arc<Node>) -> Result<WhoReply, Failure> {
    let mut reply = crate::server::who_here(node, true, None, None).await?;
    let mine = |acting: &Acting| match acting {
        Acting::Here => true,
        Acting::Accounts { accounts } => {
            accounts.iter().any(|account| node.serves(&Acting::Here, &account.hub, &account.account))
        }
    };
    let works_here = |acting: &Acting| match acting {
        Acting::Here => true,
        Acting::Accounts { accounts } => accounts.iter().any(|account| {
            node.link_of(&account.hub).is_some_and(|link| {
                let view = link.view();
                view.rights(&account.account, &view.me).hands
            })
        }),
    };
    let busy =
        reply.residents.iter().filter(|resident| resident.in_progress() && works_here(&resident.about.acting)).count();
    let kept: HashMap<ResidentId, bool> =
        reply.residents.iter().map(|resident| (resident.about.id.clone(), mine(&resident.about.acting))).collect();
    reply.residents.retain(|resident| mine(&resident.about.acting));
    reply.jobs.retain(|job| match (&job.account, job.owner.resident()) {
        (Some(account), _) => node.serves(&Acting::Here, &account.hub, &account.account),
        (None, Some(owner)) => node.is_me(&owner.machine) && kept.get(&owner.resident).copied().unwrap_or(false),
        // A page open here started it.
        (None, None) => true,
    });
    reply.busy = Some(u32::try_from(busy).unwrap_or(u32::MAX));
    Ok(reply)
}

/// The other machines the accounts here may look at, each as its hub last
/// told what is afoot on it.
fn elsewhere(node: &Node) -> Vec<MachineWho> {
    let mut told: HashMap<HubId, BTreeMap<MachineName, Elsewhere>> = HashMap::new();
    let mut machines = Vec::new();
    let links = node.links();
    for reachable in crate::around::reachable(node, &Acting::Here, Purpose::Look) {
        let view = reachable.link.view();
        let Some(member) = view.member(&reachable.name) else { continue };
        // Each hub tells of what there works for its own accounts logged in
        // here: the same machine on two hubs has what both tell.
        let mut afoot: Option<Elsewhere> = None;
        for link in &links {
            let Some(there) =
                link.view().machines().find(|machine| machine.key == reachable.key).map(|m| m.name.clone())
            else {
                continue;
            };
            let Some(told) = told.entry(link.membership().id.clone()).or_insert_with(|| link.afoot()).get(&there)
            else {
                continue;
            };
            let merged = afoot.get_or_insert_with(Elsewhere::default);
            merged.seen.residents.extend(told.seen.residents.iter().map(|(id, now)| (id.clone(), now.clone())));
            merged.seen.jobs.extend(told.seen.jobs.iter().map(|(id, job)| (id.clone(), job.clone())));
            merged.busy = merged.busy.max(told.busy);
        }
        let afoot = afoot.as_ref();
        let reply = |afoot: &Elsewhere| WhoReply {
            machine: reachable.name.clone(),
            residents: afoot.seen.residents.values().cloned().collect(),
            jobs: afoot.seen.jobs.values().cloned().collect(),
            history: None,
            busy: afoot.busy,
        };
        let name = reachable.name.clone();
        let current = matches!(reachable.link.status(), Status::Online { .. });
        machines.push(match (member.online, afoot) {
            (false, afoot) => MachineWho::Offline {
                observation: None,
                since: member.since,
                // Nothing told of it, the hub started again since it left:
                // what the copies here have of it (§28.32).
                last: match afoot {
                    Some(afoot) => Some(Box::new(reply(afoot))),
                    None => fastctx_platform::roles::in_place(
                        "listing a machine's conversations from the copies here",
                        || crate::timeline::listed::of(node, &name),
                    )
                    .map(Box::new),
                },
                machine: name,
            },
            (true, Some(afoot)) => MachineWho::Answered { observation: None, reply: reply(afoot) },
            (true, None) if !current => MachineWho::NoAnswer {
                observation: None,
                machine: name,
                reason: "this computer is not connected to the hub now".to_string(),
            },
            (true, None) if !view.afoot => MachineWho::NoAnswer {
                observation: None,
                machine: name,
                reason: "the hub runs an older Fastctx, which does not pass on what is on each machine".to_string(),
            },
            (true, None) => MachineWho::NoAnswer {
                observation: None,
                machine: name,
                reason: "it runs an older Fastctx, which does not tell what is on it".to_string(),
            },
        });
    }
    machines.sort_by(|a, b| machine_of(a).cmp(machine_of(b)));
    machines
}

fn machine_of(who: &MachineWho) -> &MachineName {
    match who {
        MachineWho::Answered { reply, .. } => &reply.machine,
        MachineWho::Offline { machine, .. } | MachineWho::NoAnswer { machine, .. } => machine,
    }
}

/// This computer and, hub by hub, the machines its logins may work on, as
/// the views have them; what each machine is like as it said when it last
/// connected (`crate::facts`).
fn nodes(node: &Arc<Node>) -> NodesReply {
    let links = node.links();
    let workbench = crate::logins::workbench::shown(node, &links, &fastctx_types::access::Acting::Here, true);
    let mut hubs = Vec::new();
    for link in links {
        let view = link.view();
        // A view kept while the line to the hub is down still has the
        // machines, and says who was online then, not now.
        let current = matches!(link.status(), Status::Online { .. });
        let listed = link.last_view().is_some();
        let logins: Vec<fastctx_types::AccountName> =
            view.me().map(|me| me.logins.iter().cloned().collect()).unwrap_or_default();
        let mut machines = Vec::new();
        for machine in view.machines().filter(|machine| listed && !view.is_me(&machine.name)) {
            let rights: Vec<_> = logins
                .iter()
                .map(|account| (account.clone(), view.call_rights(&view.me, account, &machine.name)))
                .collect();
            let Some(account) = rights.iter().find(|(_, rights)| rights.hands).map(|(account, _)| account.clone())
            else {
                continue;
            };
            let facts = crate::facts::of(node, &link, machine, current.then_some(account));
            machines.push(NodeView {
                name: machine.name.clone(),
                written: node.written(&link, &machine.name).to_string(),
                online: current.then_some(machine.online),
                since: machine.since,
                through: machine.through.clone(),
                strain: machine.strain.filter(|_| current && machine.online),
                allows_direct: !machine.direct.is_empty(),
                path: Some(link.path_to(&machine.name)),
                facts,
                owner: machine.home.clone(),
                group: machine.group.clone(),
                rights,
                numbers: machine.numbers.filter(|_| current),
            });
        }
        // This computer is decided as any machine is: a locked account
        // logged in here may not work on it either. The user at this
        // computer's own screen is another matter, and is not this.
        let here =
            logins.iter().map(|account| (account.clone(), view.call_rights(&view.me, account, &view.me))).collect();
        hubs.push(fastctx_types::world::HubNodes {
            hub: link.membership().id.clone(),
            name: view.hub_name.clone(),
            link: link.state(),
            here,
            logins,
            home: view.me().and_then(|me| me.home.clone()),
            machines,
        });
    }
    NodesReply { machine: node.machine(), facts: Some(crate::world::facts(node)), hubs, workbench }
}
