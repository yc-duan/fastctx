//! Use the same file-backed identity checks as login discovery. A cached
//! account label is not proof that a different computer can use a login.
//! No new credential record, authentication request or keyring access.
use super::*;
use fastctx_types::{agents::Fact, logins::Identity};

/// Inspect a selected source or its private staged copy. An unconfigured
/// default Claude home may keep its state one level above the directory;
/// the exporter carries that state separately.
pub(super) fn inspect(agent: &AgentName, home: &Path, global: bool) -> Result<Identity> {
    let required = if agent.as_str() == "codex" {
        &["auth.json", "config.toml"][..]
    } else {
        &[".credentials.json", "settings.json", ".config.json", ".claude.json"][..]
    };
    for leaf in required {
        let at = home.join(leaf);
        if files::present(&at)? {
            ensure!(fs::symlink_metadata(&at)?.is_file(), "the sign-in uses a link or a special file: {leaf}");
        }
    }
    let observed = if agent.as_str() == "codex" {
        fastctx_hosts::codex::login_files::identity(home)
    } else {
        let directory = home.as_os_str();
        fastctx_hosts::claude::login_files::portable((!global).then_some(directory), home)
    };
    let Fact::Known { value } = observed else {
        bail!("could not verify a portable {agent} sign-in; a keyring or external helper cannot be moved")
    };
    ensure!(value.logged_in, "the selected login has no portable sign-in; check it with {agent} first");
    if agent.as_str() == "claude" {
        ensure!(
            !matches!(value.method.as_deref(), Some("api_key_helper" | "third_party")),
            "this Claude login depends on an external provider or key helper"
        );
    }
    Ok(value)
}

/// Provider plan labels can change independently of the actual account.
pub(super) fn same(left: &Identity, right: &Identity) -> bool {
    left.method == right.method && left.email == right.email && left.organization == right.organization
}
