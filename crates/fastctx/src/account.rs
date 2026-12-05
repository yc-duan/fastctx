//! `fastctx account`: a network's accounts as its super administrator keeps
//! them, opening, locking, deleting them, their roles and passwords, and an
//! account agreeing to become a member.

use clap::{Args, Subcommand};
use fastctx_types::accounts::AccountChange;
use fastctx_types::{AccountName, Call, HubName, Reply};

#[derive(Args)]
pub struct AccountArgs {
    /// The network, where this computer is on several.
    #[arg(long, global = true)]
    hub: Option<HubName>,
    /// The account to act as, one logged in on this computer: the network's
    /// super administrator for another account.
    #[arg(long = "as", global = true)]
    by: Option<AccountName>,
    #[command(subcommand)]
    command: AccountCommand,
}

#[derive(Subcommand)]
enum AccountCommand {
    /// Open an account: a member's, or a visitor's with --visitor. Its first
    /// password is read from standard input, or asked for here.
    New {
        name: AccountName,
        #[arg(long)]
        visitor: bool,
    },
    /// Set the password of the account acted as, or, as the super
    /// administrator, of another; read from standard input, or asked for.
    Password { account: Option<AccountName> },
    /// Lock an account: none of its devices comes in until it is unlocked.
    Lock { account: AccountName },
    /// Unlock an account.
    Unlock { account: AccountName },
    /// Make an account a visitor at once, or ask it to become a member,
    /// which it agrees to with `fastctx account accept`.
    Role {
        account: AccountName,
        #[arg(value_parser = ["member", "visitor"])]
        role: String,
    },
    /// Agree to become a member, as the super administrator asked.
    Accept,
    /// Decline to become a member.
    Decline,
    /// Hand being the network's super administrator to another account; the
    /// account acted as becomes a member.
    Transfer { to: AccountName },
    /// Delete an account and what it keeps at the hub, naming it.
    Delete { account: AccountName },
}

pub fn run(args: AccountArgs) -> anyhow::Result<()> {
    use AccountCommand as A;
    let seen = crate::targets::network(args.hub.as_ref())?;
    let by = crate::world::account_or_owner(Some(&seen.name), args.by, None)?;
    let (change, said) = match args.command {
        A::New { name, visitor } => {
            let password = crate::secret::new_password(&format!("the first password of {name}: "))?;
            let said = format!("{name} is opened, as a {}", if visitor { "visitor" } else { "member" });
            (AccountChange::OpenAccount { name, password, visitor }, said)
        }
        A::Password { account } => {
            let target = account.unwrap_or_else(|| by.clone());
            let password = crate::secret::new_password(&format!("the new password of {target}: "))?;
            let said = format!("the password of {target} is changed");
            (AccountChange::SetPassword { target, password }, said)
        }
        A::Lock { account } => {
            let said = format!("{account} is locked");
            (AccountChange::SetAccount { name: account, locked: true }, said)
        }
        A::Unlock { account } => {
            let said = format!("{account} is unlocked");
            (AccountChange::SetAccount { name: account, locked: false }, said)
        }
        A::Role { account, role } => {
            let visitor = role == "visitor";
            let said = if visitor {
                format!("{account} is a visitor")
            } else {
                format!("{account} is asked to become a member")
            };
            (AccountChange::SetRole { name: account, visitor }, said)
        }
        A::Accept => (AccountChange::AcceptRole { accept: true }, format!("{by} is a member")),
        A::Decline => (AccountChange::AcceptRole { accept: false }, format!("{by} stays as it is")),
        A::Transfer { to } => {
            let said = format!("{to} is the super administrator of {}", seen.name);
            (AccountChange::Transfer { to }, said)
        }
        A::Delete { account } => {
            // What is deleted is the account as it is now, never one opened
            // again under its name meanwhile.
            let opened = seen.accounts.iter().find(|seen| seen.name == account).map(|seen| seen.opened);
            let said = format!("{account} is deleted");
            (AccountChange::DeleteAccount { name: account, opened }, said)
        }
    };
    match crate::ask::call(Call::Account { hub: Some(seen.name.clone()), account: by, change })?.0 {
        Reply::Changed { .. } | Reply::Done => {
            println!("{said}");
            Ok(())
        }
        other => anyhow::bail!("the node answered something else: {other:?}"),
    }
}
