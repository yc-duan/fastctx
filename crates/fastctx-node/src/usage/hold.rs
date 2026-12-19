//! Publishes request holds and stops affected main turns outside report locks.
mod policy;

use super::allowance::UsedUp;
use super::assessment::Restrictions;
use crate::Node;
use fastctx_types::ResidentId;
use fastctx_types::access::Acting;
use fastctx_types::residents::About;
use fastctx_types::session::{Health, HealthKind};
use jiff::Timestamp;
use serde_json::json;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

/// What a hold with no end says it lasts until: a mod of a release before
/// beta.9 lets a hold with no end through, every release reads this as far
/// off.
const FOREVER: &str = "9999-12-31T23:59:59.999Z";

/// How soon a hold that could not be published everywhere is tried again.
const AGAIN: jiff::SignedDuration = jiff::SignedDuration::from_secs(5);

/// Publishes the conversation's hold in the exchange directory of every
/// Claude session it has had, or takes it away where nothing holds it: an
/// error where any of them could not be read or written.
fn publish(
    node: &Node,
    id: &ResidentId,
    about: &About,
    restriction: Option<&(Option<fastctx_types::access::HubAccount>, UsedUp)>,
    aliases: &mut Option<crate::claude::ExchangeBatch>,
) -> std::io::Result<()> {
    if about.host.agent.as_str() != "claude" {
        return Ok(());
    }
    let (mut directories, problem) = aliases.get_or_insert_with(|| crate::claude::ExchangeBatch::read(node)).get(id);
    if let Some(session) = &about.session {
        let current = fastctx_hosts::claude::exchange::sessions(node.world.path()).join(session);
        if !directories.contains(&current) {
            directories.push(current);
        }
    }
    let desired = restriction.map(|(account, used)| {
        let until = used.expires().map_or_else(|| json!(FOREVER), |until| json!(until));
        json!({"until": until, "said": used.said(account.as_ref()), "models": if used.fable() { Some(["fable"]) } else { None }})
    });
    let bytes = desired.map(|value| serde_json::to_vec(&value)).transpose().map_err(std::io::Error::other)?;
    let mut failed = None;
    for directory in directories {
        // One gone is nothing to hold; one that cannot be looked at is told.
        match fastctx_platform::disk::metadata(&directory) {
            Ok(metadata) if metadata.is_dir() => {}
            Ok(_) => continue,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                failed = Some(error);
                continue;
            }
        }
        let path = directory.join("hold.json");
        let done = match &bytes {
            Some(bytes) if fastctx_platform::disk::read(&path).ok().as_ref() != Some(bytes) => {
                fastctx_platform::publish(&path, bytes, fastctx_platform::Permissions::Private)
            }
            Some(_) => Ok(()),
            None => match fastctx_platform::disk::remove_file(path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            },
        };
        if let Err(error) = done {
            failed = Some(error);
        }
    }
    match (failed, problem) {
        (Some(error), _) => Err(error),
        (None, Some(problem)) => Err(std::io::Error::other(problem)),
        (None, None) => Ok(()),
    }
}

/// Checks the conversations that work for accounts in `login`, or in every
/// login, each login under its own lock (`world-usage.md`, 守线): only they
/// can be held, and one login's check waits for no other's.
pub(super) fn refresh(node: &Arc<Node>, login: Option<(&str, &Path)>) -> Option<Timestamp> {
    // Each pause first follows its login where it moved.
    node.risk.follow(node);
    let paused = node.risk.view().any();
    let defaults = (node.codex.default().config_home().to_path_buf(), super::claude_default());
    let mut logins: BTreeMap<String, Vec<(ResidentId, About)>> = BTreeMap::new();
    for record in node.residents.everyone() {
        let agent = record.about.host.agent.as_str();
        // Those working for accounts may be held by their assistance; the
        // machine's own Claude Code conversations by the login's Fable line;
        // any conversation by a pause, and a sealed one for good.
        if record.removed.is_some()
            || !(paused
                || record.sealed.is_some()
                || record.stopped.is_some()
                || matches!(record.about.acting, Acting::Accounts { .. })
                || agent == "claude")
        {
            continue;
        }
        let dir = match (&record.about.home, agent) {
            (Some(home), _) => home.clone(),
            (None, "codex") => defaults.0.clone(),
            (None, "claude") => match &defaults.1 {
                Some(dir) => dir.clone(),
                None => continue,
            },
            _ => continue,
        };
        if login.is_some_and(|(wanted, wanted_dir)| agent != wanted || !crate::homes::same_dir(&dir, wanted_dir)) {
            continue;
        }
        logins.entry(format!("{agent}-{}", crate::homes::key(&dir))).or_default().push((record.id, record.about));
    }
    let mut next = None;
    let mut aliases = None;
    for (key, records) in logins {
        let gate = node.usage.enforcing.lock().entry(key).or_default().clone();
        let _refreshing = gate.lock();
        if let Some(until) = refresh_login(node, records, &mut aliases) {
            next = Some(next.map_or(until, |old: Timestamp| old.min(until)));
        }
    }
    next
}

/// Publishes each conversation's hold and stops the turns past a limit;
/// says when the first hold ends.
fn refresh_login(
    node: &Arc<Node>,
    records: Vec<(ResidentId, About)>,
    aliases: &mut Option<crate::claude::ExchangeBatch>,
) -> Option<Timestamp> {
    let mut next = None;
    let restrictions = Restrictions::read(node, records.iter().map(|(_, about)| about));
    for (id, about) in records {
        let restriction = restrictions.of(node, &about);
        if let Err(error) = publish(node, &id, &about, restriction.as_ref(), aliases) {
            node.log.line(format_args!("publishing {id}'s usage hold: {error}; tried again shortly"));
            let soon = Timestamp::now() + AGAIN;
            next = Some(next.map_or(soon, |old: Timestamp| old.min(soon)));
        }
        let Some((account, used)) = restriction else { continue };
        next = Some(next.map_or(used.until(), |old: Timestamp| old.min(used.until())));
        if !used.applies(about.model.as_deref()) {
            continue;
        }
        let Some(turn) = node.residents.now(&id).and_then(|now| now.turn) else { continue };
        let key = (id.clone(), turn.clone());
        if !node.usage.stopping.lock().insert(key.clone()) {
            continue;
        }
        let node = node.clone();
        fastctx_platform::lasting::spawn(move || {
            let (node, id, turn, used, account, key, about) =
                (node.clone(), id.clone(), turn.clone(), used.clone(), account.clone(), key.clone(), about.clone());
            async move {
                // A report holds its session gate; stopping another session must
                // never wait beneath that gate (world-concurrency.md). Only the
                // turn chosen is stopped, and only where a hold still stands:
                // one let go meanwhile stops nothing. A pause is asked again as
                // the interrupt goes: any pause holding the conversation then.
                let holds = {
                    let (node, about) = (node.clone(), about.clone());
                    fastctx_platform::task::blocking(move || {
                        Restrictions::read(&node, [&about])
                            .of(&node, &about)
                            .is_some_and(|(_, now)| now.applies(about.model.as_deref()))
                    })
                    .await
                };
                let paused = matches!(used, UsedUp::Paused { .. });
                if holds {
                    // A seal stands for good; a pause only while one holds.
                    let still = {
                        let (node, about) = (node.clone(), about.clone());
                        move || {
                            !paused
                                || node.residents.sealed(&about.id).is_some()
                                || crate::risk::holding(&node, &about).is_some()
                        }
                    };
                    let stopped = crate::talk::stop_turn_while(
                        &node,
                        &id,
                        fastctx_types::turn_evidence::StopSource::Allowance,
                        &turn,
                        &still,
                    )
                    .await;
                    match stopped {
                        Ok(true) => {
                            if paused {
                                node.risk.stopped(&id, &turn);
                            }
                            let health = Health { kind: HealthKind::Warning, text: used.said(account.as_ref()) };
                            if let Err(error) = crate::turns::health(&node, &id, None, health) {
                                node.log.line(format_args!("recording {id}'s usage hold: {error}"));
                            }
                        }
                        Ok(false) => {}
                        Err(failure) => {
                            node.log.line(format_args!("stopping {id} at its allowance: {}", failure.message))
                        }
                    }
                }
                node.usage.stopping.lock().remove(&key);
            }
        });
    }
    next
}

/// Coalesce directory changes without blocking pause or expiry notifications.
const VIEWS_SETTLE: std::time::Duration = std::time::Duration::from_millis(100);

/// The longest the holds go unchecked with nothing told: a safety net.
const QUIET: std::time::Duration = std::time::Duration::from_secs(10 * 60);

/// Rechecks on hub-view changes, at an active hold's expiry, and when a
/// conversation is born here or its session is bound (one that no usage
/// report has reached yet must still be held: its `hold.json` goes with its
/// session; usage reports check their own login, `allowance`). Each check
/// goes through every conversation here: heavy work, done on a thread that
/// may block, and never on a timer with nothing to look at.
pub(crate) fn watch(node: &Arc<Node>) {
    let views = node.views.subscribe();
    let residents = node.residents.changes();
    let risks = node.risk.changes();
    let weak = Arc::downgrade(node);
    fastctx_platform::lasting::spawn(move || {
        let (weak, mut views, mut residents, mut risks) =
            (weak.clone(), views.clone(), residents.clone(), risks.clone());
        async move {
            loop {
                let (delay, mut known, mut seen, policy) = {
                    let Some(node) = weak.upgrade() else { return };
                    // Where the residents stand as the check begins: one born or
                    // bound since is looked at by the next.
                    let (seen, known, policy, until) = fastctx_platform::task::blocking(move || {
                        let policy = policy::Policy::read(&node);
                        let seen = node.residents.changed_since(u64::MAX).at;
                        // Each one's host session: one bound, or bound to another
                        // (a continuation, a new registration), is looked at anew.
                        let known: std::collections::HashMap<ResidentId, Option<_>> = node
                            .residents
                            .ids()
                            .into_iter()
                            .map(|id| {
                                let session = node.residents.about(&id).and_then(|(about, _)| about.session);
                                (id, session)
                            })
                            .collect();
                        let until = refresh(&node, None);
                        (seen, known, policy, until)
                    })
                    .await;
                    let delay = until.map_or(QUIET, |until| {
                        let millis =
                            until.duration_since(Timestamp::now()).as_millis().clamp(1, QUIET.as_millis() as i128);
                        std::time::Duration::from_millis(millis as u64)
                    });
                    (delay, known, seen, policy)
                };
                let deadline = tokio::time::Instant::now() + delay;
                let mut view_due = None;
                loop {
                    tokio::select! {
                        result = views.changed(), if view_due.is_none() => {
                            if result.is_err() {
                                return;
                            }
                            view_due = Some(tokio::time::Instant::now() + VIEWS_SETTLE);
                        }
                        () = tokio::time::sleep_until(view_due.unwrap_or(deadline)), if view_due.is_some() => {
                            views.borrow_and_update();
                            view_due = None;
                            let Some(node) = weak.upgrade() else { return };
                            if fastctx_platform::task::blocking(move || policy::Policy::read(&node)).await != policy {
                                break;
                            }
                        }
                        result = residents.changed() => {
                            if result.is_err() {
                                return;
                            }
                            let Some(node) = weak.upgrade() else { return };
                            let changed = node.residents.changed_since(seen);
                            seen = changed.at;
                            if changed.everyone {
                                break;
                            }
                            let mut anew = false;
                            for id in changed.residents {
                                let session = node.residents.about(&id).and_then(|(about, _)| about.session);
                                let bound = session.is_some();
                                match known.insert(id, session.clone()) {
                                    None => anew = true,
                                    Some(was) => anew |= bound && was != session,
                                }
                            }
                            if anew {
                                break;
                            }
                        }
                        // What is paused changed: every hold is published again,
                        // and one that could not be is tried again shortly.
                        result = risks.changed() => {
                            if result.is_err() {
                                return;
                            }
                            break;
                        }
                        () = tokio::time::sleep_until(deadline) => break,
                    }
                }
            }
        }
    });
}
