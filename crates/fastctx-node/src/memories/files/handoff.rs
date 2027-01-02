//! Only the account ledger, never a copy directory on another machine,
//! supplies memory to the new host. A local-only edit must settle first.
use super::{disk, markdown, paths};
use anyhow::{Context as _, Result, ensure};
use fastctx_platform::disk as fs;
use fastctx_types::{AccountName, access::HubId};
use std::{collections::BTreeMap, path::Path};

pub(crate) fn settled(
    root: &Path,
    hub: &HubId,
    owner: &AccountName,
    opened: jiff::Timestamp,
    scopes: impl Iterator<Item = String>,
) -> Result<()> {
    let base = root.join("memory").join(hub.as_str()).join(paths::owner_id(owner, opened));
    for path in base.ancestors().take(3).collect::<Vec<_>>().into_iter().rev() {
        if !paths::directory(path, false)? {
            return Ok(());
        }
    }
    for scope in scopes {
        let folder = base.join(&scope);
        if !paths::directory(&folder, false)? {
            continue;
        }
        let private = folder.join(".sync");
        if paths::directory(&private, false)? {
            for name in paths::existing(&private)? {
                ensure!(!name.starts_with("adding-"), "a new memory article is not confirmed in {scope}");
            }
            for name in ["paused", "unsaved"] {
                ensure!(
                    paths::existing(&private.join(name))?.is_empty(),
                    "{scope} has an unpublished memory edit, in {}",
                    private.join(name).display()
                );
            }
        }
        let versions = disk::versions(&folder)?;
        let expected: BTreeMap<_, _> = versions
            .entries
            .iter()
            .map(|(id, row)| (disk::name(&scope, *id, row.intro), &row.projected.text))
            .collect();
        for name in paths::existing(&folder)? {
            if !name.ends_with(".md") || name.starts_with('.') {
                continue;
            }
            let path = folder.join(&name);
            let text = expected.get(&name).with_context(|| format!("{} is not synchronized", path.display()))?;
            let m = fs::symlink_metadata(&path)?;
            ensure!(
                m.is_file() && m.len() <= markdown::MAX && text.held_in(&fs::read(&path)?),
                "{} has an unpublished memory edit",
                path.display()
            );
        }
    }
    Ok(())
}
