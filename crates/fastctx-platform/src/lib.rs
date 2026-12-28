//! Each operating-system mechanism the World needs, implemented once.
//!
//! Publishing a file atomically, keeping a directory private, holding a lock,
//! identifying a process across PID reuse, starting a process that outlives
//! its starter, the endpoint where the node listens: every caller in the
//! World uses the one implementation here, and the differences between
//! platforms appear in this crate only.

pub mod aside;
pub mod atomic;
pub mod awake;
pub mod bounded;
pub mod call_readings;
pub mod call_timing;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub mod child;
pub mod conduct;
pub mod cost;
pub mod cpu_share;
#[cfg(target_os = "macos")]
pub mod darwin_proc;
pub mod detach;
pub mod directory_alias;
pub mod disk;
pub mod disk_usage;
pub mod disks;
pub mod doing;
pub mod durable_file;
pub mod elevation;
pub mod environment;
pub mod event_queue;
pub mod file_read;
pub mod file_version;
pub mod form;
pub mod health;
pub mod home;
pub mod host_process;
pub mod hostname;
pub mod hub_packages;
pub mod identity;
pub mod image_usage;
pub mod ipc;
pub mod job_membership;
pub mod lab;
pub mod lasting;
pub mod leases;
pub mod legacy_text;
pub mod limits;
pub mod local_path;
pub mod lock;
pub mod log_tail;
pub mod log_writer;
pub mod marked;
pub mod materialize_directory;
pub mod materialize_file;
pub mod memory;
#[cfg(target_os = "linux")]
pub mod mountinfo;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub mod output_pipe;
pub mod owned_directory;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub mod owned_images;
pub mod parent;
pub mod privacy;
pub mod private;
pub mod process_log;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub mod processes;
#[cfg(target_os = "linux")]
pub mod procfs;
#[cfg(windows)]
pub mod protected_directory;
pub mod read_budget;
pub mod readings;
pub mod real_order;
#[cfg(windows)]
pub mod registry;
pub mod roles;
pub mod rolling_log;
pub mod rooted_path;
pub mod scene;
pub mod service_channel;
#[cfg(windows)]
pub mod shell_process;
pub mod shell_quote;
pub mod space;
pub mod sync;
pub mod system;
pub mod system_home;
pub mod task;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub mod terminate;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub mod tree;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub mod uninstall_gate;
#[cfg(unix)]
pub mod unix_account;
#[cfg(unix)]
pub mod unix_executable;
#[cfg(unix)]
mod unix_fds;
pub mod unix_socket;
pub mod viewed_cache;
pub mod waits;
#[cfg(windows)]
pub mod win32_path;
#[cfg(windows)]
mod windows_job;
#[cfg(windows)]
mod windows_process;
#[cfg(windows)]
mod windows_user;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub mod worker;

pub use atomic::{
    Noted, Permissions, PublishFailure, Staged, mark_new, publish, publish_changed, publish_checked, publish_new,
    publish_new_unsynced, publish_noted, publish_unsynced,
};
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub use child::Child;
pub use detach::{DetachedProcess, spawn_detached};
#[cfg(windows)]
pub mod desktop;
#[cfg(windows)]
pub mod packages;
pub use environment::{in_job, user_environment, world_process_environment};
pub use home::{
    RELEASED, fastctx_root, fastctx_root_in, follows_releases, history, preview, temp_dir, user_home, user_id,
};
pub use hostname::hostname;
pub use identity::{current_identity, has_ended, identity_of, is_alive};
pub use legacy_text::decode_legacy;
pub use local_path::local_path;
pub use lock::FileLock;
pub use private::ensure_private_dir;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub use tree::ProcessTree;
#[cfg(windows)]
pub use windows_user::{account_name, current_user_sid};
