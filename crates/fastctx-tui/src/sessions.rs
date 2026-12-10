//! How the World's tools stand in the sessions the user opens on this
//! machine, as an interface asks after them (`fastctx_install::apply`). It
//! reads this machine's files, not the World: no node is asked.

pub use fastctx_install::apply::{Standing, Status};

use fastctx_install::apply::{self, Places};

/// How each host here stands.
pub async fn status() -> Result<Status, String> {
    tokio::task::spawn_blocking(|| {
        let places = Places::here().map_err(|error| error.to_string())?;
        apply::status_checked(&places).map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| format!("the work stopped: {error}"))?
}
