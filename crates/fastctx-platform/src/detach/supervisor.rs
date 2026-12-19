//! One supervisor per command can leave a zombie per command when a
//! container's init does not reap orphans. Wait for each supervisor by
//! its own handle while the node lives, without tying their lifetimes.

use super::DetachedProcess;
use std::ffi::{OsStr, OsString};
use std::io;
use std::os::unix::process::CommandExt as _;
use std::path::Path;

/// Start a job supervisor with no terminal or inherited descriptors.
/// The supervisor keeps running if this node exits or its runtime stops.
pub fn spawn_supervisor(
    program: &Path,
    args: &[&OsStr],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<DetachedProcess> {
    // Synchronous launchers have no process driver to own the wait.
    if tokio::runtime::Handle::try_current().is_err() {
        return super::spawn_detached(program, args, cwd, env);
    }
    super::check_launch(program, cwd, env)?;
    let mut command = super::command(program, args, cwd, env);
    // SAFETY: the hook uses only async-signal-safe system calls.
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(io::Error::last_os_error());
            }
            crate::unix_fds::close_on_exec_from(3)
        });
    }
    let mut child = tokio::process::Command::from(command).kill_on_drop(false).spawn()?;
    let identity = child.id().map(crate::identity_of).transpose();
    crate::task::spawn(async move {
        let _ = child.wait().await;
    });
    Ok(DetachedProcess { identity: identity?.flatten(), ends_with_starters_job: false })
}
