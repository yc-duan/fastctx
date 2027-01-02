async fn once(shell: &Shell, call: UpdateCall) -> Result<State, String> {
    match shell.world().call(Call::Update(call)).await.map_err(|error| error.to_string())?.0 {
        Reply::Update(state) => Ok(*state),
        other => Err(format!("the World answered {other:?}")),
    }
}

/// The command-line program `target` (`fastctx-<triple>`) of this
/// application's version, brought here and verified by this computer's
/// node, for another machine: what a remote install uploads to a server.
/// The local path of its archive, which the node holds a while for that.
#[cfg(desktop)]
pub(crate) async fn program_for(shell: &Shell, target: &str) -> Result<std::path::PathBuf, String> {
    let version = env!("CARGO_PKG_VERSION").to_string();
    let state = ask(shell, UpdateCall::Bring { version: version.clone(), target: target.to_string() }).await?;
    state
        .kept
        .iter()
        .find(|kept| kept.version == version && kept.target == target)
        .map(|kept| std::path::PathBuf::from(&kept.path))
        .ok_or_else(|| format!("the node brought {target} of {version} but does not keep it"))
}

#[fastctx_gui_command::command]
pub(crate) async fn update_state(shell: crate::port::State<'_, Shell>) -> Result<State, String> {
    ask(&shell, UpdateCall::State).await
}

#[fastctx_gui_command::command]
pub(crate) async fn update_look(shell: crate::port::State<'_, Shell>) -> Result<State, String> {
    ask(&shell, UpdateCall::Look).await
}

#[fastctx_gui_command::command]
pub(crate) async fn update_set(shell: crate::port::State<'_, Shell>, settings: Settings) -> Result<State, String> {
    ask(&shell, UpdateCall::Set { settings }).await
}

/// Accepts repair without keeping the interface's request open through handover.
#[fastctx_gui_command::command]
pub(crate) async fn update_repair(
    shell: crate::port::State<'_, Shell>,
    version: Option<String>,
) -> Result<State, String> {
    let current = ask(&shell, UpdateCall::State).await?;
    if !current.repair_supported {
        return Err("this World program is too old or does not support local repair".into());
    }
    once(&shell, UpdateCall::Repair { version, id: None }).await
}

/// What this application offers to update to is `version` from now on;
/// none, the newest on its line again.
#[fastctx_gui_command::command]
pub(crate) async fn update_choose(
    shell: crate::port::State<'_, Shell>,
    version: Option<String>,
) -> Result<State, String> {
    ask(&shell, UpdateCall::Choose { version }).await
}

/// Reads or changes the account's update view on its hub.
#[fastctx_gui_command::command]
pub(crate) async fn network_updates(
    shell: crate::port::State<'_, Shell>,
    hub: String,
    account: String,
    request: fastctx_types::update::ViewCall,
) -> Result<fastctx_types::update::ViewReply, String> {
    let hub = hub.parse::<fastctx_types::HubName>().map_err(|e| e.to_string())?;
    let account = account.parse::<fastctx_types::AccountName>().map_err(|e| e.to_string())?;
    match shell.world().call(Call::NetworkUpdates { hub, account, request }).await.map_err(|e| e.to_string())?.0 {
        Reply::NetworkUpdates(reply) => Ok(reply),
        other => Err(format!("the World answered {other:?}")),
    }
}

/// Has `machine_name` update its World program itself.
#[fastctx_gui_command::command]
pub(crate) async fn update_machine(
    shell: crate::port::State<'_, Shell>,
    machine_name: String,
) -> Result<State, String> {
    let machine = fastctx_types::access::Written::try_from(machine_name).map_err(|error| error.to_string())?;
    match shell.world().call(Call::UpdateMachine { machine }).await.map_err(|error| error.to_string())?.0 {
        Reply::Update(state) => Ok(*state),
        other => Err(format!("the World answered {other:?}")),
    }
}

/// Asks `machine_name`, another machine of the network, about its updates:
/// how they stand, a look, its choices, or an update to a release.
#[fastctx_gui_command::command]
pub(crate) async fn machine_updates(
    shell: crate::port::State<'_, Shell>,
    machine_name: String,
    mut update: UpdateCall,
) -> Result<State, String> {
    let machine = fastctx_types::access::Written::try_from(machine_name).map_err(|error| error.to_string())?;
    if matches!(update, UpdateCall::App { .. } | UpdateCall::Fetch { .. } | UpdateCall::Progress { .. }) {
        return Err("only an interface on that machine says what it is or brings packages there".to_string());
    }
    if matches!(update, UpdateCall::Repair { .. }) && !once(&shell, UpdateCall::State).await?.repair_routing {
        return Err("this device's World program is too old to route repair; update it first".into());
    }
    if let UpdateCall::Preferences { auto, relays } = update {
        let local = once(&shell, UpdateCall::State).await?;
        update = if local.preferences {
            UpdateCall::Preferences { auto, relays }
        } else {
            if local.running.as_deref().and_then(fastctx_types::update::release)
                < fastctx_types::update::release(fastctx_types::update::ASKED_SINCE)
            {
                return Err("update the World program on this device before changing remote update settings".into());
            }
            let (reply, _) = shell
                .world()
                .call(Call::MachineUpdates { machine: machine.clone(), update: UpdateCall::State })
                .await
                .map_err(|e| e.to_string())?;
            let Reply::Update(current) = reply else {
                return Err("the machine did not report its update settings".into());
            };
            UpdateCall::Set { settings: current.settings.with_preferences(auto, relays) }
        };
    }
    match shell.world().call(Call::MachineUpdates { machine, update }).await.map_err(|error| error.to_string())?.0 {
        Reply::Update(state) => Ok(*state),
        other => Err(format!("the World answered {other:?}")),
    }
}
