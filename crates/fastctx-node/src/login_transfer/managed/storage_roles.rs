//! Account-wide storage choices do not implicitly follow a single login.
//! After acceptance, the owner can separately hand the old roles to this
//! exact receiver. No caller-selected policy, file or device is accepted.

use super::*;
use crate::admission::Asker;
use fastctx_net::storage;
use fastctx_types::{
    login_migration::Storage,
    storage::{Answer, Request},
};

fn receiver(view: &View, asker: &Asker, id: &str) -> Result<(Bound, Progress)> {
    let local = Local::here()?;
    let _guard = progress::guard(&local)?;
    ensure!(current(&local)?.is_none() && state::pending(&local)?.is_none(), "finish the active handoff first");
    let spec = progress::bound(&local, view, asker, id)?;
    ensure!(!spec.is_source(&local)?, "ask the computer which received the login");
    let report = progress::get(&local.world, id)?;
    ensure!(
        report.registration == spec.registration()?.to_string() && report.stage == Stage::Finished,
        "the login transfer is not complete"
    );
    let job = state::Job::load(&local, id)?.context("the transfer has no receipt")?;
    let ticket = job.ticket()?;
    spec.check_ticket(&ticket)?;
    ensure!(
        job.phase == state::Phase::Accepted
            && job.receipt(&files::read(&job.folder(&local)?.join("receipt.json"))?)?
            && fs::symlink_metadata(local.home(&ticket))?.is_dir(),
        "this device no longer holds the accepted login"
    );
    Ok((spec, report))
}

fn check(link: &Link, spec: &Bound, asker: &Asker) -> Result<()> {
    let view = crate::authorization::current_view(link).map_err(|e| anyhow::Error::msg(e.message))?;
    ensure!(
        spec.hub == view.hub
            && view.storage
            && view.account(&spec.owner).is_some_and(|owner| !owner.locked && owner.opened == spec.opened)
            && view.me().is_some_and(|m| Endpoint::from(m) == spec.target)
            && view.logged_in(&asker.machine, &spec.owner)
            && fastctx_net::memories::private(&view, &spec.owner, &view.me)
            && fastctx_net::memories::private(&view, &spec.owner, &asker.machine),
        "the login owner or receiving computer changed"
    );
    Ok(())
}

pub(super) async fn handoff(link: &Arc<Link>, asker: Asker, id: String, expected: Option<u64>) -> Result<Progress> {
    let view = link.view();
    let who = asker.clone();
    let (spec, mut report) = blocking(move || receiver(&view, &who, &id)).await?;
    check(link, &spec, &asker)?;
    let from = storage::device_id(&spec.source.key);
    let to = storage::device_id(&spec.target.key);
    let (version, mut policy) = storage::read(link, &spec.owner).await.map_err(anyhow::Error::msg)?;
    let mut roles = Storage {
        version,
        uploads: policy.computer.as_ref() == Some(&from),
        history_archive: policy.archive.as_ref() == Some(&from),
        applied: false,
        remaining_files: 0,
        remaining_bytes: 0,
        more: true,
    };
    if let Some(expected) = expected {
        ensure!(version == Some(expected), "storage preferences changed; check again before reassigning them");
        if roles.uploads || roles.history_archive {
            if roles.uploads {
                policy.computer = Some(to.clone());
            }
            if roles.history_archive {
                policy.archive = Some(to);
            }
            check(link, &spec, &asker)?;
            let request = Request::Save { expected: version, policy };
            let Answer::Settings { view } =
                storage::answer(link, &spec.owner, request).await.map_err(anyhow::Error::msg)?
            else {
                bail!("the account did not confirm the new preferences")
            };
            roles.version = view.version;
            roles.applied = true;
        }
    } else {
        // Inventory is bounded independently of the policy change. A slow
        // page does not turn an already committed write into a failed one.
        let mut after = None;
        let until = tokio::time::Instant::now() + Duration::from_secs(30);
        for _ in 0..1024 {
            check(link, &spec, &asker)?;
            let next = storage::answer(link, &spec.owner, Request::Files { after });
            let Ok(page) = tokio::time::timeout_at(until, next).await else { break };
            let Answer::Files { page } = page.map_err(anyhow::Error::msg)? else { bail!("missing storage inventory") };
            for entry in page.entries.into_iter().filter(|entry| entry.file.computer == from) {
                roles.remaining_files += 1;
                roles.remaining_bytes = roles.remaining_bytes.saturating_add(entry.file.file.size);
            }
            after = page.after;
            if after.is_none() {
                roles.more = false;
                break;
            }
        }
    }
    check(link, &spec, &asker)?;
    report.storage = Some(roles);
    Ok(report)
}
