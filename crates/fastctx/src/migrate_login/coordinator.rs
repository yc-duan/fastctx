//! Operator commands stay on a third computer. Neither the operation's
//! lifetime nor the packet is tied to this terminal connection.
use super::*;
use anyhow::{Result, bail, ensure};
use fastctx_types::{
    Call, Reply,
    login_migration::{Command as Request, Progress, Selection, Stage},
};

pub(super) fn send(machine: &MachineName, request: Request) -> Result<Progress> {
    let (reply, _) =
        crate::ask::call(Call::MigrateLogin { machine: machine.clone().into(), request: Box::new(request) })?;
    let Reply::LoginMigration(report) = reply else { bail!("the local node did not return a login transfer report") };
    Ok(*report)
}

pub(super) fn start(
    select: Select,
    from: MachineName,
    at: Option<std::net::SocketAddr>,
    commit: bool,
    seconds: u64,
) -> Result<()> {
    let operation = fastctx_net::sign::random::<16>()?.iter().map(|v| format!("{v:02x}")).collect::<String>();
    let mut login = Selection {
        operation: operation.clone(),
        source: from,
        destination: select.to,
        agent: select.agent.parse()?,
        home: select.home,
        address: at,
    };
    let target = send(&login.destination, Request::Check { login: login.clone() })?;
    login.address = Some(target.address);
    let source = send(&login.source, Request::Check { login: login.clone() })?;
    ensure!(
        source.registration == target.registration && source.stage == Stage::Ready && target.stage == Stage::Ready,
        "the two machines did not agree on the login transfer; check their network views"
    );
    if let Some(size) = source.estimate {
        let copies = size.saturating_mul(2);
        let minimum = copies.saturating_add((copies / 10).max(256 << 20));
        ensure!(
            target.free >= minimum,
            "{} needs at least {} MiB for staging and install; only {} MiB free",
            target.machine,
            minimum >> 20,
            target.free >> 20
        );
    }
    if !commit {
        println!("{}", serde_json::to_string_pretty(&[source, target])?);
        return Ok(());
    }
    // The id is usable for status and recovery even if either answer is lost.
    eprintln!("login transfer {operation} (direct only), {} -> {}", login.source, login.destination);
    let identity = source.identity.ok_or_else(|| anyhow::anyhow!("the sender did not identify the selected login"))?;
    let begin = Request::Start { login: login.clone(), registration: source.registration, identity };
    let receiving = send(&login.destination, begin.clone())?;
    ensure!(receiving.operation == operation && receiving.stage == Stage::Waiting, "the receiver is not ready");
    let sending = send(&login.source, begin)?;
    super::follow::both(sending, receiving, seconds)
}

pub(super) fn command(machine: MachineName, request: Request) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(&send(&machine, request)?)?);
    Ok(())
}
