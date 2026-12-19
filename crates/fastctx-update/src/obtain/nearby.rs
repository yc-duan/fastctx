//! A node on the hub's computer need not join the queue of network
//! downloads. Verify a private copy; the hub can retire its own file.

use super::{Cache, Log, Request, verified};
use fastctx_net::ids::HubId;
use fastctx_types::update::{FailureReason, Problem};
use std::path::Path;

/// A failed signature also rules out downloading the same copy over the
/// network. An unreadable local directory does not.
pub(super) async fn copy(
    request: &Request,
    hub: &HubId,
    cache: &Cache,
    destination: &Path,
    log: &Log,
) -> Result<bool, Problem> {
    let (version, target) = (&request.version, &request.target);
    let path = cache.path(version, target)?;
    let bytes = match tokio::fs::copy(&path, destination).await {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => {
            log(format!("reading {target} of {version} from local hub {hub}: {error}"));
            remove(destination).await?;
            return Ok(false);
        }
    };
    let check = if request.package.size.is_none_or(|size| size == bytes) {
        verified(destination, &request.package.signature, version).await
    } else {
        Err(Problem::new(FailureReason::Signature, format!("unexpected package length ({bytes} bytes)")))
    };
    if let Err(error) = check {
        log(format!("checking {target} of {version} from local hub {hub}: {error}"));
        remove(destination).await?;
        return Err(error);
    }
    log(format!("verified {target} of {version} from the local hub {hub} ({bytes} bytes)"));
    Ok(true)
}

async fn remove(path: &Path) -> Result<(), Problem> {
    match tokio::fs::remove_file(path).await {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(Problem::new(FailureReason::Disk, error.to_string())),
    }
}
