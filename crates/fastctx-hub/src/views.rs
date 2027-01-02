//! Each member's view of the directory (`fastctx_net::directory::View`):
//! what it needs to act and to check what reaches it, and no more.
//!
//! A member sees itself; the accounts it may act for, the machines they may
//! use and the devices logged in to them; the accounts that may use it, and
//! the members that may act for those, which is whom calls to it come from;
//! the shares, assistance, acting and projects of all these accounts; the hub's
//! super administrator, whom every member is told of, since it may use them
//! all; whether each member it sees is online, since when, through which
//! machine, and how its lines go; and every machine that allows direct
//! connections, whatever its account, since a member whose own line is down
//! reaches the hub through one. A device logged in to the super
//! administrator's account sees the whole directory, what each online
//! machine's direct address may be chosen from, and the moves of the hub
//! (`crate::moving`), as the machine the hub moves to sees its move. Once
//! the hub was moved, every member is told where it reaches the hub now.
//!
//! A visitor's machines are its own (`world-network.md`, 一个中枢，几个账号):
//! the super administrator's view names them and whether they are online,
//! nothing of how they connect; an account one is shared with sees it as any
//! machine shared with it; nobody else's view has them. A member whose
//! release does not read visitors is sent them as members. Each member is
//! also told the tokens its accounts made that still let devices in, and
//! the super administrator's devices those of every account.

mod projection;
pub(crate) use projection::Projection;

use std::collections::{BTreeSet, HashMap};

use fastctx_net::authorization::Lookup;
use fastctx_net::directory::{Directory, Level, Member, Paths, Reach, View};
use fastctx_net::directory_index::{Index, Indexed, ordered};
use fastctx_types::{AccountName, MachineName};
use jiff::Timestamp;

/// Whether a member is connected, as the hub sees it.
#[derive(Clone)]
pub(crate) struct Presence {
    pub since: Option<Timestamp>,
    pub through: Option<String>,
    pub reach: Reach,
    pub paths: Option<Paths>,
    pub strain: Option<fastctx_types::health::Strain>,
    pub numbers: Option<fastctx_types::numbers::Numbers>,
}

pub(crate) trait Online {
    fn get(&self, name: &MachineName, key: &fastctx_net::sign::PublicKey) -> Option<Presence>;
    /// Last workbench and desktop capabilities, only for their owner.
    fn capabilities(&self, _member: &Member) -> (Option<bool>, Option<bool>) {
        (None, None)
    }
}
impl Online for HashMap<MachineName, Presence> {
    fn get(&self, name: &MachineName, _key: &fastctx_net::sign::PublicKey) -> Option<Presence> {
        HashMap::get(self, name).cloned()
    }
}
impl Online for crate::Hub {
    fn get(&self, name: &MachineName, key: &fastctx_net::sign::PublicKey) -> Option<Presence> {
        self.sessions().get(name).filter(|session| session.key == *key).map(crate::presence_of)
    }
    fn capabilities(&self, member: &Member) -> (Option<bool>, Option<bool>) {
        crate::workbench::of(self, member)
    }
}

/// `me`'s view of the directory; `trial`, the addresses the hub checks it
/// at for direct connections now, if it does.
pub(crate) fn view_for(
    hub: &crate::Hub,
    store: &crate::store::Snapshot,
    online: &impl Online,
    me: &MachineName,
    trial: Vec<std::net::SocketAddr>,
) -> Result<Projection, String> {
    view_for_in(hub, store, &store.indexed(), online, me, trial)
}

/// `me`'s view, the directory asked through `x`, its index: one index
/// makes the views of every member told of one change (`Hub::push_views`).
pub(crate) fn view_for_in(
    hub: &crate::Hub,
    store: &crate::store::Snapshot,
    x: &Indexed<'_>,
    online: &impl Online,
    me: &MachineName,
    trial: Vec<std::net::SocketAddr>,
) -> Result<Projection, String> {
    let _timing = hub.health.view.time();
    let all = &store.book.directory;
    let mine = x.acts_for(me);
    let users = users_in(x, me);
    let whole = mine.iter().any(|account| x.logged_in(me, account) && x.is_super(account));
    let mut directory = if whole { all.clone() } else { cut_in(x, me, &mine, &users) };
    directory.projects = projects_in(x, &mine, &users);
    // A downgraded executor cannot enforce Codex budgets. Also withhold
    // aliases of protected logins for the same account on that machine.
    if !hub.sessions().get(me).is_some_and(|s| s.codex_budgets) {
        let protected = directory
            .assists
            .iter()
            .filter(|a| a.machine == *me && a.agent.as_str() == "codex" && (a.share.is_some() || a.manages()))
            .map(|a| a.account.clone())
            .collect::<std::collections::BTreeSet<_>>();
        directory
            .assists
            .retain(|a| a.machine != *me || a.agent.as_str() != "codex" || !protected.contains(&a.account));
    }
    // Legacy hosts checked whether *any* local login allowed notes,
    // then read them for the conversation owner. On a mixed computer
    // suppress this projection only for that session. Other computers
    // still see each account's choice, as do current hosts.
    let ambiguous = x.member(me).filter(|m| m.logins.len() > 1).filter(|m| {
        m.logins.iter().any(|name| x.account(name).is_some_and(|account| hub.account_records.classic_hidden(account)))
            && hub.sessions().get(me).is_none_or(|session| !session.separate_notes)
    });
    // An account's own configuration goes whole only to the machines that
    // work for it; another is given what of it runs there, the super
    // administrator's own included.
    for account in &mut directory.accounts {
        if !mine.contains(&account.name) {
            let account = std::sync::Arc::make_mut(account);
            account.collab = None;
            account.history = false;
            account.profile = account.profile.as_ref().map(|profile| profile.located(|machine| x.same(machine, me)));
        } else if account.history
            && (ambiguous.is_some_and(|m| m.logins.contains(&account.name))
                || hub.account_records.classic_hidden(account))
        {
            std::sync::Arc::make_mut(account).history = false;
        }
    }
    // Its assets sealed, the hub carries nothing between machines (design
    // §28.41), and no view says where one may be reached directly: a link
    // between two lets go with the view, a release of before the seal's
    // own check among them, and none is dialed anew. How a machine reaches
    // the hub through another (`relay`, `through`, the forwarders) stays:
    // the machines are to come to the hub sealed.
    let sealed = hub.assets.sealed().is_some();
    // The machines this one is kept from linking with directly, a holder
    // having said an account's machines do not link with the machine that
    // assists it (`Assist::direct`): neither is told where the other is
    // reached, nor goes to the hub through it.
    let apart = Apart::of(x, me);
    let mut permissions = Vec::with_capacity(directory.members.len());
    for member in &mut directory.members {
        let others = member.name != *me && visitors_alone(x, &mine, member);
        let withheld = apart.is(member);
        // Where a machine may be reached is the super administrator's to
        // choose from, and the machine's own to know; a visitor's is its own.
        let reach = (whole && !others) || member.name == *me;
        let own = member.home.as_ref().is_some_and(|owner| mine.contains(owner));
        let rights = rights_of(x, &mine, &member.name);
        let desktop = sees_desktop(x, me, member);
        permissions.push(projection::Fields { reach, own, desktop, others, withheld, counters: counters(own, rights) });
        let member = std::sync::Arc::make_mut(member);
        present(store, online, member, reach, own, desktop, rights);
        if others {
            member.direct.clear();
            member.relay.clear();
            member.through = None;
            member.paths = None;
            member.group = None;
        }
        if sealed && member.name != *me {
            member.direct.clear();
        }
        if withheld {
            member.direct.clear();
            member.relay.clear();
            member.paths = None;
        } else if apart.any()
            && let Some(paths) = &mut member.paths
        {
            // What a machine says of its lines names where each is reached.
            paths.links.retain(|link| !x.member(&link.peer).is_some_and(|peer| apart.is(peer)));
        }
    }
    // A release that cannot read a visitor would lose its whole view to one.
    if !store.letters.get(me).is_some_and(|letters| letters.roles) {
        for account in &mut directory.accounts {
            if account.level == fastctx_net::directory::Level::Visitor {
                std::sync::Arc::make_mut(account).level = fastctx_net::directory::Level::Member;
            }
        }
    }
    let logged: BTreeSet<&AccountName> = x.member(me).map(|member| member.logins.iter().collect()).unwrap_or_default();
    let now = Timestamp::now();
    // The codes of the accounts it is logged in to; the super
    // administrator's devices see every account's, as it may revoke any.
    let every =
        logged.iter().any(|name| x.accounts_named(name).iter().any(|&at| all.accounts[at].level == Level::Super));
    let candidates = if every {
        (0..store.book.tokens.len()).collect()
    } else {
        ordered(logged.iter().flat_map(|account| store.tokens.get(*account).into_iter().flatten()).copied())
    };
    let tokens = candidates
        .into_iter()
        .map(|at| &store.book.tokens[at])
        .filter(|record| record.closed(now).is_none())
        .map(|record| fastctx_types::accounts::TokenSeen {
            key: record.key.to_string(),
            account: record.account.clone(),
            label: record.label.clone(),
            kind: record.kind,
            managed: record.managed,
            uses: record.uses,
            used: record.used_count(),
            expires: record.expires,
            way: record.way,
            name: record.name.clone(),
            made_by: Some(record.made_by.clone()),
            made_at: Some(record.made_at),
        })
        .collect();
    // Those that take direct connections forward for any machine; one that
    // relays, for its owner's own.
    let forwarders = ordered(x.direct().iter().chain(mine.iter().flat_map(|account| x.relaying(account))).copied())
        .into_iter()
        .map(|at| &all.members[at])
        .filter(|member| member.name != *me)
        // A visitor's machine is nobody else's to know of, nor to go through.
        .filter(|member| !visitors_alone(x, &mine, member))
        .filter(|member| !apart.is(member))
        .filter_map(|member| {
            let relays = member.home.as_ref().is_some_and(|owner| mine.contains(owner)) && !member.relay.is_empty();
            let at = if !member.direct.is_empty() {
                member.direct.clone()
            } else if relays {
                member.relay.clone()
            } else {
                return None;
            };
            Some(fastctx_net::dial::Forwarder { name: member.name.clone(), at })
        })
        .collect();
    let view = View {
        shared_records: true,
        ledger_parts: true,
        named_asks: true,
        project_memory: true,
        collaboration_tree: true,
        history_switch: true,
        call_details: true,
        machine_log: true,
        layers: true,
        managing: true,
        asset_sync: hub.assets.sync_version(),
        hub: store.hub.id.clone(),
        hub_name: store.hub.name.clone(),
        hub_machine: crate::hub_machine::current(hub, store)
            .filter(|machine| whole || mine.iter().any(|account| x.rights(account, machine).hands)),
        machine_notices: store.book.machine_log.notices(x, me).map_err(|e| e.to_string())?,
        troubles: hub.troubles.for_member(x, me),
        me: me.clone(),
        self_registration: store.hub.self_registration,
        asset_seal_at_start: store.hub.asset_seal_at_start,
        background_rate: store.hub.background_rate,
        paces: true,
        assets_sealed: hub.assets.sealed(),
        synced: hub.assets.standing.summaries_for(x, me),
        direct_links: true,
        assist_direct: true,
        assist_edits: true,
        login_transfer: true,
        codex_budgets: true,
        automatic_memory: true,
        memory_files: true,
        background_codex: true,
        codex_providers: true,
        memory_dream: true,
        task_handoff: true,
        plan_card_history: true,
        collect_output: true,
        // Its machines tell how their own work goes with each heartbeat
        // (`crate::strain`).
        health: true,
        trial,
        forwarders,
        moving: true,
        renames: true,
        afoot: true,
        forgets: true,
        purges: true,
        deletes_accounts_as_opened: true,
        managed: true,
        roles: true,
        groups: true,
        dissolves: true,
        deletes_projects: true,
        project_entry: true,
        deletes_project_conversations: true,
        project_deletions: crate::project_deletions::for_member(store, me),
        lan_relays: true,
        paced_intake: true,
        profiles: true,
        account_records: true,
        conversation_plans: true,
        history_deletion: true,
        plan_copies: true,
        skill_files: true,
        skill_tree: true,
        record_keys: true,
        goal_control: true,
        timeline_pages: true,
        file_changes: true,
        timeline_usage: true,
        computer_use: true,
        scratch_locations: true,
        goal_commands: true,
        goal_set: true,
        project_edits: true,
        storage: true,
        subagents: true,
        family_prompts: true,
        antigravity_preferences: true,
        collab_presets: true,
        versions: true,
        package_progress: true,
        due: true,
        uninstalls: true,
        checks: true,
        tokens,
        hub_addresses: crate::moving::addresses_for(store, me),
        hub_moves: crate::moving::requests::told(hub, store, me, whole),
        presence: 0,
        revision: 0,
        directory,
    };
    Ok(Projection::new(view, permissions, apart))
}

/// How `machine` is connected now as `reader`'s view has it, when the view
/// has it at all: the same as `view_for` puts in the whole view.
pub(crate) fn presence_for(
    store: &crate::store::Snapshot,
    x: &Indexed<'_>,
    online: &impl Online,
    reader: &MachineName,
    machine: &MachineName,
) -> Option<fastctx_net::directory::Presence> {
    let mine = x.acts_for(reader);
    let whole = mine.iter().any(|account| x.logged_in(reader, account) && x.is_super(account));
    let member = x.member(machine)?;
    if !whole && !sees_in(x, reader, &mine, &users_in(x, reader), member) {
        return None;
    }
    let others = member.name != *reader && visitors_alone(x, &mine, member);
    let reach = (whole && !others) || member.name == *reader;
    let own = member.home.as_ref().is_some_and(|owner| mine.contains(owner));
    let rights = rights_of(x, &mine, &member.name);
    let mut member = Member::clone(member);
    let desktop = sees_desktop(x, reader, &member);
    present(store, online, &mut member, reach, own, desktop, rights);
    if others {
        member.through = None;
        member.paths = None;
    }
    // Nor how its lines go, where it is kept from linking with the reader;
    // nor, of any machine's lines, the one with a machine that is
    // (`Assist::direct`): a line's word names where its other end is reached.
    let apart = Apart::of(x, reader);
    if apart.is(&member) {
        member.paths = None;
    } else if apart.any()
        && let Some(paths) = &mut member.paths
    {
        paths.links.retain(|link| !x.member(&link.peer).is_some_and(|peer| apart.is(peer)));
    }
    Some(fastctx_net::directory::Presence {
        online: member.online,
        since: member.since,
        through: member.through,
        reach: member.reach,
        paths: member.paths,
        strain: member.strain,
        workbench: member.workbench,
        desktop_target: member.desktop_target,
        numbers: member.numbers,
    })
}

/// The machines one machine is kept from linking with directly
/// (`Directory::direct_withheld`), found once for a view of it through the
/// index: the machines whose logins assist an account of its own with their
/// holder's word that the account's machines do not link with them, and the
/// accounts its own logins assist so.
#[derive(PartialEq, Eq)]
struct Apart {
    me: MachineName,
    home: Option<AccountName>,
    hosts: BTreeSet<MachineName>,
    guests: BTreeSet<AccountName>,
}

impl Apart {
    fn of(x: &Indexed<'_>, me: &MachineName) -> Self {
        let all = x.all;
        let now = Timestamp::now();
        let mut apart = Apart { me: me.clone(), home: None, hosts: BTreeSet::new(), guests: BTreeSet::new() };
        let Some(mine) = x.member(me) else { return apart };
        apart.home = mine.home.clone();
        let said = |assist: &fastctx_net::directory::Assist| {
            assist.direct == Some(false) && assist.live(now) && !all.is_super(&assist.account)
        };
        for &at in x.assists_by_machine(&mine.name) {
            if said(&all.assists[at]) {
                apart.guests.insert(all.assists[at].account.clone());
            }
        }
        for account in mine.home.iter().chain(&mine.logins) {
            for &at in x.assists_by_account(account) {
                if said(&all.assists[at]) {
                    apart.hosts.insert(all.canonical(&all.assists[at].machine).clone());
                }
            }
        }
        apart
    }

    /// Whether it is kept from linking with any machine at all.
    fn any(&self) -> bool {
        !(self.hosts.is_empty() && self.guests.is_empty())
    }

    /// Whether it is kept from linking with `member`: never with itself,
    /// nor with another machine of its own owner.
    fn is(&self, member: &Member) -> bool {
        if !self.any() || member.name == self.me || (member.home.is_some() && member.home == self.home) {
            return false;
        }
        self.hosts.contains(&member.name)
            || member.home.as_ref().is_some_and(|home| self.guests.contains(home))
            || member.logins.iter().any(|account| self.guests.contains(account))
    }
}

/// Whether `member` is a visitor's machine that none of `mine` owns or is
/// shared: how it connects is told to no one acting for them.
fn visitors_alone(x: &Indexed<'_>, mine: &BTreeSet<AccountName>, member: &Member) -> bool {
    member.home.as_ref().is_some_and(|owner| {
        x.is_visitor(owner) && !mine.contains(owner) && !mine.iter().any(|account| x.is_shared(account, &member.name))
    })
}

/// The accounts that may use `me` or are logged in on it.
#[allow(dead_code, reason = "the authorization oracle's entry; the hub asks `users_in`")]
fn users_of(all: &Directory, me: &MachineName) -> BTreeSet<AccountName> {
    let index = Index::new(all);
    users_in(&Indexed::new(all, &index), me)
}

/// The accounts that may use `me` or are logged in on it, found among
/// those its record names and the super administrators: no other may.
pub(crate) fn users_in(x: &Indexed<'_>, me: &MachineName) -> BTreeSet<AccountName> {
    let all = x.all;
    let mut named: Vec<&AccountName> = x.supers().iter().map(|&at| &all.accounts[at].name).collect();
    if let Some(member) = x.member(me) {
        named.extend(member.home.iter());
        named.extend(member.logins.iter());
        named.extend(x.shares_by_machine(&member.name).iter().map(|&at| &all.shares[at].account));
        named.extend(x.assists_by_machine(&member.name).iter().map(|&at| &all.assists[at].account));
    }
    named
        .into_iter()
        .filter(|account| !x.accounts_named(account).is_empty())
        .filter(|account| x.rights(account, me).any() || x.logged_in(me, account))
        .cloned()
        .collect()
}

/// Whether `me`, acting for `mine` and used by `users`, sees `member`.
#[allow(dead_code, reason = "the authorization oracle's entry; the hub asks `sees_in`")]
fn sees(
    all: &Directory,
    me: &MachineName,
    mine: &BTreeSet<AccountName>,
    users: &BTreeSet<AccountName>,
    member: &Member,
) -> bool {
    let index = Index::new(all);
    sees_in(&Indexed::new(all, &index), me, mine, users, member)
}

pub(crate) fn sees_in(
    x: &Indexed<'_>,
    me: &MachineName,
    mine: &BTreeSet<AccountName>,
    users: &BTreeSet<AccountName>,
    member: &Member,
) -> bool {
    member.name == *me
        || mine.iter().any(|account| x.rights(account, &member.name).any() || member.logins.contains(account))
        || users.iter().any(|account| x.may_act_for(account, &member.name))
}

#[allow(dead_code, reason = "the authorization oracle's entry; the hub asks `cut_in`")]
fn cut(all: &Directory, me: &MachineName, mine: &BTreeSet<AccountName>) -> Directory {
    let index = Index::new(all);
    let x = Indexed::new(all, &index);
    let users = users_in(&x, me);
    cut_in(&x, me, mine, &users)
}

/// `me`'s cut of the directory, acting for `mine` and used by `users`.
/// What it may see is found from what its accounts are named in, each
/// then judged as a scan of everything would judge it, and kept in the
/// directory's order.
fn cut_in(x: &Indexed<'_>, me: &MachineName, mine: &BTreeSet<AccountName>, users: &BTreeSet<AccountName>) -> Directory {
    let all = x.all;
    let accounts: BTreeSet<AccountName> = mine.union(users).cloned().collect();
    // A super administrator's account may see any machine.
    let every =
        mine.iter().any(|account| x.accounts_named(account).iter().any(|&at| all.accounts[at].level == Level::Super));
    let candidates = if every {
        (0..all.members.len()).collect()
    } else {
        let mut at: Vec<usize> = x.named(me).to_vec();
        for account in mine {
            at.extend(x.owned(account));
            at.extend(x.logged(account));
            for &share in x.shares_by_account(account) {
                at.extend(x.naming(&all.shares[share].machine));
            }
            for &assist in x.assists_by_account(account) {
                at.extend(x.naming(&all.assists[assist].machine));
            }
        }
        for account in users {
            at.extend(x.logged(account));
            for &acting in x.acting_by_account(account) {
                if x.may_act_for(account, &all.acting[acting].machine) {
                    at.extend(x.naming(&all.acting[acting].machine));
                }
            }
        }
        ordered(at)
    };
    let members: Vec<std::sync::Arc<Member>> = candidates
        .into_iter()
        .map(|at| &all.members[at])
        .filter(|member| sees_in(x, me, mine, users, member))
        .cloned()
        .collect();
    let seen: BTreeSet<&MachineName> = members.iter().map(|member| &member.name).collect();
    // What concerns this member: given to the accounts it sees, of itself,
    // or of a machine one of its accounts holds (whole-machine sharing).
    let concerns = |account: &AccountName, machine: &MachineName| {
        accounts.contains(account) || machine == me || mine.iter().any(|account| x.holds(account, machine))
    };
    // The names, now and before, of the machines its accounts may hold.
    let mut held: Vec<&MachineName> = Vec::new();
    for account in mine {
        let shared = x.shares_by_account(account).iter().flat_map(|&share| x.naming(&all.shares[share].machine));
        for at in x.owned(account).iter().copied().chain(shared) {
            let member = &all.members[at];
            held.push(&member.name);
            held.extend(member.was.iter());
        }
    }
    let shares: Vec<_> = ordered(
        accounts
            .iter()
            .flat_map(|account| x.shares_by_account(account))
            .chain(x.shares_by_machine(me))
            .chain(held.iter().flat_map(|name| x.shares_by_machine(name)))
            .copied(),
    )
    .into_iter()
    .map(|at| &all.shares[at])
    .filter(|share| concerns(&share.account, &share.machine))
    .cloned()
    .collect();
    // Everyone a login assists, where an account logged in here manages the
    // login with its owner, while it does: it sets their shares
    // (`usage-assist-limits` 2026-11-19). A machine that merely acts for the
    // account is told none of them.
    let now = jiff::Timestamp::now();
    let managed: BTreeSet<usize> = mine
        .iter()
        .filter(|account| x.logged_in(me, account))
        .flat_map(|account| x.assists_by_account(account))
        .map(|&at| &all.assists[at])
        .filter(|own| own.manages() && own.live(now))
        .flat_map(|own| {
            x.assists_by_machine(&own.machine)
                .iter()
                .copied()
                .filter(move |&at| all.assists[at].is(&own.agent, own.home.as_deref()))
        })
        .collect();
    let assists: Vec<_> = ordered(
        accounts
            .iter()
            .flat_map(|account| x.assists_by_account(account))
            .chain(x.assists_by_machine(me))
            .chain(held.iter().flat_map(|name| x.assists_by_machine(name)))
            .chain(&managed)
            .copied(),
    )
    .into_iter()
    .filter(|at| managed.contains(at) || concerns(&all.assists[*at].account, &all.assists[*at].machine))
    .map(|at| &all.assists[at])
    .cloned()
    .collect();
    let named: BTreeSet<&AccountName> = accounts
        .iter()
        .chain(shares.iter().map(|share| &share.account))
        .chain(assists.iter().map(|assist| &assist.account))
        .chain(x.super_account().map(|account| &account.name))
        .collect();
    Directory {
        accounts: ordered(named.iter().flat_map(|name| x.accounts_named(name)).copied())
            .into_iter()
            .map(|at| all.accounts[at].clone())
            .collect(),
        shares,
        assists,
        plans: ordered(seen.iter().flat_map(|name| x.plans_by_machine(name)).copied())
            .into_iter()
            .map(|at| all.plans[at].clone())
            .collect(),
        acting: ordered(accounts.iter().flat_map(|account| x.acting_by_account(account)).copied())
            .into_iter()
            .map(|at| &all.acting[at])
            // A use kept from an ended assistance acts for no one, and no
            // member is told of it until the assistance is given again.
            .filter(|acting| seen.contains(&acting.machine) && x.may_act_for(&acting.account, &acting.machine))
            .cloned()
            .collect(),
        projects: Vec::new(),
        members,
    }
}

/// The projects of the accounts `me` acts for or that may work on it: what
/// it checks a call naming a project against. The super administrator's
/// machine gets no others; and of these, its people are shown only their
/// own accounts' (`world-network.md`, 项目也照同一个规矩).
#[allow(dead_code, reason = "the authorization oracle's entry; the hub asks `projects_in`")]
fn projects_for(
    all: &Directory,
    me: &MachineName,
    mine: &BTreeSet<AccountName>,
) -> Vec<std::sync::Arc<fastctx_net::directory::Project>> {
    let index = Index::new(all);
    let x = Indexed::new(all, &index);
    let users = users_in(&x, me);
    projects_in(&x, mine, &users)
}

fn projects_in(
    x: &Indexed<'_>,
    mine: &BTreeSet<AccountName>,
    users: &BTreeSet<AccountName>,
) -> Vec<std::sync::Arc<fastctx_net::directory::Project>> {
    ordered(mine.iter().chain(users).flat_map(|account| x.projects_by_account(account)).copied())
        .into_iter()
        .map(|at| x.all.projects[at].clone())
        .collect()
}

/// What the accounts a machine acts for may do with `machine`, together:
/// which of its numbers that machine's views are told (`present`).
fn rights_of(x: &Indexed<'_>, mine: &BTreeSet<AccountName>, machine: &MachineName) -> fastctx_types::access::Rights {
    let mut rights = fastctx_types::access::Rights::default();
    for account in mine {
        let of = x.rights(account, machine);
        rights.hands |= of.hands;
        rights.agents |= of.agents;
    }
    rights
}

/// Determines which answer counters may reach the reader, even for zero
/// or absent values. A removed counter must still invalidate a cached answer.
pub(super) fn number_rights(x: &Indexed<'_>, reader: &MachineName, member: &Member) -> fastctx_types::access::Rights {
    let mine = x.acts_for(reader);
    let own = member.home.as_ref().is_some_and(|owner| mine.contains(owner));
    counters(own, rights_of(x, &mine, &member.name))
}

fn counters(own: bool, mut rights: fastctx_types::access::Rights) -> fastctx_types::access::Rights {
    rights.agents |= own;
    rights.hands |= own;
    rights
}

pub(super) fn visible_numbers(
    rights: fastctx_types::access::Rights,
    mut told: fastctx_types::numbers::Numbers,
) -> Option<fastctx_types::numbers::Numbers> {
    told.logins = told.logins.filter(|_| rights.agents);
    told.book = told.book.filter(|_| rights.hands);
    told.updates = told.updates.filter(|_| rights.hands);
    told.sentinels = told.sentinels.filter(|_| rights.hands);
    (!told.is_empty()).then_some(told)
}

/// Acting for someone through assistance does not expose their desktops.
fn sees_desktop(x: &Indexed<'_>, reader: &MachineName, member: &Member) -> bool {
    !member.managed
        && member.kind.is_computer()
        && member.home.as_ref().is_some_and(|owner| member.logins.contains(owner) && x.logged_in(reader, owner))
}

/// `member` as it is connected now; `own`, whether the view is its owner's,
/// who alone is told how its logins stand; `rights`, what the view's reader
/// may do with it, which of its numbers it is told by (codex-8cc17361): how
/// its logins stand to one that may use them, how its book, its updates and
/// the sentinels it is home to stand to one that may work there.
fn present(
    store: &crate::store::Snapshot,
    online: &impl Online,
    member: &mut Member,
    reach: bool,
    own: bool,
    desktop: bool,
    rights: fastctx_types::access::Rights,
) {
    member.settled = store.letters.get(&member.name).and_then(|letters| letters.settled);
    let (workbench, target) = if own { online.capabilities(member) } else { (None, None) };
    member.workbench = workbench;
    member.desktop_target = target.filter(|_| desktop);
    match online.get(&member.name, &member.key) {
        Some(presence) => {
            member.online = true;
            member.since = presence.since;
            member.through = presence.through.clone();
            member.reach = (reach && member.kind.is_computer()).then(|| presence.reach.clone());
            member.paths = presence.paths.clone();
            member.strain = presence.strain;
            member.numbers = presence.numbers.and_then(|told| visible_numbers(counters(own, rights), told));
        }
        None => {
            member.online = false;
            member.since = store.letters.get(&member.name).and_then(|letters| letters.last_seen);
            member.through = None;
            member.reach = None;
            member.paths = None;
            member.strain = None;
            member.numbers = None;
        }
    }
}

#[cfg(test)]
mod managing_drill;
#[cfg(test)]
mod scale_drill;
