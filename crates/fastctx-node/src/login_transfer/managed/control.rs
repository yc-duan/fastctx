//! Short control calls on the normal authenticated connection. Only the
//! exact peer registration checked on both ends can start a transfer.
use super::*;
use crate::admission::Asker;
use fastctx_types::residents::Activity;

pub(super) fn idle(node: &crate::Node) -> Result<()> {
    ensure!(
        !node.supervised && std::env::args_os().nth(1).is_some_and(|s| s == "node"),
        "this node is not a standalone Linux kernel"
    );
    ensure!(!node.handoff.yielding(), "another maintenance operation is in progress");
    ensure!(node.residents.all_read(), "the conversation list is still loading");
    ensure!(
        !node.residents.everyone().any(|e| e
            .now
            .is_some_and(|now| now.turn.is_some() || now.activity == Activity::Busy || now.waiting_for_user)),
        "this computer still has active conversations; let them finish"
    );
    ensure!(node.codex.settled(), "Codex is settling a turn");
    ensure!(crate::job_index::running(&node.world)?.is_empty(), "wait for running jobs on this computer");
    Ok(())
}

fn inspect(node: &crate::Node, local: &Local, view: &View, spec: &Bound, detailed: bool) -> Result<Progress> {
    idle(node)?;
    ensure!(
        local.places.root == node.root && state::pending(local)?.is_none(),
        "this World is not ready for a transfer"
    );
    ensure!(current(local)?.is_none(), "another login transfer is active");
    let registered = local.key()?.public();
    ensure!(
        view.login_transfer && view.me().is_some_and(|me| me.key == registered),
        "this transfer requires a current machine registration"
    );
    let mut report = Run::initial(local, spec)?;
    let choice = &spec.login;
    if spec.is_source(local)? {
        ensure!(view.member(&choice.destination).is_some_and(|m| m.online), "the destination is offline");
        let profile = profiles::snapshot(&local.places, &choice.agent, &choice.home)?;
        ensure!(profile.dir == choice.home || profile.real == choice.home, "use the recorded login path");
        let ticket = scope::issue(view, &profile, &choice.destination, Some(spec.operation()))?;
        let mut rooms = rooms::select(local, view, &profile, &ticket)?;
        report.rooms = Some(rooms.len() as u64);
        report.identity = Some(identity(&profile)?);
        report.archived = Some(rooms.iter().filter(|r| r.archived).count() as u64);
        report.guests = Some(rooms.iter().filter(|r| r.guest).count() as u64);
        report.grants = Some(ticket.grants.len() as u64);
        let ids: BTreeSet<_> = rooms.iter().map(|r| &r.id).collect();
        let mut remaining = fastctx_types::login_migration::Remaining {
            other_workbenches: crate::logins::workbench::open_count(node)
                .context("the login list is not settled")?
                .saturating_sub(1) as u64,
            other_conversations: 0,
            without_workbench: 0,
            designated_storage: false,
            history_archive: false,
        };
        for other in node.residents.everyone().filter(|r| !ids.contains(&r.id)) {
            remaining.other_conversations += 1;
            if !other.about.world_managed() || !crate::logins::workbench::drives(node, &other.about) {
                remaining.without_workbench += 1;
            }
        }
        report.remaining = Some(remaining);
        if detailed {
            let assisted = native::assisted(&local.world, &profile)?;
            native::inventory(&local.world, &profile, assisted.as_deref(), &mut rooms)?;
            let projects = documents::projects(&local.world, &ticket, &rooms)?;
            documents::settled(local, &ticket, &rooms, &projects)?;
            let (held, retained) = originals::collect(local, &ticket, view, originals::Pins::Live(node), &mut rooms)?;
            let mut size = files::bytes(&profile.real, "home")?
                .saturating_add(originals::bytes(&held))
                .saturating_add(retained.bytes());
            for (name, path) in [
                ("assisted", assisted),
                ("global", native::global(&profile)?),
                ("usage", Some(ledger(&local.world, &profile.agent, &profile.dir))),
                ("archive", Some(crate::risk::archive::of_login(&local.world, &profile.id))),
            ] {
                if let Some(path) = path
                    && files::present(&path)?
                {
                    size = size.saturating_add(files::bytes(&path, name)?);
                }
            }
            for room in &rooms {
                size = size.saturating_add(files::bytes(local.world.conversation(&room.id).path(), "rooms")?);
            }
            report.estimate = Some(size);
            files::space(&local.places.root, size)?;
        }
    } else {
        ensure!(view.member(&choice.source).is_some_and(|m| m.online), "the source is offline");
        native::available(&local.places, &choice.agent)?;
    }
    files::space(&local.places.root, 256 << 20)?;
    Ok(report)
}

pub(crate) async fn control(
    node: &Arc<crate::Node>,
    link: &Arc<Link>,
    asker: &Asker,
    request: Command,
) -> Result<Progress> {
    let id = request.operation().to_string();
    if !matches!(request, Command::Progress { .. }) {
        link.refresh().await.map_err(anyhow::Error::msg)?;
    }
    let view = crate::authorization::current_view(link).map_err(|e| anyhow::Error::msg(e.message))?;
    ensure!(
        view.hub == asker.hub
            && view.logged_in(&asker.machine, &asker.account)
            && fastctx_net::memories::private(&view, &asker.account, &view.me)
            && fastctx_net::memories::private(&view, &asker.account, &asker.machine),
        "the owner changed"
    );
    let checking = node.clone();
    let requester = asker.clone();
    match request {
        Command::Check { ref login } | Command::Start { ref login, .. } => {
            let mut spec = Bound::new(&view, login.clone())?;
            ensure!(
                asker.account == spec.owner && asker.machine != spec.source.name && asker.machine != spec.target.name,
                "use a third private computer of this owner"
            );
            if let Command::Start { registration, .. } = &request {
                ensure!(
                    registration == &spec.registration()?.to_string(),
                    "the endpoint registration changed; check again"
                );
            }
            let reading = spec.clone();
            let check = matches!(&request, Command::Check { .. });
            let candidates = if login.address.is_none() && check {
                view.member(&spec.source.name).context("the source left")?.direct.clone()
            } else {
                vec![spec.address()]
            };
            let (local, mut report) = blocking(move || -> Result<_> {
                let local = Local::here()?;
                if let Some(active) = current(&local)? {
                    ensure!(active == reading, "another login transfer is active");
                    let report = progress::get(&checking.world, active.operation())?;
                    return Ok((local, report));
                }
                let report = inspect(&checking, &local, &view, &reading, check)?;
                Ok((local, report))
            })
            .await?;
            if report.stage != Stage::Ready {
                return Ok(report);
            }
            if report.machine == spec.target.name {
                let mut found = None;
                let mut reasons = vec![];
                for address in candidates.into_iter().take(8) {
                    match fastctx_net::peer::probe(address, &spec.hub, &spec.source.name, &spec.source.key).await {
                        Ok(()) => {
                            found = Some(address);
                            break;
                        }
                        Err(error) => reasons.push(format!("{address}: {error}")),
                    }
                }
                report.address = found.with_context(|| {
                    format!("direct connection failed ({}); no relays are used", reasons.join("; "))
                })?;
                spec.login.address = found;
                report.registration = spec.registration()?.to_string();
            } else if let Command::Start { identity, .. } = &request {
                ensure!(report.identity.as_ref() == Some(identity), "the selected login changed after preflight");
            }
            if let Some(remaining) = &mut report.remaining {
                let (_, policy) = fastctx_net::storage::read(link, &spec.owner).await.map_err(anyhow::Error::msg)?;
                let source = fastctx_net::storage::id(link.view().me().context("the source is not registered")?);
                remaining.designated_storage = policy.computer.as_ref() == Some(&source);
                remaining.history_archive = policy.archive.as_ref() == Some(&source);
            }
            if matches!(request, Command::Check { .. }) {
                return Ok(report);
            }
            let view = crate::authorization::current_view(link).map_err(|e| anyhow::Error::msg(e.message))?;
            spec.check(&view)?;
            let result = blocking(move || -> Result<_> {
                let run = Run::begin(local, spec, report)?;
                Ok(run.status)
            })
            .await?;
            driver::start(node);
            Ok(result)
        }
        Command::Retry { .. } | Command::Cancel { .. } => {
            let cancelling = matches!(request, Command::Cancel { .. });
            let status = blocking(move || -> Result<_> {
                let local = Local::here()?;
                let spec = current(&local)?.context("there is no unfinished transfer")?;
                ensure!(spec.operation() == id && spec.owner == asker_owner(&view)?, "a different transfer is active");
                spec.check(&view)?;
                let status = progress::authorize(&local, &view, &requester, &id)?;
                if cancelling {
                    ensure!(
                        !spec.is_source(&local)?
                            && matches!(status.stage, Stage::Waiting | Stage::Receiving | Stage::Failed)
                            && state::Job::load(&local, &id)?.is_none()
                            && state::pending(&local)?.is_none(),
                        "only the receiver can decline, before committing to installation"
                    );
                    progress::cancel(&local, &spec)?;
                }
                Ok(status)
            })
            .await?;
            driver::start(node);
            Ok(status)
        }
        // A receiver distinguishes an unstarted transfer from a lost
        // final acknowledgement without trusting a timeout or a CLI error.
        Command::Inspect { login, registration } => {
            let spec = Bound::new(&view, login)?;
            ensure!(
                spec.registration()?.to_string() == registration
                    && asker.account == spec.owner
                    && asker.machine == spec.target.name
                    && spec.source.name == view.me,
                "not the receiving computer"
            );
            blocking(move || {
                let local = Local::here()?;
                if progress::known(&local.world, spec.operation())? {
                    let report = progress::observed(&local, &spec)?;
                    ensure!(report.registration == registration, "not the transfer this computer knows");
                    Ok(report)
                } else {
                    Run::initial(&local, &spec)
                }
            })
            .await
        }
        Command::Storage { operation, expected } => storage_roles::handoff(link, requester, operation, expected).await,
        Command::Progress { .. } => {
            blocking(move || progress::authorize(&Local::here()?, &view, &requester, &id)).await
        }
    }
}

fn asker_owner(view: &View) -> Result<AccountName> {
    view.me().and_then(|m| m.home.clone()).context("this machine no longer has a registered owner")
}
