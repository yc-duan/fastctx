//! Receive an operation's bytes and check custody before installation.
use super::*;

pub(super) async fn consent(run: &mut Run, link: &Arc<Link>) -> Result<()> {
    let packet = run.spec.packet(&run.local);
    let (offer, home, rooms, ticket, held) = blocking(move || -> Result<_> {
        let local = Local::here()?;
        let offer: Signed = files::read(&packet.join("offer.json"))?;
        let ticket = local.verify(&offer, true)?;
        let manifest = manifest(&packet, &ticket)?;
        let rooms: Vec<_> = manifest.rooms.into_iter().map(|r| r.appointment).collect();
        Ok((offer, local.home(&ticket), rooms, ticket, manifest.held))
    })
    .await?;
    // A refusal before installation is reversible with a signed decline.
    // A lost connection must instead leave a retryable transfer.
    if let Err(error) = originals::check_missing(link, &ticket, &held).await {
        ensure!(link.view_current(), "{error:#}");
        progress::cancel(&run.local, &run.spec)?;
        return run.update(Stage::Receiving, Some(format!("originals not available: {error:#}")));
    }
    for start in (0..rooms.len().max(1)).step_by(32) {
        let batch = &rooms[start..rooms.len().min(start + 32)];
        for attempt in 0..5 {
            run.spec.check(&link.view())?;
            match link.check_login(offer.clone(), home.clone(), batch.to_owned()).await {
                Ok(()) => break,
                Err(error) if attempt == 4 => {
                    ensure!(link.view_current(), "{error}");
                    progress::cancel(&run.local, &run.spec)?;
                    return run.update(Stage::Receiving, Some(format!("offer rejected: {error}")));
                }
                Err(_) => tokio::time::sleep(Duration::from_secs(1)).await,
            }
        }
    }
    Ok(())
}

pub(super) async fn receive(run: &mut Run, link: &Arc<Link>) -> Result<()> {
    let start = Instant::now();
    // Do not race the ordinary peer protocol on the same port while the
    // sender is still draining. A stale presence cannot prevent a retry.
    while start.elapsed() < Duration::from_secs(4)
        && link.view().member(&run.spec.source.name).is_some_and(|m| m.online)
    {
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
    let mut last_change = start;
    let mut prior = run.status.bytes;
    let mut retries = 0u32;
    loop {
        let spec = run.spec.clone();
        let mut report = run.status.clone();
        let observing = link.clone();
        let packet = spec.packet(&run.local);
        let result = blocking(move || -> Result<courier::Received> {
            let link = observing;
            let local = Local::here()?;
            let view = crate::authorization::current_view(&link).map_err(|e| anyhow::Error::msg(e.message))?;
            spec.check(&view)?;
            let channel = spec.connect(&local).map_err(|e| io_error(&e.to_string()))?;
            let cancelled = progress::cancelled(&local, &spec)?;
            courier::fetch(&local, &spec, &packet, channel, |at, total| {
                // Check continued authorization during a long transfer.
                let view = crate::authorization::current_view(&link).map_err(|e| io_error(&e.message))?;
                spec.check(&view).map_err(|_| io_error("the registered direct endpoint changed"))?;
                report.bytes = at.bytes;
                report.total = Some(total);
                report.files = at.files;
                report.stage = Stage::Receiving;
                report.detail = None;
                progress::save(&local.world, &report)?;
                if cancelled || progress::cancelled(&local, &spec)? {
                    bail!("cancellation requested");
                }
                Ok(())
            })
        })
        .await;
        if let Ok(now) = progress::get(&run.local.world, run.spec.operation()) {
            run.status = now;
        }
        let received = run.spec.packet(&run.local).join("offer.json");
        if let Ok(answer) = result {
            match answer {
                courier::Received::Complete => return Ok(()),
                courier::Received::Refused(reason) => {
                    ensure!(!files::present(&received)?, "the source refused its prior offer");
                    run.clear(Stage::Failed, Some(reason.clone()))?;
                    bail!("the source could not prepare the packet: {reason}");
                }
            }
        }
        if files::present(&received)? && progress::cancelled(&run.local, &run.spec)? {
            return Ok(());
        }
        if let Err(error) = result {
            if run.status.bytes > prior {
                prior = run.status.bytes;
                last_change = Instant::now();
                retries = 0;
            }
            let interrupted = error.downcast_ref::<std::io::Error>().is_some_and(|e| {
                matches!(
                    e.kind(),
                    std::io::ErrorKind::BrokenPipe
                        | std::io::ErrorKind::ConnectionAborted
                        | std::io::ErrorKind::ConnectionReset
                        | std::io::ErrorKind::ConnectionRefused
                        | std::io::ErrorKind::TimedOut
                        | std::io::ErrorKind::WouldBlock
                        | std::io::ErrorKind::UnexpectedEof
                        | std::io::ErrorKind::NotConnected
                        | std::io::ErrorKind::Interrupted
                )
            });
            if files::present(&received)? && !interrupted {
                // The authenticated offer is present, but the receiver
                // cannot use it. Its offline decision protects both sides.
                progress::cancel(&run.local, &run.spec)?;
                run.update(Stage::Receiving, Some(format!("{error:#}")))?;
                return Ok(());
            }
            if !files::present(&received)?
                && (retries == 1 || retries.is_multiple_of(3))
                && start.elapsed() >= Duration::from_secs(3)
                && let Some(source) = sender(link, run).await
            {
                let why = match source.stage {
                    Stage::Ready
                        if progress::cancelled(&run.local, &run.spec)?
                            || start.elapsed() > Duration::from_secs(100) =>
                    {
                        Some("the sender never started".to_string())
                    }
                    Stage::Failed | Stage::Declined => {
                        Some(source.detail.unwrap_or_else(|| "the sender did not prepare an offer".to_string()))
                    }
                    _ => None,
                };
                if let Some(detail) = why {
                    let stage =
                        if progress::cancelled(&run.local, &run.spec)? { Stage::Declined } else { Stage::Failed };
                    run.clear(stage, Some(detail.clone()))?;
                    bail!("{detail}");
                }
            }
            if last_change.elapsed() > Duration::from_secs(3600) {
                return Err(error.context("the direct connection made no progress for an hour; no relay was used"));
            }
            retries += 1;
            if retries == 1 || retries.is_multiple_of(30) {
                let detail = format!("waiting for the authenticated source: {error:#}");
                run.update(run.status.stage, Some(detail))?;
            }
            tokio::time::sleep(Duration::from_secs(u64::from(retries.min(8)))).await;
        }
    }
}

fn io_error(message: &str) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::Interrupted, message.to_string())
}

pub(super) async fn sender(link: &Arc<Link>, run: &Run) -> Option<Progress> {
    use fastctx_types::{
        access::Purpose,
        remote::{RemoteCall, RemoteReply},
    };
    let spec = &run.spec;
    if !link.view().member(&spec.source.name)?.online {
        return None;
    }
    let request = Command::Inspect { login: spec.login.clone(), registration: run.status.registration.clone() };
    let answer = link.call(
        &spec.source.name,
        &spec.owner,
        Purpose::Hands,
        RemoteCall::MigrateLogin { request: Box::new(request) },
    );
    let RemoteReply::LoginMigration(report) =
        tokio::time::timeout(Duration::from_secs(5), answer).await.ok()?.ok()?.ok()?
    else {
        return None;
    };
    (report.machine == spec.source.name
        && report.operation == spec.operation()
        && report.registration == run.status.registration)
        .then_some(*report)
}
