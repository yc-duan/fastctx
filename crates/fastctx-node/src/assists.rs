//! A session on a login assisting another account works for the accounts
//! it assists (`world-network.md`, 共享机器与智能体协助), and takes a new
//! turn only while one of them may still use that login here and every
//! account charged for the turn is within its allowance (`usage`). When the assistance is
//! ended or reaches its deadline, the turn already running goes on, which
//! the owner sees and may stop (收回立刻生效); nothing starts another:
//! words, a colleague's answer or a queued message for it stay kept, and go
//! in with whatever is next handed to it once the login assists them again,
//! or their allowance has room again.

use fastctx_types::access::Acting;
use fastctx_types::ipc::Failure;
use fastctx_types::residents::About;

use crate::Node;

pub(crate) mod host;

/// Whether a session here working for `acting` assists another account
/// with one of this computer's logins: the accounts it works for may not
/// work here themselves. While a hub has not given this connection its
/// view yet, it is taken to, which keeps the owner's own (their
/// instructions, their memory) from it for the moment; what is recorded or
/// routed by it asks `assisting_known`.
pub(crate) fn assisting(node: &Node, acting: &Acting) -> bool {
    node.works_here(acting).is_err()
}

/// Whether a session for `acting` assists another account, as its hubs now
/// say; an error while one has not given this connection its view yet.
pub(crate) fn assisting_known(node: &Node, acting: &Acting) -> Result<bool, Failure> {
    node.may_work_here(acting).map(|works| !works)
}

/// Whether a session here working for `acting` works only for this
/// computer's own logins. What a host keeps across a login's sessions, such
/// as Claude Code's memory of the folder they work in or Codex's memories,
/// is shared by every session of the login: it is kept only for these, and
/// never carried from one account's conversations into another's, as when a
/// machine shared whole runs another account's (`world-network.md`).
pub(crate) fn own_accounts(node: &Node, acting: &Acting) -> bool {
    let Acting::Accounts { accounts } = acting else { return true };
    accounts.iter().all(|account| {
        node.link_of(&account.hub)
            .is_some_and(|link| link.view().me().is_some_and(|me| me.logins.contains(&account.account)))
    })
}

/// Using an assisted login for the first time changes the directory while
/// the opening call is in flight. Retry only the identity check that ran
/// before any session was created, never an action or a denied grant.
pub(crate) async fn preparing<T, F>(node: &Node, acting: &Acting, check: F) -> Result<T, Failure>
where
    T: Send + 'static,
    F: Fn() -> Result<T, Failure> + Send + 'static,
{
    let (result, check) = fastctx_platform::task::blocking(move || (check(), check)).await;
    if result.as_ref().is_err_and(crate::authorization::view_pending)
        && let Acting::Accounts { accounts } = acting
    {
        let links: Vec<_> = accounts.iter().filter_map(|a| node.link_of(&a.hub)).collect();
        futures_util::future::join_all(links.iter().map(|l| l.await_publication())).await;
        return fastctx_platform::task::blocking(check).await;
    }
    result
}

/// Whom a session the World starts here for `acting`, in `agent`'s login
/// `home`, is born working for, and by what right (`About::born_as`), as
/// this machine's hubs say now: each account, which account of its name it
/// is, and the assistance it works by where it does not hold the machine
/// (design-forget-account-v2.md F0). The account that owns this computer is
/// read as its hub last said while the hub has not said again, as a session
/// working for it is let work here meanwhile (`authorization`), so its own
/// work is not held up; another whose hub has not said yet, or that may no
/// longer use the login here, is refused: nothing is born for it, as a call
/// from it would be refused (`admission`). The assistance is the one the hub
/// gave: one from a hub from before grants has none, worked by all the same.
pub(crate) fn born_as(
    node: &Node,
    acting: &Acting,
    agent: &fastctx_types::AgentName,
    home: Option<&std::path::Path>,
) -> Result<Vec<fastctx_types::residents::BornAs>, Failure> {
    let Acting::Accounts { accounts } = acting else { return Ok(Vec::new()) };
    accounts
        .iter()
        .map(|account| {
            let link = node.link_of(&account.hub).ok_or_else(|| {
                Failure::from(fastctx_types::authorization::Denial::new(
                    fastctx_types::authorization::DenialReason::ViewUnavailable,
                    "the account it works for is no longer connected; it waits for authority",
                ))
            })?;
            let view = match crate::authorization::current_view(&link) {
                Ok(view) => view,
                Err(_) if link.view().me().is_some_and(|me| me.home.as_ref() == Some(&account.account)) => link.view(),
                Err(failure) => return Err(failure),
            };
            born_by(node, &view, &account.hub, &account.account, agent, home)
        })
        .collect()
}

/// What `account` of `hub` is born as here in `agent`'s login `home`, as
/// `view` says (`born_as`): read by the door as it lets a call to open one
/// in, from the very view it lets it in by, as by `born_as` as it is born.
pub(crate) fn born_by(
    node: &Node,
    view: &fastctx_net::directory::Directory,
    hub: &fastctx_types::access::HubId,
    account: &fastctx_types::AccountName,
    agent: &fastctx_types::AgentName,
    home: Option<&std::path::Path>,
) -> Result<fastctx_types::residents::BornAs, Failure> {
    let here = node.machine();
    let generation = view
        .account(account)
        .ok_or_else(|| Failure::refused(format!("there is no account {account} on its hub")))?
        .opened;
    let (assisted, grant) = if view.rights(account, &here).hands {
        (false, None)
    } else if agent.as_str() == crate::antigravity::HOST {
        // Antigravity's logins assist no one: they work for those who may
        // work on their machine alone.
        return Err(Failure::refused(format!(
            "an Antigravity login on {here} works only for those who may work on {here}; it assists no other account"
        )));
    } else {
        let may = crate::homes::may_use_login(node, view, account, &here, agent, home)?;
        match crate::homes::assistance(node, view, account, &here, agent, home)? {
            Some(assist) if may => (true, assist.grant),
            _ => {
                let login = home.map_or_else(|| "default".to_string(), |home| home.display().to_string());
                return Err(Failure::refused(format!(
                    "the {agent} login {login} on {here} does not assist the account {account}"
                )));
            }
        }
    };
    Ok(fastctx_types::residents::BornAs { hub: hub.clone(), account: account.clone(), generation, assisted, grant })
}

/// That a session about to be started or forked here is still born by the
/// right it was born by, `born_as`, read again as late as can be before the
/// host is asked anything (codex-87c8bbd9): an error otherwise, the denial
/// of a hub that has not said again where that is why.
pub(crate) fn still_born_as(
    node: &Node,
    acting: &Acting,
    agent: &fastctx_types::AgentName,
    home: Option<&std::path::Path>,
    born: &[fastctx_types::residents::BornAs],
) -> Result<(), Failure> {
    if born_as(node, acting, agent, home)? != born {
        return Err(Failure::refused(
            "the right it was opened by no longer stands: the assistance or the account it was opened under has changed since",
        ));
    }
    // Nor is one made for a subject whose use of the login is paused.
    if let Some(said) = crate::risk::born_refusal(node, acting, agent, home, born) {
        return Err(Failure::not_run(said));
    }
    Ok(())
}

/// `still_born_as` as a host's last question before it is asked to make a
/// thread or fork (`Still`).
pub(crate) fn still(
    node: &std::sync::Arc<Node>,
    acting: &Acting,
    agent: &fastctx_types::AgentName,
    home: Option<&std::path::Path>,
    born: &[fastctx_types::residents::BornAs],
) -> Still {
    Still {
        node: node.clone(),
        acting: acting.clone(),
        agent: agent.clone(),
        home: home.map(std::path::Path::to_path_buf),
        born: born.to_vec(),
        refused: Default::default(),
    }
}

/// What a host asks last before it is asked to make a thread or fork
/// (`ask`): whether the session is still born by the right it was born by.
/// What it refused is kept whole, its kind with it, for the failure the
/// host's words come back as (`failure`; codex-87c8bbd9).
pub(crate) struct Still {
    node: std::sync::Arc<Node>,
    acting: Acting,
    agent: fastctx_types::AgentName,
    home: Option<std::path::PathBuf>,
    born: Vec<fastctx_types::residents::BornAs>,
    refused: std::sync::Arc<fastctx_platform::sync::Mutex<Option<Failure>>>,
}

impl Still {
    /// The question, as the host asks it.
    pub(crate) fn ask(&self) -> impl Fn() -> Result<(), String> + Send + Sync + use<> {
        let (node, acting, agent, home, born, refused) = (
            self.node.clone(),
            self.acting.clone(),
            self.agent.clone(),
            self.home.clone(),
            self.born.clone(),
            self.refused.clone(),
        );
        move || {
            still_born_as(&node, &acting, &agent, home.as_deref(), &born).map_err(|failure| {
                let message = failure.message.clone();
                *refused.lock() = Some(failure);
                message
            })
        }
    }

    /// What this refused, whole, where that is why the host asked nothing.
    pub(crate) fn refused(&self) -> Option<Failure> {
        self.refused.lock().take()
    }

    /// The failure the host's `error` stands for: what this refused, where
    /// it did; else the host's own.
    pub(crate) fn failure(&self, error: impl Into<String>) -> Failure {
        self.refused().unwrap_or_else(|| Failure::new(error.into()))
    }
}

/// Whether a session born here, its first session not yet started, may be
/// started now (codex-87c8bbd9): each account it was born working for is
/// still the account of its name it was born for, and may use its login
/// here, by whatever right (an assistance ended and given again is right
/// enough: what it was born as stays what it was born as), but not by an
/// assistance where it was born holding the machine: its host was made not
/// kept apart, which an assistance asks for (codex-87c8bbd9); nor, by an
/// assistance, where its host was made not kept apart, `isolated` saying how
/// its host was made where that is decided already: what it was born as does
/// not say so of a host made before its right changed (codex-87c8bbd9's
/// seventh look). An error otherwise, the denial of a hub that has not said
/// again where that is why.
pub(crate) fn may_still_start(node: &Node, about: &About, isolated: Option<bool>) -> Result<(), Failure> {
    // Sealed, or its work stopped, meanwhile: it starts no host ever again.
    if let Err(refusal) = node.residents.active(&about.id)
        && refusal.is_refused()
    {
        return Err(refusal);
    }
    born_still(node, about, isolated)?;
    // A paused subject's conversation starts no host on its login: what is
    // for it waits until the pause is let go.
    if let Some(said) = crate::risk::refusal(node, about) {
        return Err(Failure::not_run(said));
    }
    Ok(())
}

/// `may_still_start`, a pause aside: what refuses it for good.
fn born_still(node: &Node, about: &About, isolated: Option<bool>) -> Result<(), Failure> {
    let Some(born) = &about.born_as else { return Ok(()) };
    // Nor where an assistance it was born by was closed here for good: what
    // was born by it is being deleted (`purges`).
    if crate::purges::closed(node, born) {
        return Err(Failure::refused(
            "the assistance it was opened by was ended for good, and what was born by it is being deleted",
        ));
    }
    let now = born_as(node, &about.acting, &about.host.agent, about.home.as_deref())?;
    for was in born {
        let Some(is) =
            now.iter().find(|is| is.hub == was.hub && is.account == was.account && is.generation == was.generation)
        else {
            return Err(Failure::refused(format!(
                "the account {} it was opened for is no longer the account of that name",
                was.account
            )));
        };
        if is.assisted && !was.assisted {
            return Err(Failure::refused(format!(
                "the account {} no longer holds this machine, only an assistance of its login, and the session was opened not kept apart",
                was.account
            )));
        }
        if is.assisted && isolated == Some(false) {
            return Err(Failure::refused(format!(
                "the account {} holds this machine no longer, only an assistance of its login, and the session's host was made not kept apart",
                was.account
            )));
        }
    }
    Ok(())
}

/// A session born working by an assistance is born in a login it knows by
/// its id, or not at all: what it was born under is what ending the
/// assistance takes away (design-forget-account-v2.md F0, codex-d1962125).
pub(crate) fn evidenced(
    born_as: &[fastctx_types::residents::BornAs],
    login: Option<&fastctx_types::logins::LoginId>,
) -> Result<(), Failure> {
    if login.is_none() && born_as.iter().any(|born| born.assisted) {
        return Err(Failure::new(
            "the login it would be born in could not be given its id (the node's log says why), and a session working by an assistance is born only in a login known by its id",
        ));
    }
    Ok(())
}

/// Whether this account may still use the conversation's login, without applying usage limits.
pub(crate) fn permitted(
    node: &Node,
    about: &About,
    account: &fastctx_types::access::HubAccount,
) -> Result<(), Failure> {
    permitted_login(node, &about.host.agent, about.home.as_deref(), account)
}

/// Whether this account may still use the login `home` of `agent` (its
/// default one where none) on this machine, without applying usage limits.
pub(crate) fn permitted_login(
    node: &Node,
    agent: &fastctx_types::AgentName,
    home: Option<&std::path::Path>,
    account: &fastctx_types::access::HubAccount,
) -> Result<(), Failure> {
    let link = node.link_of(&account.hub).ok_or_else(|| {
        Failure::from(fastctx_types::authorization::Denial::new(
            fastctx_types::authorization::DenialReason::ViewUnavailable,
            "the conversation's account is no longer connected; its words wait for authority",
        ))
    })?;
    let view = crate::authorization::current_view(&link)?;
    // The login as the directory writes it: a default directory written out
    // and one left unwritten are the same login (`crate::homes::assistance`).
    let home = crate::homes::assistance(node, &view, &account.account, &view.me, agent, home)?
        .map_or_else(|| home.map(std::path::Path::to_path_buf), |assist| assist.home.clone());
    view.authorize(
        &account.account,
        fastctx_net::authorization::Action::Login { machine: &view.me, agent: Some(agent), home: home.as_deref() },
    )
    .map_err(Failure::from)
}

/// Whether the session may start a turn under current account authority and usage allowances.
pub(crate) async fn may_turn(
    node: &std::sync::Arc<Node>,
    id: &fastctx_types::ResidentId,
    about: &About,
) -> Result<(), Failure> {
    admit_turn(node, id, about).await.map_err(|error| error.failure)
}

pub(crate) async fn admit_turn(
    node: &std::sync::Arc<Node>,
    id: &fastctx_types::ResidentId,
    about: &About,
) -> Result<(), TurnRefusal> {
    let (node, id, about) = (node.clone(), id.clone(), about.clone());
    fastctx_platform::task::spawn_blocking(move || check_turn(&node, &id, &about))
        .await
        .map_err(|error| TurnRefusal::from(Failure::new(error.to_string())))?
}

pub(crate) struct TurnRefusal {
    pub failure: Failure,
    pub permanent: bool,
}

impl From<Failure> for TurnRefusal {
    fn from(failure: Failure) -> Self {
        Self { failure, permanent: false }
    }
}

/// Only immutable birth properties justify abandoning an unsubmitted input.
pub(crate) fn check_turn(node: &Node, id: &fastctx_types::ResidentId, about: &About) -> Result<(), TurnRefusal> {
    // A sealed conversation never starts a turn again, nor one whose work
    // stopped for good.
    if node.residents.sealed(id).is_some() {
        return Err(TurnRefusal { failure: crate::residents::sealed_refusal(id), permanent: true });
    }
    if node.residents.stopped(id).is_some() {
        return Err(TurnRefusal { failure: crate::residents::stopped_refusal(id), permanent: true });
    }
    let checked = check_allowed(node, id, about);
    // One paused subject it works for holds it, and what is for it waits;
    // what may never start a turn here is refused as ever.
    match checked {
        Err(refusal) if refusal.permanent => Err(refusal),
        checked => match crate::risk::refusal(node, about) {
            Some(said) => Err(Failure::not_run(said).into()),
            None => checked,
        },
    }
}

/// `check_turn`, a pause aside.
fn check_allowed(node: &Node, id: &fastctx_types::ResidentId, about: &About) -> Result<(), TurnRefusal> {
    if let Acting::Accounts { accounts } = &about.acting {
        let Some((first, others)) = accounts.split_first() else {
            return Err(crate::authorization::no_subject().into());
        };
        let mut permission = permitted(node, about, first);
        for account in others {
            if permission.is_ok() {
                break;
            }
            permission = permitted(node, about, account);
        }
        permission?;
        if assisting_known(node, &about.acting)? && host::assisted(node, id)? != Some(true) {
            return Err(TurnRefusal { failure: host::legacy(), permanent: true });
        }
    } else if about.host.agent.as_str() != "claude" {
        return Ok(());
    }
    let options = crate::session_options::read(node, id)?;
    let model = options.model.as_deref().or(about.model.as_deref());
    if let Some((account, limit)) = crate::usage::turn_limit(node, about, model)
        && (account.is_some() || limit.applies(model))
    {
        return Err(Failure::not_run(limit.said(account.as_ref())).into());
    }
    Ok(())
}
