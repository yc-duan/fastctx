//! User operations independent of the platform and window.

use super::*;

/// A project's overview: its map, and who is in its town now.
#[derive(Serialize)]
pub(crate) struct Project {
    map: MapView,
    who: WorldWho,
}

#[fastctx_gui_command::command]
pub(crate) async fn project(shell: crate::port::State<'_, Shell>, town: String) -> Result<Project, String> {
    let town = TownName::try_from(town).map_err(|error| error.to_string())?;
    let world = shell.world();
    let (map, who) = tokio::join!(world.map(Some(town.clone())), world.who(Some(town), true));
    Ok(Project { map: map.map_err(|error| error.to_string())?, who: who.map_err(|error| error.to_string())? })
}

/// What happened in the World after a moment, as each machine's records
/// say now; the whole World, or one project's machines.
#[fastctx_gui_command::command]
pub(crate) async fn since(
    shell: crate::port::State<'_, Shell>,
    since: String,
    town: Option<String>,
    recent: Option<fastctx_types::since::Recent>,
) -> Result<fastctx_types::since::WorldSince, String> {
    let since: jiff::Timestamp = since.parse().map_err(|error: jiff::Error| error.to_string())?;
    let town = town.map(|town| TownName::try_from(town).map_err(|error| error.to_string())).transpose()?;
    let world = shell.world();
    match recent {
        Some(wanted) => world.recent_turns(since, wanted).await,
        None => world.since(since, town).await,
    }
    .map_err(|error| error.to_string())
}

/// The agents each machine can start, as their official programs say:
/// one machine, or every machine in the World.
#[fastctx_gui_command::command]
pub(crate) async fn agents(
    shell: crate::port::State<'_, Shell>,
    machine_name: Option<String>,
    at_once: Option<bool>,
) -> Result<fastctx_types::agents::WorldAgents, String> {
    let machine = machine(machine_name)?;
    // What is known of each machine at once, for a page that follows the
    // logins topic for the rest (`Call::Agents::at_once`); else each waited on.
    let world = shell.world();
    if at_once.unwrap_or(false) { world.agents_at_once(machine).await } else { world.agents(machine).await }
        .map_err(|error| error.to_string())
}

/// Stops a job the user chose, on the machine it runs on: the World tells
/// the agent that started it that the user stopped it.
#[fastctx_gui_command::command]
pub(crate) async fn stop_job(
    shell: crate::port::State<'_, Shell>,
    job: String,
    machine_name: Option<String>,
) -> Result<(), String> {
    let job = job.parse().map_err(|error| format!("{error}"))?;
    shell.world().stop_job(job, machine(machine_name)?).await.map_err(|error| error.to_string())
}

/// Names of files for an `@` in the user's words, found on `machine_name`
/// (this node when absent) in the places the request's scope allows.
#[fastctx_gui_command::command]
pub(crate) async fn find_files(
    shell: crate::port::State<'_, Shell>,
    machine_name: Option<String>,
    request: FileSearchRequest,
) -> Result<FileSearchReply, String> {
    shell.world().find_files(machine(machine_name)?, request).await.map_err(|error| error.to_string())
}

/// The folders in a folder of `machine_name` (this node when absent), for
/// pointing a conversation at some; with no `path`, where a choice starts.
/// A failure keeps its code: a folder macOS keeps private is said so.
#[fastctx_gui_command::command]
pub(crate) async fn folders(
    shell: crate::port::State<'_, Shell>,
    machine_name: Option<String>,
    path: Option<String>,
    cursor: Option<String>,
    include_files: Option<bool>,
) -> Result<fastctx_types::focus::Folders, fastctx_types::ipc::Failure> {
    let machine = machine(machine_name).map_err(fastctx_types::ipc::Failure::new)?;
    shell.world().directory_page(machine, path, cursor, include_files.unwrap_or(false)).await.map_err(|error| {
        match error {
            fastctx_client::world::Error::Call(fastctx_client::CallError::Failed(failure)) => failure,
            other => fastctx_types::ipc::Failure::new(other.to_string()),
        }
    })
}

/// How `machine_name` (this computer when absent) is doing, for its details
/// page; its lines' history only after `after`, when given.
#[fastctx_gui_command::command]
pub(crate) async fn machine_stats(
    shell: crate::port::State<'_, Shell>,
    machine_name: Option<String>,
    after: Option<jiff::Timestamp>,
    seen: Option<fastctx_types::stats::StatsSeen>,
) -> Result<fastctx_types::stats::MachineStats, String> {
    shell.world().stats(machine(machine_name)?, after, seen).await.map_err(|error| error.to_string())
}

/// What `machine_name` (this computer when absent) keeps free in memory for
/// its agents; sets it first when `bytes` is given.
#[fastctx_gui_command::command]
pub(crate) async fn machine_memory_room(
    shell: crate::port::State<'_, Shell>,
    machine_name: Option<String>,
    bytes: Option<u64>,
) -> Result<u64, String> {
    shell.world().memory_room(machine(machine_name)?, bytes).await.map_err(|error| error.to_string())
}

/// Archives a conversation or brings it back, lets it sleep, wakes it or
/// moves it to another project, or points it at machines and folders, as
/// the user; each stage is answered as it went.
#[fastctx_gui_command::command]
pub(crate) async fn manage(
    shell: crate::port::State<'_, Shell>,
    resident_id: String,
    machine_name: Option<String>,
    action: Management,
) -> Result<Managed, String> {
    let (_, managed) = shell
        .world()
        .manage(resident(resident_id)?, machine(machine_name)?, action)
        .await
        .map_err(|error| error.to_string())?;
    Ok(managed)
}

/// Deletes a conversation from every machine and device keeping something
/// of it (`world-colleagues.md`, 用户在任何地方和居民说话).
#[fastctx_gui_command::command]
pub(crate) async fn forget_conversation(
    shell: crate::port::State<'_, Shell>,
    resident_id: String,
    machine_name: String,
) -> Result<fastctx_types::management::Forgetting, String> {
    let machine = machine(Some(machine_name))?.ok_or("a conversation's machine is named")?;
    shell.world().forget_conversation(resident(resident_id)?, machine).await.map_err(|error| error.to_string())
}

/// What Claude Code on a machine records of the user's consent to running
/// the World's sessions without approvals, after the user's word on it.
#[derive(serde::Serialize)]
pub(crate) struct ClaudeConsent {
    accepted: bool,
    changed: bool,
}

/// The user's word, given in the interface, on Claude Code's
/// bypass-permissions consent on one machine.
#[fastctx_gui_command::command]
pub(crate) async fn claude_consent(
    shell: crate::port::State<'_, Shell>,
    machine_name: String,
    accept: bool,
    home: Option<std::path::PathBuf>,
) -> Result<ClaudeConsent, String> {
    let machine = machine_name.parse().map_err(|error| format!("{error}"))?;
    let (accepted, changed) =
        shell.world().claude_consent(machine, accept, home).await.map_err(|error| error.to_string())?;
    Ok(ClaudeConsent { accepted, changed })
}

/// Does something to a resident's conversation for the user, besides
/// speaking into it.
#[fastctx_gui_command::command]
pub(crate) async fn control(
    shell: crate::port::State<'_, Shell>,
    resident_id: String,
    machine_name: Option<String>,
    control: Control,
) -> Result<Controlled, String> {
    let (_, controlled) = shell
        .world()
        .control(resident(resident_id)?, machine(machine_name)?, control)
        .await
        .map_err(|error| error.to_string())?;
    Ok(controlled)
}

/// What a resident's conversation offers now.
#[fastctx_gui_command::command]
pub(crate) async fn offers(
    shell: crate::port::State<'_, Shell>,
    resident_id: String,
    machine_name: Option<String>,
) -> Result<Offers, String> {
    let (_, offers) = shell
        .world()
        .offers(resident(resident_id)?, machine(machine_name)?)
        .await
        .map_err(|error| error.to_string())?;
    Ok(offers)
}

/// Residents or jobs in detail, by id, from every machine that has them.
#[fastctx_gui_command::command]
pub(crate) async fn look(shell: crate::port::State<'_, Shell>, ids: Vec<String>) -> Result<Vec<LookedUp>, String> {
    shell.world().look(ids).await.map_err(|error| error.to_string())
}

/// A version of a town's record, as the World stamped it.
#[derive(Serialize)]
pub(crate) struct TownRecord {
    town: TownName,
    record: Record,
    opened: Stamp,
}

fn town(name: String) -> Result<TownName, String> {
    TownName::try_from(name).map_err(|error| error.to_string())
}

/// Opens a project with the first version of its record, in the account
/// named, of the hub named, or in the one account this computer is in.
#[fastctx_gui_command::command]
pub(crate) async fn project_new(
    shell: crate::port::State<'_, Shell>,
    name: String,
    fields: RecordFields,
    account_name: Option<String>,
    hub_name: Option<String>,
) -> Result<TownRecord, String> {
    let account =
        account_name.map(fastctx_types::AccountName::try_from).transpose().map_err(|error| error.to_string())?;
    let hub = hub_name.map(fastctx_types::HubName::try_from).transpose().map_err(|error| error.to_string())?;
    let made = shell.world().open_town(town(name)?, fields, account, hub).await.map_err(|error| error.to_string())?;
    Ok(TownRecord { town: made.town, record: made.record, opened: made.opened })
}

/// Writes the next version of a project's record; what is not given stays.
#[fastctx_gui_command::command]
pub(crate) async fn project_edit(
    shell: crate::port::State<'_, Shell>,
    name: String,
    fields: RecordFields,
) -> Result<TownRecord, String> {
    let made = shell.world().edit_town(Some(town(name)?), fields).await.map_err(|error| error.to_string())?;
    Ok(TownRecord { town: made.town, record: made.record, opened: made.opened })
}
