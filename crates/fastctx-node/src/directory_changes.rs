//! Directory effects exclude presentation changes and coalesce full ledger refreshes.

use fastctx_platform::sync::Mutex;
use std::sync::Arc;

use fastctx_net::directory::View;
use fastctx_net::link::{Link, Status};
use tokio::sync::Notify;

use crate::Node;

#[derive(Default)]
pub(crate) struct Changes {
    state: Mutex<State>,
    wake: Notify,
}

#[derive(Default)]
struct State {
    view: Option<Arc<View>>,
    pending: bool,
    importing: bool,
    running: bool,
}

pub(crate) struct Effects {
    pub records: bool,
    pub holdings: bool,
    pub sharing_changed: bool,
}

fn shared(view: &View) -> bool {
    view.shares.iter().any(|share| share.machine == view.me)
}

impl Effects {
    // Mirror the inputs to the hub's shares::basis. Pending shares also
    // carry the revision a machine must acknowledge after clearing.
    fn between(view: &View, old: &View) -> Self {
        let mut fields = std::collections::BTreeSet::new();
        let mut holdings = false;
        macro_rules! compare {
            ($new:expr, $old:expr, $held:expr, $($field:ident),+) => {
                $(if $new.$field != $old.$field {
                    fields.insert(stringify!($field));
                    holdings |= $held;
                })+
            };
        }
        compare!(view, old, true, hub, me, asset_sync, assets_sealed);
        compare!(
            view,
            old,
            false,
            synced,
            forwarders,
            trial,
            hub_addresses,
            direct_links,
            lan_relays,
            assist_direct,
            background_rate,
            machine_notices,
            troubles,
            history_switch,
            project_deletions,
            tokens,
            hub_moves
        );
        let (now, was) = (&view.directory, &old.directory);
        compare!(now, was, true, projects, assists, acting);
        compare!(now, was, false, plans);
        if now.shares.len() != was.shares.len() {
            fields.insert("shares");
            holdings = true;
        }
        for (a, b) in now.shares.iter().zip(&was.shares) {
            if (&a.machine, &a.account, a.pending) != (&b.machine, &b.account, b.pending) {
                fields.insert("shares");
                holdings = true;
            }
        }
        if now.accounts.len() != was.accounts.len() {
            fields.insert("accounts");
            holdings = true;
        }
        for (a, b) in now.accounts.iter().zip(&was.accounts).filter(|(a, b)| a != b) {
            compare!(a, b, true, name, opened, level, locked);
            compare!(a, b, false, profile, collab, history, promotion);
        }
        if now.members.len() != was.members.len() {
            fields.insert("members");
            holdings = true;
        }
        for (a, b) in now.members.iter().zip(&was.members).filter(|(a, b)| a != b) {
            if a.name != b.name {
                fields.insert("members");
                holdings = true;
                continue;
            }
            compare!(a, b, true, was, key, kind, home, logins, managed);
            compare!(a, b, false, code, added, direct, relay, settled, group);
        }
        // Count a field once per view, even when many members changed.
        // Keep ignored route changes visible alongside actual refreshes.
        let records = view.records_changed(old);
        if records && fields.is_empty() {
            fields.insert("other");
        }
        for field in fields {
            fastctx_platform::readings::counter_of("replicas.directory", field).add(1);
        }
        Self { records, holdings, sharing_changed: shared(view) != shared(old) }
    }
}

impl Changes {
    /// Records the latest view, including when only its displayed fields changed.
    pub(crate) fn changed(&self, view: Arc<View>) -> Effects {
        let mut state = self.state.lock();
        let changed = match state.view.as_ref() {
            Some(previous) => Effects::between(&view, previous),
            None => {
                fastctx_platform::readings::counter_of("replicas.directory", "initial").add(1);
                Effects { records: true, holdings: true, sharing_changed: shared(&view) }
            }
        };
        let importing = view.history_switch
            && view.accounts.iter().any(|account| {
                account.history
                    && state.view.as_ref().is_none_or(|previous| {
                        !previous.history_switch || previous.account(&account.name).is_none_or(|old| !old.history)
                    })
            });
        state.importing |= importing;
        state.view = Some(view);
        changed
    }

    pub(crate) fn reconcile(self: &Arc<Self>, node: &Arc<Node>, link: Arc<Link>) {
        cleanup(node, &link);
        if std::mem::take(&mut self.state.lock().importing) {
            crate::history::import::schedule(node);
            crate::ledger::joined(node, link.hub());
        }
        crate::replicas::updates::schedule(node, link.hub(), crate::replicas::updates::Change::All("directory"));
        {
            let mut state = self.state.lock();
            state.pending = true;
            if state.running {
                self.wake.notify_one();
                return;
            }
            state.running = true;
        }
        let (changes, node) = (self.clone(), node.clone());
        fastctx_platform::lasting::spawn(move || {
            let (node, link, changes) = (node.clone(), link.clone(), changes.clone());
            async move {
                let mut again = crate::again::Again::default();
                let mut previous = None;
                loop {
                    let current = node.link_of(link.hub()).is_some_and(|current| Arc::ptr_eq(&current, &link));
                    {
                        let mut state = changes.state.lock();
                        if !state.pending || !current {
                            state.running = false;
                            return;
                        }
                        state.pending = false;
                    }
                    match crate::ledger::sync(&node, link.hub(), None).await {
                        Ok(()) => {
                            again = crate::again::Again::default();
                            previous = None;
                            cleanup(&node, &link);
                            node.shown_changed();
                        }
                        Err(error) => {
                            if previous.as_ref() != Some(&error) {
                                node.log.line(format_args!("taking the projects of this computer's accounts: {error}"));
                                previous = Some(error);
                            }
                            if !matches!(link.status(), Status::Online { .. }) {
                                changes.state.lock().running = false;
                                return;
                            }
                            changes.state.lock().pending = true;
                            tokio::select! {
                                () = tokio::time::sleep(again.next()) => {},
                                () = changes.wake.notified() => {},
                            }
                        }
                    }
                }
            }
        });
    }
}

/// A new revocation never waits for an older read or another conversation's
/// management gate. Ordinary ledger notifications retain their own worker too:
/// a failed full reconciliation cannot suppress a healthy project's update.
pub(crate) fn cleanup(node: &Arc<Node>, link: &Arc<Link>) {
    let (node, link) = (node.clone(), link.clone());
    fastctx_platform::task::spawn(async move {
        if let Err(error) = crate::replicas::publication::prune(&node).await {
            node.log.line(format_args!("withdrawing document replicas: {error}"));
        }
        if node.link_of(link.hub()).is_some_and(|current| Arc::ptr_eq(&current, &link)) {
            crate::ledger::letgo::let_go(&node, &link).await;
        }
    });
}
