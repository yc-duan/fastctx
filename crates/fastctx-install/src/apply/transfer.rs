//! Only one integration receipt travels. Machine-wide cleanup rights and
//! other homes' receipts stay behind. The caller holds both maintenance locks.
use super::{Created, Error, Host, Places, PluginRecord, Record, Snapshot, homes, io, read_plugin_record, state, text};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Integration {
    host: Host,
    record: Record,
    plugin: Option<PluginRecord>,
}

fn load(places: &Places) -> Result<homes::Records, Error> {
    homes::Records::read(&Snapshot::read(places.record())?, places)
}

pub fn export(places: &Places, host: Host) -> Result<Integration, Error> {
    let mut record = load(places)?.selected(places, host.only())?;
    record.created = Created::default();
    let plugin = if host == Host::Claude {
        if state::receipt(places)?.1.is_some() {
            return Err(Error::Io(
                "the Claude login still has a connection-only receipt; finish opening its workbench first".into(),
            ));
        }
        read_plugin_record(&homes::plugin_record(places)?, &places.claude_home.join("settings.json"), &record)?
    } else {
        None
    };
    if record.holds_nothing() || plugin.as_ref().is_some_and(|p| p.operation.is_some()) {
        return Err(Error::Io("the selected login has no settled integration".into()));
    }
    Ok(Integration { host, record, plugin })
}

fn save(places: &Places, records: &homes::Records) -> Result<(), Error> {
    let bytes = serde_json::to_vec_pretty(records).map_err(|e| Error::Io(e.to_string()))?;
    fastctx_platform::publish(&places.record(), &bytes, fastctx_platform::Permissions::Private)
        .map_err(io("keeping the login's integration"))
}

fn bind(record: &mut Record, home: &Path) {
    if let Some(receipt) = &mut record.codex {
        receipt.bind_home(home);
    }
    if let Some(receipt) = &mut record.claude_md {
        receipt.path = text(&home.join("CLAUDE.md"));
    }
    if let Some(receipt) = &mut record.claude_tools {
        receipt.bind_home(home);
    }
}

/// Rebind the selected integration to the receiver's executable and marketplace.
/// This runs in a disposable copy. The normal refresh path rightly refuses
/// to take over a foreign command in an arbitrary synchronized config.
pub fn prepare(
    places: &Places,
    source_world: &Path,
    staged: &Path,
    home: &Path,
    incoming: &mut Integration,
) -> Result<(), Error> {
    if incoming.host == Host::Claude {
        if let Some(plugin) = &mut incoming.plugin {
            plugin
                .receipt
                .rebind(&super::ClaudePlan::new(source_world), &super::ClaudePlan::new(&places.world))
                .map_err(Error::Claude)?;
        }
        return Ok(());
    }
    let config = Snapshot::read(staged.join("config.toml"))?;
    let agents = Snapshot::read(staged.join("AGENTS.md"))?;
    bind(&mut incoming.record, home);
    let prior = incoming.record.codex.as_ref().ok_or_else(|| Error::Io("missing Codex integration".into()))?;
    let config_name = text(&home.join("config.toml"));
    let agents_name = text(&home.join("AGENTS.md"));
    let mut plan = super::codex_plan(places, &places.installed(), Some(prior));
    plan.workbench = true;
    let applied = crate::codex::apply(
        crate::File { path: &config_name, bytes: config.bytes() },
        crate::File { path: &agents_name, bytes: agents.bytes() },
        &plan,
        &crate::briefing::guidance(true),
        crate::codex::Ownership::Current(prior),
        super::Approval::Require,
    )?;
    for (snapshot, bytes) in [(&config, applied.config), (&agents, applied.agents)] {
        if snapshot.bytes() != Some(bytes.as_slice()) {
            fastctx_platform::publish(snapshot.path(), &bytes, fastctx_platform::Permissions::Private)
                .map_err(io("rebinding the transferred Codex integration"))?;
        }
    }
    incoming.record.codex = Some(applied.receipt);
    Ok(())
}

pub fn install(places: &Places, host: Host, mut incoming: Integration) -> Result<(), Error> {
    if incoming.host != host
        || incoming.record.holds_nothing()
        || incoming.plugin.as_ref().is_some_and(|p| p.operation.is_some())
    {
        return Err(Error::Io("mismatched or unfinished login integration".into()));
    }
    let mut records = load(places)?;
    let mut current = records.selected(places, host.only())?;
    let home = match host {
        Host::Codex => &places.codex_home,
        Host::Claude => &places.claude_home,
    };
    bind(&mut incoming.record, home);
    incoming.record.created = std::mem::take(&mut current.created);
    if !current.holds_nothing() {
        current.created = incoming.record.created.clone();
        if serde_json::to_value(current).ok() != serde_json::to_value(&incoming.record).ok() {
            return Err(Error::Io("a different integration already uses the destination".into()));
        }
    }
    if let Some(mut plugin) = incoming.plugin {
        plugin.settings_path = Some(home.join("settings.json"));
        let path = homes::plugin_record(places)?;
        let bytes = serde_json::to_vec_pretty(&plugin).map_err(|e| Error::Io(e.to_string()))?;
        if path.try_exists().map_err(io("checking the plugin receipt"))? {
            if fastctx_platform::disk::read(&path).map_err(io("reading the plugin receipt"))? != bytes {
                return Err(Error::Io("the destination has another plugin receipt".into()));
            }
        } else {
            fastctx_platform::publish_new(&path, &bytes, fastctx_platform::Permissions::Private)
                .map_err(io("keeping the plugin receipt"))?;
        }
    }
    records.update(places, host.only(), &incoming.record)?;
    save(places, &records)
}

/// The original configuration stays in the private backup. In particular,
/// this never runs a host program against a login that has already left.
pub fn retire(places: &Places, host: Host) -> Result<(), Error> {
    let mut records = load(places)?;
    let selected = records.selected(places, host.only())?;
    if host == Host::Claude {
        let plugin = homes::plugin_record(places)?;
        if plugin.try_exists().map_err(io("checking the old plugin receipt"))? {
            fastctx_platform::disk::remove_file(&plugin).map_err(io("retiring the plugin receipt"))?;
        }
    }
    if !selected.holds_nothing() {
        let empty = Record { created: selected.created, ..Record::default() };
        records.update(places, host.only(), &empty)?;
        save(places, &records)?;
    }
    Ok(())
}
