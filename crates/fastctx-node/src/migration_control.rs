//! Migration control carries no login files. An owner can initiate it
//! from a third computer, including through their own workbench. Only
//! private computers of the same account may coordinate or participate.
use crate::{Node, admission::Asker};
use fastctx_net::link::Link;
use fastctx_types::{
    access::{Acting, Purpose, Written},
    ipc::Failure,
    login_migration::{Command, Progress},
    remote::{RemoteCall, RemoteReply},
};
use std::sync::Arc;

pub(crate) async fn forward(
    node: &Arc<Node>,
    acting: &Acting,
    machine: Written,
    request: Box<Command>,
) -> Result<Box<Progress>, Failure> {
    if node.is_here(&machine) {
        return Err(Failure::refused("use a third computer to manage a login move"));
    }
    let (link, account) =
        node.speaking(acting, &machine, Purpose::Hands).await.map_err(crate::authorization::call_failure)?;
    let view = crate::authorization::current_view(&link)?;
    if !view.login_transfer
        || !fastctx_net::memories::private(&view, &account, &view.me)
        || !fastctx_net::memories::private(&view, &account, &machine.name)
    {
        return Err(Failure::refused("use private computers of the same owner and an updated hub"));
    }
    let operation = request.operation().to_owned();
    if !fastctx_net::login_transfer::valid_operation(&operation) {
        return Err(Failure::refused("invalid login transfer id"));
    }
    // Ask using the earlier, universally understood facts call. Never
    // send a maintenance opcode to an older node on a mixed network.
    let facts = crate::facts::declared(node, &link, &machine.name, &account)
        .await
        .map_err(crate::authorization::call_failure)??;
    if !matches!(facts,RemoteReply::Facts(f) if f.os=="linux" && f.version==env!("CARGO_PKG_VERSION")) {
        return Err(Failure::refused(format!(
            "{} must run the same Linux Fastctx release as the controller",
            machine.name
        )));
    }
    match link
        .call(&machine.name, &account, Purpose::Hands, RemoteCall::MigrateLogin { request })
        .await
        .map_err(crate::authorization::call_failure)??
    {
        RemoteReply::LoginMigration(report) if report.operation == operation && report.machine == machine.name => {
            Ok(report)
        }
        _ => Err(Failure::new("unexpected reply to a login transfer request")),
    }
}

pub(crate) async fn receive(
    node: &Arc<Node>,
    link: &Arc<Link>,
    asker: &Asker,
    request: Command,
) -> Result<Box<Progress>, Failure> {
    let view = crate::authorization::current_view(link)?;
    if !asker.hands
        || !view.login_transfer
        || view.hub != asker.hub
        || !fastctx_net::memories::private(&view, &asker.account, &view.me)
        || !fastctx_net::memories::private(&view, &asker.account, &asker.machine)
        || !view.member(&asker.machine).is_some_and(|m| m.is_machine() && m.logins.len() == 1)
        || view.is_me(&asker.machine)
        || !fastctx_net::login_transfer::valid_operation(request.operation())
    {
        return Err(Failure::refused("the operator and both endpoints must be private computers of the same owner"));
    }
    #[cfg(target_os = "linux")]
    return crate::login_transfer::managed::control(node, link, asker, request)
        .await
        .map(Box::new)
        .map_err(|e| Failure::not_run(format!("{e:#}")));
    #[cfg(not(target_os = "linux"))]
    {
        let _ = node;
        Err(Failure::refused("transfer endpoints must run Linux"))
    }
}
