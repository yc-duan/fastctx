//! Carry a single login's ledger, never a different login's permissions
//! or this machine's global sidecar. A permanently sealed resident cannot
//! migrate. Evidence of a deleted resident stays read-only.
use crate::{logins::transfer::Profile, records::Rows};
use anyhow::{Result, ensure};
use fastctx_platform::disk;
use fastctx_storage::{Database, Priority, rusqlite::Connection};
use fastctx_types::layout::WorldDir;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeSet, path::Path};

#[derive(Serialize, Deserialize, Clone)]
pub(crate) struct Item {
    family: String,
    key: String,
    value: Value,
}

const FAMILIES: &[&str] = &["risk-auto", "risk-askings", "risk-pauses", "risk-events", "risk-marks", "risk-seals"];
const INDEX: &str = "risk-evidence";

pub(crate) fn extract(world: &WorldDir, db: &Connection, profile: &Profile) -> Result<Vec<Item>> {
    let mut items = vec![];
    let mut events = BTreeSet::new();
    let mut held = BTreeSet::new();
    let mut query = db.prepare(
        "SELECT identity,body FROM conversation_records WHERE conversation='@node' AND family=?1 ORDER BY position",
    )?;
    for &family in FAMILIES {
        let mut rows = query.query([family])?;
        while let Some(row) = rows.next()? {
            let key: String = row.get(0)?;
            let value: Value = serde_json::from_slice(&row.get::<_, Vec<u8>>(1)?)?;
            let login =
                value["login"].as_str().ok_or_else(|| anyhow::anyhow!("cannot identify the login for {family}"))?;
            ensure!(
                !profile.previous.iter().any(|old| old.as_str() == login),
                "another registration of this directory also has a risk ledger; reconcile it first"
            );
            if login != profile.id.as_str() {
                continue;
            }
            match family {
                "risk-events" => {
                    ensure!(
                        !Rows::in_transaction(db, "@node").exists("risk-open", &key)?,
                        "a risk decision has not finished"
                    );
                    events.insert(key.clone());
                }
                "risk-seals" => {
                    let seal: super::Seal = serde_json::from_value(value.clone())?;
                    ensure!(
                        seal.archived && !disk::exists(world.conversation(&seal.resident).about())?,
                        "a sealed or incompletely archived conversation cannot move"
                    );
                    ensure!(
                        disk::is_dir(super::archive::of_login(world, &seal.login).join(super::archive::name(&seal))),
                        "a risk archive is missing; keep the source"
                    );
                }
                "risk-pauses" => {
                    let pause: super::Pause = serde_json::from_value(value.clone())?;
                    if pause.state.paused {
                        held.insert((key.clone(), pause.state.version));
                    }
                }
                _ => {}
            }
            items.push(Item { family: family.into(), key, value });
        }
    }
    let view = super::sidecar::read(world)?;
    for (k, pause) in &view.pauses {
        if pause.login == profile.id || profile.previous.contains(&pause.login) {
            ensure!(held.remove(&(k.clone(), pause.state.version)), "a pause is not settled in the source ledger");
        }
    }
    ensure!(held.is_empty(), "a pause is missing from the source's active view");
    ensure!(
        !view.sealed.values().any(|e| e.login == profile.id || profile.previous.contains(&e.login)),
        "a sealed conversation cannot move"
    );
    if !events.is_empty() {
        let mut rows = query.query([INDEX])?;
        while let Some(row) = rows.next()? {
            let event: String = serde_json::from_slice(&row.get::<_, Vec<u8>>(1)?)?;
            if events.contains(&event) {
                items.push(Item { family: INDEX.into(), key: row.get(0)?, value: Value::String(event) });
            }
        }
    }
    Ok(items)
}

pub(crate) fn check(world: &WorldDir, db: &Connection, profile: &Profile, items: &[Item]) -> Result<()> {
    let rows = Rows::in_transaction(db, "@node");
    let view = super::sidecar::read(world)?;
    ensure!(
        !view.pauses.values().any(|p| p.login == profile.id) && !view.auto.contains_key(profile.id.as_str()),
        "the target has risk decisions for this login"
    );
    for item in items {
        ensure!(
            (FAMILIES.contains(&item.family.as_str()) && item.value["login"] == profile.id.as_str())
                || (item.family == INDEX && item.value.is_string()),
            "invalid login ledger member"
        );
        ensure!(!rows.exists(&item.family, &item.key)?, "conflicting risk history at the destination");
        if item.family == "risk-seals" {
            let seal: super::Seal = serde_json::from_value(item.value.clone())?;
            ensure!(
                !disk::exists(world.conversation(&seal.resident).about())?,
                "a sealed id is in use at the destination"
            );
        }
    }
    Ok(())
}

pub(crate) fn install(world: &WorldDir, db: &Database, items: &mut [Item], dir: &Path) -> Result<()> {
    let mut view = super::sidecar::read(world)?;
    for item in items.iter_mut() {
        if matches!(item.family.as_str(), "risk-pauses" | "risk-auto" | "risk-events") {
            item.value["dir"] = serde_json::to_value(dir)?;
        }
        if item.family == "risk-pauses" {
            let pause: super::Pause = serde_json::from_value(item.value.clone())?;
            if pause.state.paused {
                view.pauses.insert(item.key.clone(), pause);
            }
        }
        if item.family == "risk-auto" {
            view.auto.insert(item.key.clone(), serde_json::from_value(item.value.clone())?);
        }
    }
    // Never let the restored home start before both representations agree.
    super::sidecar::publish(world, &view)?;
    for group in items.chunks(128) {
        let group = group.to_owned();
        let bytes = serde_json::to_vec(&group)?.len();
        db.write_now_at(Priority::Normal, bytes, move |connection| {
            let rows = Rows::in_transaction(connection, "@node");
            for item in group {
                if let Some(earlier) = rows.get::<Value>(&item.family, &item.key)? {
                    if earlier != item.value {
                        return Err(fastctx_storage::Error::new("a risk record changed during recovery"));
                    }
                } else {
                    rows.put(&item.family, &item.key, &item.value)?;
                }
            }
            Ok(())
        })?;
    }
    Ok(())
}
