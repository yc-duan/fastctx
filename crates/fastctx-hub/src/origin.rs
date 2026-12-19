//! A request retains its member identity across asynchronous work. Names can be
//! reused; authority belongs to the key that authenticated the original request.

use fastctx_net::{directory::Directory, sign::PublicKey};
use fastctx_types::{AccountName, MachineName};

#[derive(Clone)]
pub(crate) struct Origin {
    pub name: MachineName,
    pub key: PublicKey,
}
impl Origin {
    pub(crate) fn check(&self, directory: &Directory) -> Result<(), String> {
        self.check_key(directory.member(&self.name))
    }

    pub(crate) fn check_indexed(&self, directory: &fastctx_net::directory_index::Indexed<'_>) -> Result<(), String> {
        self.check_key(directory.member(&self.name))
    }

    fn check_key(&self, member: Option<&fastctx_net::directory::Member>) -> Result<(), String> {
        if member.is_none_or(|member| member.key != self.key) {
            return Err("the requesting member was removed or replaced".into());
        }
        Ok(())
    }
}
impl std::ops::Deref for Origin {
    type Target = MachineName;
    fn deref(&self) -> &Self::Target {
        &self.name
    }
}
impl std::fmt::Display for Origin {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.name.fmt(out)
    }
}

/// A queued read or write belongs to the account in the directory when
/// it arrived. A later registration with the same name cannot inherit it.
pub(crate) struct Actor {
    from: Origin,
    account: AccountName,
    opened: Option<jiff::Timestamp>,
}

impl Origin {
    pub(crate) fn acting(&self, hub: &crate::Hub, account: &AccountName) -> Actor {
        let store = hub.store();
        let index = store.indexed();
        let opened = index
            .authorize(account, fastctx_net::authorization::Action::ActFor(self))
            .ok()
            .and_then(|()| index.account(account))
            .map(|a| a.opened);
        Actor { from: self.clone(), account: account.clone(), opened }
    }
}

impl Actor {
    pub(crate) fn check(&self, hub: &crate::Hub) -> Result<(), String> {
        let Some(opened) = self.opened else { return Err("the requesting account was unavailable".into()) };
        crate::account_records::authorized(hub, &self.from.name, &self.from.key, &self.account, opened)
    }

    pub(crate) async fn through<T>(
        &self,
        hub: &crate::Hub,
        work: impl Future<Output = Result<T, String>>,
    ) -> Result<T, String> {
        self.check(hub)?;
        let answer = work.await;
        self.check(hub)?;
        answer
    }
}
