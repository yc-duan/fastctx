//! Validate device choices against the directory at the revision being changed.

use super::{AccountName, Record, Value};
use fastctx_net::directory::Directory;
use fastctx_net::storage::{computer, id, owned};
use fastctx_types::storage::Policy;
use std::collections::BTreeSet;

pub(super) fn check(
    directory: &Directory,
    account: &AccountName,
    body: &Value,
    previous: Option<&Record>,
) -> Result<(), String> {
    let parse = |body| serde_json::from_value::<Policy>(body).map_err(|e| e.to_string());
    let policy = parse(body.clone())?;
    policy.validate()?;
    let prior = previous.map(|r| parse(r.body.clone())).transpose()?.unwrap_or_default();

    // A departed computer is never a new destination. Keep a previous
    // choice intact until explicitly replaced, even if both roles were
    // lost at once. Uploads still require present ownership.
    for (selected, old) in [(&policy.archive, &prior.archive), (&policy.computer, &prior.computer)] {
        if let Some(key) = selected
            && selected != old
            && computer(directory, account, key).is_none()
        {
            return Err("choose a computer owned by this account".into());
        }
    }
    let devices: BTreeSet<_> =
        directory.members.iter().filter(|m| owned(m, account)).map(|member| id(member)).collect();
    if policy.devices.keys().chain(policy.pinned.keys()).any(|key| !devices.contains(key)) {
        return Err("the device no longer belongs to this account".into());
    }
    Ok(())
}
