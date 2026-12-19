//! A page of changes can contain many streams from the same scope.
//! Read and judge each scope once, preserving the page's original order
//! and cursor even when some entries are no longer visible.

use super::{Assets, scopes};
use fastctx_net::directory_index::Indexed;
use fastctx_types::{MachineName, assets::ChangedStream};
use std::collections::HashMap;

pub(super) fn filter(
    assets: &Assets,
    directory: &Indexed<'_>,
    machine: &MachineName,
    streams: &mut Vec<ChangedStream>,
) -> Result<(), String> {
    let mut positions = HashMap::<&str, Vec<usize>>::new();
    for (at, stream) in streams.iter().enumerate() {
        positions.entry(&stream.scope).or_default().push(at);
    }
    let mut allowed = vec![false; streams.len()];
    let positions: Vec<_> = positions.into_iter().collect();
    for batch in positions.chunks(scopes::Page::BATCH) {
        let page = scopes::Page::read(assets, batch.iter().map(|(key, _)| *key))?;
        for (key, rows) in batch {
            let Some(scope) = page.get(assets, key) else { continue };
            let access = page.access(directory, machine, scope)?;
            for &row in rows {
                allowed[row] = access.serves(&streams[row].stream);
            }
        }
    }
    let mut checks = allowed.into_iter();
    streams.retain(|_| checks.next().expect("one decision per stream"));
    Ok(())
}
