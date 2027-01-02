//! Publish the bundled kernel and provide the user's terminal command.
//! The CLI owns the handover, including its durable completion record.

use super::{carried, places};
use fastctx_install::apply::Places;

/// Puts the fastctx this application carries where the hosts and the
/// service run it from, and that directory on the user's PATH, so a
/// terminal opened afterwards has the command.
pub fn place() -> Result<String, String> {
    let places = places()?;
    stage(&places)?;
    link(&places)?;
    Ok(places.installed().display().to_string())
}

fn stage(places: &Places) -> Result<(), String> {
    if carried().is_none() {
        return Err("this build of World carries no fastctx to put in place".into());
    }
    let mut command = std::process::Command::new(&places.fastctx);
    command.arg("renew").arg("stage").arg("--dir").arg(&places.root).arg("--source").arg(&places.fastctx);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        command.creation_flags(0x08000000);
    }
    let result = command.output().map_err(|error| error.to_string())?;
    if !result.status.success() {
        return Err(String::from_utf8_lossy(&result.stderr).into_owned());
    }
    Ok(())
}

fn link(places: &Places) -> Result<(), String> {
    let installed = places.installed();
    let bin = installed.parent().ok_or("the placed fastctx has no directory")?;
    // A development build's fastctx stays off the PATH, which the installed
    // one's is on.
    if fastctx_platform::RELEASED {
        fastctx_install::terminal_path::add(bin).map_err(|error| {
            format!("{} is in place, but putting it on the PATH failed: {error}", installed.display())
        })?;
    }
    Ok(())
}

/// How soon the carried program is offered again while a renewal busy with
/// a step of its own refuses it, and how far apart at most once it has for
/// long: as long as the interface is open.
#[cfg(not(fastctx_editor))]
const TAKE_AGAIN: std::time::Duration = std::time::Duration::from_secs(30);
#[cfg(not(fastctx_editor))]
const TAKE_AGAIN_AT_MOST: std::time::Duration = std::time::Duration::from_secs(300);

/// However this application was updated, the World program it carries
/// replaces an older one in place by itself, nobody asked
/// (`world-upgrade.md`, 换版不要人确认): once each time it opens, in the
/// background. A failed renewal of that program is taken up again too.
#[cfg(not(fastctx_editor))]
pub fn take_carried() {
    static TAKING: std::sync::Once = std::sync::Once::new();
    TAKING.call_once(|| {
        std::thread::spawn(|| {
            let mut again = TAKE_AGAIN;
            loop {
                match carried_newer() {
                    Ok(false) => {
                        if fastctx_platform::RELEASED
                            && let Ok(places) = places()
                            && let Err(error) = fastctx_install::terminal_path::recover(&places.root)
                        {
                            eprintln!("Fastctx: terminal command: {error}");
                        }
                        return;
                    }
                    Ok(true) => match place() {
                        Ok(_) => return,
                        Err(error) => eprintln!("World: putting the World program it carries in place: {error}"),
                    },
                    Err(error) => {
                        eprintln!("World: comparing the World program it carries with the one in place: {error}")
                    }
                }
                std::thread::sleep(again);
                again = (again * 2).min(TAKE_AGAIN_AT_MOST);
            }
        });
    });
}

/// Whether the program this application carries is a later release than
/// the World program in place, or the one a renewal left failed; never
/// before a first placement, which opening the interface makes.
#[cfg(not(fastctx_editor))]
fn carried_newer() -> Result<bool, String> {
    let places = places()?;
    let installed = places.installed();
    if carried().is_none() || !installed.is_file() {
        return Ok(false);
    }
    let offered = fastctx_install::program::inspect(&places.fastctx).map_err(|error| format!("{error:#}"))?;
    let failed = fastctx_install::renewal::read(&places.root)
        .map_err(|error| error.to_string())?
        .is_some_and(|plan| plan.phase == fastctx_types::renewal::Phase::Failed && plan.candidate.build == offered);
    let current = fastctx_install::program::inspect(&installed).map_err(|error| format!("{error:#}"))?;
    Ok(failed
        || (offered != current
            && fastctx_install::program::newer(&offered, &current).map_err(|error| format!("{error:#}"))?))
}

/// First placement finishes before the interface makes its first World
/// calls. The CLI stages an asynchronous handover even on a fresh root.
/// Where nothing put fastctx in place yet, opening the interface does: a
/// node is started from it, here as on a computer in no network.
pub fn place_initial() -> Result<(), String> {
    let places = places()?;
    stage(&places)?;
    wait_for_placement(&places.root)?;
    // The application starts the stable executable by absolute path.
    // A conflicting terminal entry is left to the command notice and
    // the explicit repair action. It cannot prevent the local connection.
    if let Err(error) = link(&places) {
        eprintln!("Fastctx: terminal command: {error}");
    }
    Ok(())
}

fn wait_for_placement(root: &std::path::Path) -> Result<(), String> {
    use fastctx_types::renewal::Phase;
    let began = std::time::Instant::now();
    loop {
        let plan = fastctx_install::renewal::read(root)
            .map_err(|error| error.to_string())?
            .ok_or("the initial executable placement has no renewal record")?;
        if began.elapsed() >= std::time::Duration::from_secs(60) {
            return Err(format!(
                "initial placement {} still at {:?} after 60 seconds: {}",
                fastctx_install::renewal::directory(root).join("plan.json").display(),
                plan.phase,
                plan.error.as_deref().unwrap_or("no error reported")
            ));
        }
        match plan.phase {
            Phase::Complete => return Ok(()),
            Phase::Failed => return Err(plan.error.unwrap_or("the initial executable placement failed".into())),
            Phase::AwaitingLegacyExit => {
                return Err("the initial executable placement is waiting for an old node to exit".into());
            }
            // Published and serving, its boot service still to take it,
            // which goes on by itself.
            Phase::AwaitingAdministrator | Phase::UpdatingGuardian | Phase::ReturningToService
                if fastctx_install::renewal::digest(&fastctx_install::renewal::installed(root))
                    .is_ok_and(|digest| digest == plan.candidate.build.digest) =>
            {
                return Ok(());
            }
            _ => std::thread::sleep(std::time::Duration::from_millis(20)),
        }
    }
}
