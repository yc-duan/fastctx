//! Resume local setup after service installation or the first login
//! stopped. Never change the existing network or its administrator.

use crate::{Store, store};
use fastctx_types::{AccountName, HubName};
use std::{net::SocketAddr, path::Path};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setup {
    New,
    Dissolved,
    Existing,
}

/// An explicit retry must describe the original network. A different
/// address needs an administrator action, not a new password or login.
pub fn setup(
    dir: &Path,
    name: &HubName,
    admin: &AccountName,
    public: &[SocketAddr],
    listen: SocketAddr,
) -> anyhow::Result<Setup> {
    anyhow::ensure!(
        listen.port() != 0 && !public.is_empty() && public.iter().all(|address| address.port() != 0),
        "choose a hub port from 1 to 65535"
    );
    if !fastctx_platform::disk::exists(Store::hub_file(dir))?
        && !fastctx_platform::disk::exists(dir.join(store::shelf::FILE))?
    {
        return Ok(Setup::New);
    }
    let (hub, _) = crate::describe(dir)?;
    if hub.dissolved.is_some() {
        return Ok(Setup::Dissolved);
    }
    anyhow::ensure!(hub.name == *name, "this computer already hosts the network {}", hub.name);
    let same_addresses = hub.public.len() == public.len()
        && hub.public.iter().all(|address| public.contains(address))
        && public.iter().all(|address| hub.public.contains(address));
    anyhow::ensure!(
        same_addresses && hub.listen == listen,
        "this network already listens on {} with public addresses {}",
        hub.listen,
        hub.public.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ")
    );
    let directory = Store::read_directory(dir)?;
    anyhow::ensure!(
        directory.account(admin).is_some_and(|account| account.level == fastctx_net::directory::Level::Super),
        "use this network's existing administrator account"
    );
    Ok(Setup::Existing)
}
