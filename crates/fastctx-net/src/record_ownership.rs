//! A record's readers are independent of the accounts its agent works for.

use crate::authorization::{Action, Lookup, authorize};
use crate::directory::{Directory, Member, Share};
use crate::directory_index::Indexed;
use fastctx_types::{AccountName, MachineName};

/// The opener always owns the record. A non-assisted birth also belongs to
/// the current holders of its originating machine. Administration alone is
/// not ownership, and sharing never grants access to an assisted birth.
pub fn allows<L: Lookup + ?Sized>(
    directory: &L,
    reader: &AccountName,
    openers: &[AccountName],
    shared_on: Option<&MachineName>,
) -> bool {
    directory.find_account(reader).is_some_and(|account| !account.locked)
        && (openers.contains(reader)
            || shared_on.is_some_and(|machine| authorize(directory, reader, Action::Hold(machine)).is_ok()))
}

/// A machine as a birth on it is sealed: its key and the account it is
/// registered under, so neither a newcomer taking its name nor a new owner of
/// the same machine inherits what its earlier holders shared there.
pub fn seal(member: &Member) -> Option<String> {
    member.home.as_ref().map(|home| format!("{}:{home}", member.key))
}

/// A registered, logged-in computer keeps the records of its own account.
/// A shared computer keeps only records belonging to its own holders, never
/// one sharer's private records; a share still waiting for the machine to
/// clear counts already, so the machine clears before it is in force. Managed
/// machines and phones keep no files.
pub fn keeps(directory: &Directory, member: &Member, openers: &[AccountName], shared_on: Option<&MachineName>) -> bool {
    keeps_with(directory, member, openers, shared_on, directory.shares.iter().map(|entry| entry.as_ref()))
}

/// The same rule for repeated checks on a committed directory snapshot.
pub fn keeps_indexed(
    directory: &Indexed<'_>,
    member: &Member,
    openers: &[AccountName],
    shared_on: Option<&MachineName>,
) -> bool {
    let shares = directory.shares_by_machine(&member.name).iter().map(|&at| &*directory.all.shares[at]);
    keeps_with(directory, member, openers, shared_on, shares)
}

fn keeps_with<'a>(
    directory: &impl Lookup,
    member: &Member,
    openers: &[AccountName],
    shared_on: Option<&MachineName>,
    shares: impl Iterator<Item = &'a Share>,
) -> bool {
    !member.managed
        && member.is_machine()
        && member
            .home
            .as_ref()
            .is_some_and(|home| member.logins.contains(home) && allows(directory, home, openers, shared_on))
        && shares
            .filter(|share| {
                share.machine == member.name
                    && (share.pending.is_some()
                        || authorize(directory, &share.account, Action::Hold(&member.name)).is_ok())
            })
            .all(|share| {
                // A waiting share is judged as it will be: a birth on this
                // machine is its holders' already.
                allows(directory, &share.account, openers, shared_on)
                    || (share.pending.is_some()
                        && shared_on.is_some_and(|on| directory.find_member(on).is_some_and(|m| m.name == member.name)))
            })
}
