//! The processors shared evenly among the accounts whose jobs run on a
//! machine (`world-network.md`, 共享机器与智能体协助): a busy machine gives
//! each account an even share, an idle one lets any use it all.
//!
//! On Linux, under a service systemd delegated its cgroup to and started in
//! a leaf of it (`Delegate=yes`, `DelegateSubgroup=node`, systemd 254 and
//! later), each account's jobs go in a cgroup of their own beside that leaf,
//! all of the same weight; the node, and what it starts for its
//! conversations, share the machine with them as one more. The processor
//! controller is handed down from the service's own cgroup alone, never
//! further: systemd 258 and later start a service's next process in that
//! cgroup before moving it to its leaf, which a cgroup handing a controller
//! down refuses, and the releases that clear the service's controllers
//! first (258.8, 259.6, 260.2, 261 and later) cannot clear them while a
//! cgroup below it hands one down. Where the systemd running starts the
//! next process there without clearing them, nothing is shared.
//!
//! On Windows each account's jobs go in a job object of their own, all of
//! the same weight under the processor's weight-based rate control; the job
//! object each job's processes are ended by nests inside its account's.
//!
//! Elsewhere nothing is done.

use std::ffi::{OsStr, OsString};
use std::io;
use std::path::Path;
#[cfg(target_os = "linux")]
use std::path::PathBuf;

/// The variable that tells a job's supervisor the share it joins: a cgroup
/// on Linux, a job object's name on Windows.
pub const VARIABLE: &str = "FASTCTX_JOB_CGROUP";

/// What the accounts' jobs are shared out in: the service's cgroup, or the
/// accounts' job objects.
pub struct Shares {
    #[cfg(target_os = "linux")]
    accounts: PathBuf,
    #[cfg(windows)]
    jobs: windows::Jobs,
    #[cfg(not(any(target_os = "linux", windows)))]
    never: std::convert::Infallible,
}

impl Shares {
    /// Takes up what the accounts' jobs of the world at `world` share the
    /// processors in. On Linux it is the cgroup systemd delegated to this
    /// process's service: what else runs at its top (jobs an earlier
    /// version of the service left running there) moves to a leaf of its
    /// own, what an earlier release handed down below it is let go, and the
    /// processors are shared among what is below; none where this is no
    /// such service, or its systemd would refuse its next start for it.
    pub fn take_up(world: &Path) -> io::Result<Option<Shares>> {
        #[cfg(target_os = "linux")]
        {
            let _ = world;
            linux::take_up()
        }
        #[cfg(windows)]
        {
            Ok(Some(Shares { jobs: windows::Jobs::new(world) }))
        }
        #[cfg(not(any(target_os = "linux", windows)))]
        {
            let _ = world;
            Ok(None)
        }
    }

    /// The share of the jobs of the account `key` names, made when missing,
    /// as the job's supervisor is told it (`VARIABLE`); `key` is safe as a
    /// file name.
    pub fn of(&self, key: &str) -> io::Result<OsString> {
        #[cfg(target_os = "linux")]
        {
            let dir = linux::of(&self.accounts, key);
            match std::fs::create_dir(&dir) {
                Ok(()) => Ok(dir.into_os_string()),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(dir.into_os_string()),
                Err(error) => Err(error),
            }
        }
        #[cfg(windows)]
        {
            self.jobs.of(key)
        }
        #[cfg(not(any(target_os = "linux", windows)))]
        {
            let _ = key;
            match self.never {}
        }
    }
}

/// Before a world's node service starts its node anew, as when a new release
/// takes over from the node serving: lets go of whatever in the service's
/// cgroups would have systemd refuse to start it (`Shares::take_up`). The
/// service's cgroup is `service`, as systemd names it (`/system.slice/<unit>`),
/// or else the one this process is in. What runs goes on running where it is;
/// elsewhere nothing is done.
pub fn before_restart(service: Option<&Path>) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    {
        linux::before_restart(service)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = service;
        Ok(())
    }
}

/// Moves this process into the share `share` names, as a job's supervisor
/// does before its job starts; what it starts then is in it too.
pub fn join(share: &OsStr) -> io::Result<()> {
    #[cfg(windows)]
    {
        windows::join(share)
    }
    #[cfg(not(windows))]
    {
        std::fs::write(Path::new(share).join("cgroup.procs"), std::process::id().to_string())
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::io;
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    use super::Shares;

    const MOUNT: &str = "/sys/fs/cgroup";
    /// The leaf of the service's cgroup systemd starts the node in.
    const LEAF: &str = "node";
    /// Where what an earlier version left at the service's top goes.
    const EARLIER: &str = "earlier";
    /// Where releases before 1.0.1-beta.31 put the accounts' jobs, each
    /// account's below it, handing the processor controller down to them.
    const NESTED: &str = "jobs";
    /// An account's jobs go in the cgroup named for it after this.
    const ACCOUNT: &str = "acct-";

    pub(super) fn take_up() -> io::Result<Option<Shares>> {
        let Some((root, leaf)) = service()? else { return Ok(None) };
        let_go_nested(&root);
        // Only the node in the leaf systemd started it in, with the
        // processor controller to hand down; why one in that leaf does not
        // is told, as the node's log says what it shares.
        if leaf.file_name().is_none_or(|name| name != LEAF) {
            return Ok(None);
        }
        let controllers = std::fs::read_to_string(root.join("cgroup.controllers")).unwrap_or_default();
        if !controllers.split_whitespace().any(|controller| controller == "cpu") {
            return Err(io::Error::other(format!(
                "{} is given no processor controller to hand down (it has [{}])",
                root.display(),
                controllers.trim()
            )));
        }
        if let Err(error) = std::fs::OpenOptions::new().write(true).open(root.join("cgroup.subtree_control")) {
            return Err(io::Error::other(format!("{} cannot be written: {error}", root.display())));
        }
        let version = manager_version();
        if !hands_down_safely(version) {
            let_go(&root)?;
            return Err(io::Error::other(format!(
                "systemd {} would refuse the node's next start in a cgroup handing a controller down; nothing is shared",
                version.map_or_else(|| "of a version not read".to_string(), |(major, minor)| format!("{major}.{minor}"))
            )));
        }
        let earlier = made(&root.join(EARLIER))?;
        // What an earlier version left at the top is moved out; something
        // that came meanwhile is moved on the next pass.
        for _ in 0..5 {
            for pid in std::fs::read_to_string(root.join("cgroup.procs"))?.lines() {
                // One that ended meanwhile is gone already.
                let _ = std::fs::write(earlier.join("cgroup.procs"), pid);
            }
            if std::fs::write(root.join("cgroup.subtree_control"), "+cpu").is_ok() {
                return Ok(Some(Shares { accounts: root }));
            }
        }
        Err(io::Error::other(format!("{} still holds processes", root.display())))
    }

    /// The cgroup of the jobs of the account `key` names, below `accounts`.
    pub(super) fn of(accounts: &Path, key: &str) -> PathBuf {
        accounts.join(format!("{ACCOUNT}{key}"))
    }

    pub(super) fn before_restart(named: Option<&Path>) -> io::Result<()> {
        let root = match named {
            Some(group) => Path::new(MOUNT).join(group.strip_prefix("/").unwrap_or(group)),
            None => match service()? {
                Some((root, _)) => root,
                None => return Ok(()),
            },
        };
        if !root.is_dir() {
            return Ok(());
        }
        let_go_nested(&root);
        if hands_down_safely(manager_version()) { Ok(()) } else { let_go(&root) }
    }

    /// The cgroup systemd delegated to this process's fastctx service, and
    /// the leaf of it this process is in; none where it is in no such
    /// service.
    fn service() -> io::Result<Option<(PathBuf, PathBuf)>> {
        let Some(own) = own_cgroup()? else { return Ok(None) };
        let leaf = Path::new(MOUNT).join(own.trim_start_matches('/'));
        let Some(root) = leaf.parent() else { return Ok(None) };
        let service = root.file_name().and_then(|name| name.to_str()).unwrap_or_default();
        if !(service.starts_with("fastctx") && service.ends_with(".service")) {
            return Ok(None);
        }
        Ok(Some((root.to_path_buf(), leaf)))
    }

    /// Hands nothing down below where an earlier release put the accounts'
    /// jobs, each account's cgroup first; the jobs run on where they are.
    fn let_go_nested(root: &Path) {
        let nested = root.join(NESTED);
        if let Ok(entries) = std::fs::read_dir(&nested) {
            for entry in entries.flatten() {
                if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                    let _ = let_go(&entry.path());
                }
            }
        }
        let _ = let_go(&nested);
    }

    /// Hands no controller down from `cgroup`; none where it is gone.
    fn let_go(cgroup: &Path) -> io::Result<()> {
        let control = cgroup.join("cgroup.subtree_control");
        let enabled = match std::fs::read_to_string(&control) {
            Ok(enabled) => enabled,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error),
        };
        for controller in enabled.split_whitespace() {
            std::fs::write(&control, format!("-{controller}"))?;
        }
        Ok(())
    }

    /// Whether the systemd of `version` starts a service's next process where
    /// a controller handed down from the service's own cgroup does not have
    /// it refused: in its leaf straight away (before 258), or in the
    /// service's cgroup once it has cleared it (258.8, 259.6, 260.2, and 261
    /// on). A version not read, or a distribution's build numbered before its
    /// fix, is taken not to.
    fn hands_down_safely(version: Option<(u32, u32)>) -> bool {
        version.is_some_and(|(major, minor)| {
            !(258..261).contains(&major) || matches!((major, minor), (258, 8..) | (259, 6..) | (260, 2..))
        })
    }

    /// The version of the systemd running, as its manager tells it.
    fn manager_version() -> Option<(u32, u32)> {
        let busctl = ["/usr/bin/busctl", "/bin/busctl"].into_iter().map(Path::new).find(|path| path.is_file())?;
        let mut command = std::process::Command::new(busctl);
        command.args([
            "--system",
            "get-property",
            "org.freedesktop.systemd1",
            "/org/freedesktop/systemd1",
            "org.freedesktop.systemd1.Manager",
            "Version",
        ]);
        let output = crate::bounded::output(command, "reading systemd's version", Duration::from_secs(5)).ok()?;
        if !output.status.success() {
            return None;
        }
        version(&String::from_utf8_lossy(&output.stdout))
    }

    /// The major and minor version in busctl's string, as `s "259.9-0ubuntu0.1"`.
    fn version(told: &str) -> Option<(u32, u32)> {
        let quoted = told.split('"').nth(1)?.trim_start_matches('v');
        let digits = |text: &str| text.chars().take_while(char::is_ascii_digit).collect::<String>();
        let major = digits(quoted);
        let minor = quoted[major.len()..].strip_prefix('.').map(digits).and_then(|minor| minor.parse().ok());
        Some((major.parse().ok()?, minor.unwrap_or(0)))
    }

    /// This process's cgroup in the unified hierarchy, where there is one.
    fn own_cgroup() -> io::Result<Option<String>> {
        let text = match std::fs::read_to_string("/proc/self/cgroup") {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        Ok(text.lines().find_map(|line| line.strip_prefix("0::")).map(str::to_string))
    }

    fn made(dir: &Path) -> io::Result<PathBuf> {
        match std::fs::create_dir(dir) {
            Ok(()) => Ok(dir.to_path_buf()),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(dir.to_path_buf()),
            Err(error) => Err(error),
        }
    }
}

#[cfg(windows)]
mod windows {
    use crate::sync::Mutex;
    use std::collections::HashMap;
    use std::ffi::{OsStr, OsString};
    use std::io;
    use std::mem::zeroed;
    use std::os::windows::ffi::OsStrExt as _;
    use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle};
    use std::path::Path;
    use std::ptr;

    use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
    use windows_sys::Win32::Storage::FileSystem::READ_CONTROL;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_CPU_RATE_CONTROL_ENABLE,
        JOB_OBJECT_CPU_RATE_CONTROL_WEIGHT_BASED, JOBOBJECT_CPU_RATE_CONTROL_INFORMATION,
        JobObjectCpuRateControlInformation, OpenJobObjectW,
    };
    use windows_sys::Win32::System::SystemServices::JOB_OBJECT_ASSIGN_PROCESS;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    use crate::windows_job::set;
    use crate::windows_user::{current_owner_sid, object_owner_sid};

    /// Every account's job object has this weight, the one Windows gives
    /// a job by default: what matters is that all are the same.
    const WEIGHT: u32 = 5;

    /// The job objects of the accounts' jobs of one world, by account, held
    /// while the node runs.
    pub(super) struct Jobs {
        /// The names begin with it: one world's are not another's, so a
        /// development world beside the released one shares nothing with it.
        prefix: String,
        held: Mutex<HashMap<String, OwnedHandle>>,
    }

    impl Jobs {
        pub(super) fn new(world: &Path) -> Self {
            // FNV-1a: the same world gives the same names in every release.
            let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
            for unit in world.as_os_str().encode_wide() {
                for byte in unit.to_le_bytes() {
                    hash = (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
                }
            }
            Self { prefix: format!("Local\\fastctx-cpu-{hash:016x}-"), held: Mutex::default() }
        }

        pub(super) fn of(&self, key: &str) -> io::Result<OsString> {
            let name = format!("{}{key}", self.prefix);
            let mut held = self.held.lock();
            if !held.contains_key(key) {
                held.insert(key.to_string(), account_job(&name)?);
            }
            Ok(name.into())
        }
    }

    /// The account's job object named `name`, made when missing, of the
    /// common weight. One by that name made by someone else is refused.
    fn account_job(name: &str) -> io::Result<OwnedHandle> {
        let wide: Vec<u16> = OsStr::new(name).encode_wide().chain([0]).collect();
        // SAFETY: a NUL-terminated name and default security.
        let raw = unsafe { CreateJobObjectW(ptr::null(), wide.as_ptr()) };
        if raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: read right after the call that set it.
        let existed = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        // SAFETY: a new handle, owned from here.
        let job = unsafe { OwnedHandle::from_raw_handle(raw) };
        if existed {
            ours(&job)?;
        }
        // SAFETY: zeroed is a valid empty rate control structure.
        let mut rate: JOBOBJECT_CPU_RATE_CONTROL_INFORMATION = unsafe { zeroed() };
        rate.ControlFlags = JOB_OBJECT_CPU_RATE_CONTROL_ENABLE | JOB_OBJECT_CPU_RATE_CONTROL_WEIGHT_BASED;
        rate.Anonymous.Weight = WEIGHT;
        set(&job, JobObjectCpuRateControlInformation, &rate)?;
        Ok(job)
    }

    /// Refuses a job object this process's user did not make.
    fn ours(job: &OwnedHandle) -> io::Result<()> {
        if object_owner_sid(job.as_raw_handle())? != current_owner_sid()? {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, "the account's job object is not this user's"));
        }
        Ok(())
    }

    pub(super) fn join(name: &OsStr) -> io::Result<()> {
        let wide: Vec<u16> = name.encode_wide().chain([0]).collect();
        // SAFETY: a NUL-terminated name.
        let raw = unsafe { OpenJobObjectW(JOB_OBJECT_ASSIGN_PROCESS | READ_CONTROL, 0, wide.as_ptr()) };
        if raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: a new handle, owned from here.
        let job = unsafe { OwnedHandle::from_raw_handle(raw) };
        ours(&job)?;
        // SAFETY: both handles are live.
        if unsafe { AssignProcessToJobObject(job.as_raw_handle(), GetCurrentProcess()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        // Held while this process lives: the name lasts as long as anything
        // holds it, so a node started again meanwhile finds the same job.
        std::mem::forget(job);
        Ok(())
    }
}
