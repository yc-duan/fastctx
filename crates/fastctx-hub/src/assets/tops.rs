//! Confirm device progress without materializing a page of stream changes.
//! The caller follows up individually on every library we could not check.

use super::{Assets, owners::Owner};
use fastctx_types::{
    MachineName,
    assets::{Reply, TOPS_A_TIME, Top},
};
use std::io;

pub(super) fn answer(
    assets: &Assets,
    machine: &MachineName,
    owners: Vec<String>,
    known: Vec<(String, u64)>,
) -> Result<Reply, String> {
    if owners.len() > TOPS_A_TIME || (!known.is_empty() && known.len() != owners.len()) {
        return Err(format!("supply at most {TOPS_A_TIME} owner libraries with one mark each or no marks"));
    }
    let mut tops = Vec::new();
    let mut unchanged = Vec::new();
    for (index, key) in owners.into_iter().enumerate() {
        let Some(owner) = Owner::from_key(&key) else { continue };
        let Ok(top) = read(assets, &owner, key) else { continue };
        assets.follows(&owner, machine);
        if known.get(index).is_some_and(|(generation, change)| {
            !top.generation.is_empty() && top.generation == *generation && top.top == *change
        }) {
            unchanged.push(index as u16);
        } else {
            tops.push(top);
        }
    }
    fastctx_platform::readings::counter("hub.assets.tops.unchanged").add(unchanged.len() as u64);
    Ok(Reply::Tops { tops, unchanged })
}

fn read(assets: &Assets, owner: &Owner, key: String) -> io::Result<Top> {
    let latest = if let Some(latest) = assets.shut_at(owner)? {
        latest
    } else if !assets.has_library(owner) {
        return Ok(Top { owner: key, generation: String::new(), top: 0, top_at: 0 });
    } else {
        assets.library(owner)?.current_top().map_err(io::Error::other)?
    };
    Ok(Top { owner: key, generation: latest.generation, top: latest.change, top_at: latest.at })
}
