//! Where an account's user-level files are on this computer (`design-3`, 2):
//! its skills, subagents and prompts, each a folder under `~/.fastctx/` named
//! for its kind — `skills`, `agents`, `prompts` — for the first network that
//! took them, and `<kind>.<network>` for another. A network's folders are
//! bound to the account they are for, by when it was opened; bound to an
//! account they are no longer for (the account made again under its name),
//! they are moved aside whole, and what waited in them is not taken in.
//!
//! They are kept on the computers the account owns alone: registered to it,
//! with the account logged in there (`placement::owned`).

use crate::Node;
use fastctx_net::link::Link;
use fastctx_types::AccountName;
use serde::{Deserialize, Serialize};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The kinds of user-level files, as their folders are named.
pub(crate) const KINDS: [&str; 3] = ["skills", "agents", "prompts"];

/// Whose files a network's folders hold: the account of a network, by when
/// it was opened.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Binding {
    pub hub: String,
    pub account: String,
    pub opened: i64,
}

/// A binding as kept, with what follows each kind's name in its folders.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Bound {
    #[serde(flatten)]
    binding: Binding,
    suffix: String,
}

/// One network's folders on this computer.
pub(crate) struct Place {
    home: PathBuf,
    /// What follows each kind's name: empty, or `.<network>`.
    suffix: String,
    /// Where what was written into them is kept.
    state: PathBuf,
}

impl Place {
    /// The folder of `kind`.
    pub(crate) fn dir(&self, kind: &str) -> PathBuf {
        self.home.join(format!("{kind}{}", self.suffix))
    }

    /// Where what was written into the folder of `kind` is kept.
    pub(crate) fn state(&self, kind: &str) -> PathBuf {
        self.state.join(kind)
    }
}

/// The folders of `binding` on this computer, under `home` (`~/.fastctx`),
/// their state under `world/user-files/`.
pub(crate) fn place(world: &Path, home: &Path, binding: &Binding, network: &str) -> io::Result<Place> {
    let states = world.join("user-files");
    fastctx_platform::ensure_private_dir(&states)?;
    let mut bound: Vec<(String, Bound)> = Vec::new();
    for entry in fastctx_platform::disk::read_dir(&states)?.flatten() {
        let Ok(bytes) = fastctx_platform::disk::read(entry.path().join("binding.json")) else { continue };
        if let Ok(kept) = serde_json::from_slice::<Bound>(&bytes) {
            bound.push((entry.file_name().to_string_lossy().to_string(), kept));
        }
    }
    let at = |name: &str, suffix: &str| Place {
        home: home.to_path_buf(),
        suffix: suffix.to_string(),
        state: states.join(name),
    };
    if let Some((name, kept)) = bound.iter().find(|(_, kept)| kept.binding == *binding) {
        return Ok(at(name, &kept.suffix));
    }
    // The same network's folders, for another account or an earlier one of
    // the name: moved aside, and taken over.
    if let Some((name, kept)) = bound.iter().find(|(_, kept)| kept.binding.hub == binding.hub) {
        let place = at(name, &kept.suffix);
        let moment = jiff::Timestamp::now().as_second();
        for kind in KINDS {
            let dir = place.dir(kind);
            if fastctx_platform::disk::symlink_metadata(&dir).is_ok() {
                fastctx_platform::disk::rename(&dir, home.join(format!("{kind}{}.moved-{moment}", kept.suffix)))?;
            }
        }
        crate::placement::files::erase(&place.state)?;
        return bind(&states, home, name, binding, &kept.suffix);
    }
    let taken = |suffix: &str| bound.iter().any(|(_, kept)| kept.suffix == suffix);
    let suffix = if !taken("") {
        String::new()
    } else {
        let network: String =
            network.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).collect();
        let named = format!(".{network}");
        if taken(&named) { format!(".{}", &binding.hub[..binding.hub.len().min(12)]) } else { named }
    };
    let name = (0..).map(|number: u32| number.to_string()).find(|name| bound.iter().all(|(kept, _)| kept != name));
    bind(&states, home, &name.unwrap_or_default(), binding, &suffix)
}

fn bind(states: &Path, home: &Path, name: &str, binding: &Binding, suffix: &str) -> io::Result<Place> {
    let state = states.join(name);
    fastctx_platform::ensure_private_dir(&state)?;
    let kept = Bound { binding: binding.clone(), suffix: suffix.to_string() };
    fastctx_platform::publish(
        &state.join("binding.json"),
        &serde_json::to_vec(&kept).map_err(io::Error::other)?,
        fastctx_platform::Permissions::Private,
    )?;
    Ok(Place { home: home.to_path_buf(), suffix: suffix.to_string(), state })
}

/// The networks whose owner account's files this computer keeps: this
/// computer registered to the account and the account logged in here; each
/// with the account and when it was opened.
pub(crate) fn owned(node: &Node) -> Vec<(Arc<Link>, AccountName, i64)> {
    let mut found = Vec::new();
    for link in node.links() {
        let view = link.view();
        let Some(me) = view.member(&node.machine()) else { continue };
        let Some(owner) = me.home.clone() else { continue };
        if !crate::placement::owned(Some(me), &owner) {
            continue;
        }
        let Some(opened) = view.directory.account(&owner).map(|found| found.opened.as_millisecond()) else {
            continue;
        };
        drop(view);
        found.push((link, owner, opened));
    }
    found
}

/// The folders of the owner account of `link` on this computer.
pub(crate) async fn place_of(node: &Node, link: &Link, account: &AccountName, opened: i64) -> Result<Place, String> {
    let (world, network) = (node.world.path().to_path_buf(), link.hub_name().to_string());
    let home = world.parent().map(Path::to_path_buf).ok_or("the World has no home folder")?;
    let binding = Binding { hub: link.membership().id.to_string(), account: account.to_string(), opened };
    fastctx_platform::task::blocking(move || {
        place(&world, &home, &binding, &network).map_err(|error| error.to_string())
    })
    .await
}
