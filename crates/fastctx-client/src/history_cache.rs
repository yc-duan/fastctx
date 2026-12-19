//! Reclaim only the history left after all of the local readers have
//! made their selections. An active source, a pin and a pending write
//! each take precedence over a size or age preference.

use crate::history_storage::last_activity;
use fastctx_content::v2::{Dropped, HeldScope, Library};
use fastctx_types::{
    data::{Cleared, CopyHeld},
    storage::Policy,
};
use std::collections::BTreeSet;

pub fn clear<'a>(
    library: &Library,
    scopes: impl IntoIterator<Item = &'a HeldScope>,
    device: [u8; 32],
    apply: bool,
    permitted: impl Fn(&HeldScope) -> bool,
) -> Result<Cleared, String> {
    let mut cleared = Cleared { applied: apply, scopes: 0, bytes: 0, kept: Vec::new(), keys: Vec::new(), failed: None };
    for scope in scopes {
        let release = || -> Result<_, String> {
            let bytes = library.history_size(scope).map_err(|e| e.to_string())?.bytes();
            if bytes == 0 {
                return Ok(None);
            }
            let keep = if !permitted(scope) {
                Some("its history is in use here".into())
            } else if apply {
                match library.release_history(scope, &device).map_err(|e| e.to_string())? {
                    Dropped::Gone => None,
                    Dropped::Kept(why) => Some(why),
                }
            } else {
                library.copy_kept(&scope.key, scope.holding, &device).map_err(|e| e.to_string())?
            };
            Ok(Some((keep, bytes)))
        };
        match release() {
            Ok(None) => {}
            Ok(Some((Some(why), _))) => cleared.kept.push((scope.key.clone(), why)),
            Ok(Some((None, bytes))) => {
                cleared.keys.push(CopyHeld { scope: scope.key.clone(), holding: scope.holding });
                cleared.scopes += 1;
                cleared.bytes += bytes;
            }
            Err(error) if !apply || cleared.scopes == 0 => return Err(error),
            Err(error) => {
                cleared.failed = Some(error);
                break;
            }
        }
    }
    Ok(cleared)
}

/// Choose the oldest inactive conversations first. Unknown activity
/// alone is never an expiration. Keep one pass short on a large library.
pub fn expired<'a>(
    library: &Library,
    policy: &Policy,
    scopes: impl Iterator<Item = &'a HeldScope>,
    device: &[u8; 32],
) -> Result<BTreeSet<(String, i64)>, String> {
    let mut chosen = BTreeSet::new();
    if policy.cache_days.is_none() && policy.cache_mib.is_none() {
        return Ok(chosen);
    }
    let mut all = Vec::new();
    let mut total = 0u64;
    let max = policy.cache_mib.map(|mib| mib.saturating_mul(1 << 20)).unwrap_or(u64::MAX);
    let before = policy.cache_days.map(|days| jiff::Timestamp::now().as_millisecond() - i64::from(days) * 86_400_000);
    for scope in scopes {
        let active = last_activity(library, &scope.key);
        if max == u64::MAX && before.zip(active).is_none_or(|(cutoff, at)| at >= cutoff) {
            continue;
        }
        let bytes = library.history_size(scope).map_err(|e| e.to_string())?.bytes();
        if bytes > 0 {
            total = total.saturating_add(bytes);
            all.push((active.unwrap_or(i64::MAX), scope, bytes));
        }
    }
    all.sort_by_key(|(at, _, _)| *at);
    for (at, scope, bytes) in all {
        if total <= max && before.is_none_or(|cutoff| at >= cutoff) {
            break;
        }
        if library.copy_kept(&scope.key, scope.holding, device).map_err(|e| e.to_string())?.is_some() {
            continue;
        }
        chosen.insert((scope.key.clone(), scope.holding));
        total = total.saturating_sub(bytes);
        if chosen.len() >= 24 {
            break;
        }
    }
    Ok(chosen)
}
