//! A prepared delivery coordinates publication; only the stable program serves.

use std::path::Path;
use std::time::{Duration, Instant};

const STALLED: Duration = Duration::from_secs(600);

use anyhow::{Context as _, ensure};
use fastctx_install::renewal as store;
use fastctx_platform::{FileLock, current_identity, ensure_private_dir, is_alive};
use fastctx_types::{ProcessIdentity, layout::WorldDir};

fn witness(root: &Path, digest: &str) -> std::path::PathBuf {
    store::coordinator(root, digest)
}

/// A kept bridge retains the node startup gate until its stable child yields.
/// The delivery never
/// opens the node listener or writes World records as a serving node.
pub async fn prepare(root: &Path, digest: &str) -> anyhow::Result<()> {
    let root = root.to_owned();
    let digest = digest.to_owned();
    fastctx_platform::task::spawn_blocking(move || {
        let build = store::build()?;
        ensure!(build.digest == digest, "prepared delivery differs from its plan");
        let node_entry = fastctx_install::placement::node_activation(&root)?;
        let identity = current_identity()?;
        // Let go before the node serving is asked to yield: what an earlier
        // release handed down in the service's cgroups would have systemd
        // refuse the node it starts as that one leaves (`cpu_share`).
        if let Some(group) = service_group(&root)
            && let Err(error) = fastctx_platform::cpu_share::before_restart(Some(&group))
        {
            eprintln!("fastctx: letting go of the processor shares before the service starts anew: {error}");
        }
        store::write_json(&witness(&root, &digest), &identity)?;
        store::write_json(&store::directory(&root).join(format!("prepared-{digest}.json")), &identity)?;
        let world = WorldDir::under(&root);
        ensure_private_dir(world.path())?;
        let _service = if fastctx_platform::disk::is_there(world.node_service()) {
            Some(FileLock::acquire(&store::directory(&root).join("service-gate.lock"))?)
        } else {
            None
        };
        let writer = FileLock::acquire(&world.node_lock())?;
        let activation = fastctx_install::placement::activation(&root)?;
        let plan = store::read(&root)?.context("replacement has no plan")?;
        ensure!(plan.candidate.build == build, "replacement plan changed before publication");
        store::install_plan(&root, &plan)?;
        let child = store::launch(
            &root,
            &store::installed(&root),
            &[
                "node".into(),
                "--dir".into(),
                root.as_os_str().to_owned(),
                "--successor".into(),
                digest.clone().into(),
                "--prepared-by".into(),
                serde_json::to_string(&identity)?.into(),
            ],
        )?
        .identity
        .context("stable replacement exited during launch")?;
        drop(writer);
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        let began = Instant::now();
        loop {
            ensure!(is_alive(&child)?, "the stable replacement exited before serving");
            ensure!(began.elapsed() < STALLED, "the stable replacement did not serve within ten minutes; its program was retained");
            let remaining = STALLED.saturating_sub(began.elapsed());
            let observed = runtime.block_on(async {
                tokio::time::timeout(remaining.min(Duration::from_secs(30)), fastctx_client::renewal::probe(&world)).await
            });
            if let Ok(Ok(fastctx_client::renewal::Probe::Running(node))) = &observed
                && node.process == child
                && node.build == build
            {
                break;
            }
            if let Ok(Err(error)) = observed
                && !matches!(error.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
                    | std::io::ErrorKind::UnexpectedEof | std::io::ErrorKind::BrokenPipe
                    | std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionAborted
                    | std::io::ErrorKind::NotConnected)
            {
                return Err(error.into());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        drop(activation);
        if _service.is_none() {
            drop(node_entry);
            return Ok(());
        }
        let abandoned = Instant::now();
        while is_alive(&child)? {
            // An active renewal may be waiting for a user's turn. Only a
            // coordinator left without its worker expires on its own.
            if abandoned.elapsed() >= STALLED
                && let Some(_worker) = FileLock::try_acquire(&store::directory(&root).join("worker.lock"))?
            {
                // A plan that went on to its end, or failed already, is
                // what it is: the worker that took it there has simply left.
                if let Some(mut plan) = store::read(&root)?
                    && plan.candidate.build == build
                    && !matches!(
                        plan.phase,
                        fastctx_types::renewal::Phase::Complete | fastctx_types::renewal::Phase::Failed
                    )
                {
                    plan.phase = fastctx_types::renewal::Phase::Failed;
                    plan.error = Some("the handover coordinator waited ten minutes without a renewal worker; the serving node was left running".into());
                    plan.error_version = Some(build.version.clone());
                    plan.retry.postpone(jiff::Timestamp::now());
                    store::save(&root, &plan)?;
                }
                // The service's node takes the World from a bridge its
                // renewal left (`world_holder`); asked here at once.
                let asked = runtime.block_on(async {
                    tokio::time::timeout(
                        Duration::from_secs(10),
                        fastctx_client::renewal::request(&world, fastctx_types::renewal::Action::Yield),
                    )
                    .await
                });
                if !matches!(asked, Ok(Ok(()))) {
                    eprintln!("fastctx renew: the bridge left serving did not take the request to hand the World over");
                }
                break;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        Ok(())
    })
    .await?
}

pub(crate) fn validate(root: &Path, digest: &str, parent: &ProcessIdentity) -> anyhow::Result<()> {
    ensure!(
        store::read_json::<ProcessIdentity>(&witness(root, digest))?.as_ref() == Some(parent),
        "replacement coordinator does not match"
    );
    ensure!(is_alive(parent)?, "replacement coordinator has exited");
    let plan = store::read(root)?.context("replacement has no plan")?;
    ensure!(plan.candidate.build == store::build()?, "stable replacement differs from its plan");
    ensure!(
        fastctx_platform::disk::canonicalize(std::env::current_exe()?)?
            == fastctx_platform::disk::canonicalize(store::installed(root))?,
        "replacement must start from the stable World program"
    );
    Ok(())
}

/// The cgroup of the world's node service, as systemd names it or else
/// where it keeps the unit: never this process's own, which may be another
/// service's; none off Linux.
fn service_group(root: &Path) -> Option<std::path::PathBuf> {
    #[cfg(target_os = "linux")]
    {
        let service = fastctx_install::service::Service::new(
            fastctx_install::service::Kind::Node,
            store::installed(root),
            root,
        );
        service.group().ok()
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = root;
        None
    }
}
