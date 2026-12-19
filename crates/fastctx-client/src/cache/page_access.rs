//! Identity shared by readers on a computer and on a device without a node.

use super::LastPageKey;
use crate::timeline_copy::{conversation_grant, lives_on, read_by};
use fastctx_content::v2::Library;
use fastctx_net::directory::View;
use fastctx_types::{Address, MachineName, ResidentId};

impl LastPageKey {
    /// A display copy is private to one reader and one holding. Do not
    /// choose between ambiguous accounts or retain a host-only copy.
    pub fn for_reader(
        library: &Library,
        view: &View,
        machine: &MachineName,
        resident: &ResidentId,
        revoked: impl Fn(&str) -> bool,
    ) -> Option<Self> {
        let member = view.member(machine)?;
        let logins: Vec<_> = view.me()?.logins.iter().cloned().collect();
        let mut found = None;
        for scope in library.scopes_ending(&format!("/{resident}")).ok()? {
            if scope.hub.as_deref() != Some(view.hub.as_str())
                || revoked(&scope.key)
                || !conversation_grant(&scope)
                || !lives_on(library, &scope, &member.name, Some(&view.directory))
            {
                continue;
            }
            for account in &logins {
                if !read_by(&view.directory, &scope, &logins, Some(account)) {
                    continue;
                }
                if found.is_some() {
                    return None;
                }
                found = Some(Self {
                    hub: view.hub.clone(),
                    address: Address { machine: member.name.clone(), resident: resident.clone() },
                    scope: scope.key.clone(),
                    holding: scope.holding,
                    machine_key: member.key.to_string(),
                    account: account.clone(),
                    opened: view.account(account)?.opened.as_millisecond(),
                });
            }
        }
        found
    }
}
