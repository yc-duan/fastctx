//! One atomic, device-local preference file. Interface readers get the
//! public display settings, never another membership's desktop policy.

use fastctx_types::features::{Feature, Features};
use fastctx_types::ipc::Failure;
use fastctx_types::layout::WorldDir;

#[derive(Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct Local {
    #[serde(flatten)]
    interface: Features,
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    desktop_off: std::collections::BTreeSet<fastctx_types::access::HubAccount>,
}

/// Who is told when the switches change: the count of changes so far.
#[derive(Default)]
pub(crate) struct Switches {
    changed: tokio::sync::watch::Sender<u64>,
    writing: fastctx_platform::sync::Mutex<()>,
}

impl Switches {
    /// Says when the switches change; what they are is read anew then.
    pub(crate) fn subscribe(&self) -> tokio::sync::watch::Receiver<u64> {
        self.changed.subscribe()
    }
}

/// The switches as this computer keeps them; all off until one is set.
pub(crate) fn read(world: &WorldDir) -> Result<Features, Failure> {
    Ok(load(world)?.interface)
}

fn load(world: &WorldDir) -> Result<Local, Failure> {
    let path = world.features();
    match fastctx_platform::disk::read(&path) {
        Ok(bytes) => {
            serde_json::from_slice(&bytes).map_err(|error| Failure::new(format!("reading {}: {error}", path.display())))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Local::default()),
        Err(error) => Err(Failure::new(format!("reading {}: {error}", path.display()))),
    }
}

/// Turns `feature` on or off; what the switches are after.
pub(crate) fn set(world: &WorldDir, switches: &Switches, feature: Feature, on: bool) -> Result<Features, Failure> {
    change(world, switches, |features| features.set(feature, on))
}

/// Says the interfaces speak the language tagged `language`.
pub(crate) fn speak(world: &WorldDir, switches: &Switches, language: &str) -> Result<Features, Failure> {
    if let Some(why) = fastctx_types::features::unspoken(language) {
        return Err(Failure::new(why));
    }
    change(world, switches, |features| features.language = Some(language.to_string()))
}

/// Changes the switches as `edit` says, one change at a time, telling the
/// watching interfaces when anything changed.
fn change(world: &WorldDir, switches: &Switches, edit: impl FnOnce(&mut Features)) -> Result<Features, Failure> {
    update(world, switches, |state| edit(&mut state.interface))
}

fn update(world: &WorldDir, switches: &Switches, edit: impl FnOnce(&mut Local)) -> Result<Features, Failure> {
    let _writing = switches.writing.lock();
    let mut next = load(world)?;
    let current = next.clone();
    edit(&mut next);
    if next != current {
        let path = world.features();
        let bytes = serde_json::to_vec_pretty(&next).expect("features serialize");
        fastctx_platform::publish(&path, &bytes, fastctx_platform::Permissions::Private)
            .map_err(|error| Failure::new(format!("writing {}: {error}", path.display())))?;
        switches.changed.send_modify(|count| *count += 1);
    }
    Ok(next.interface)
}

#[cfg(windows)]
pub(crate) fn desktop_enabled(node: &crate::Node, scope: &fastctx_types::access::HubAccount) -> Result<bool, Failure> {
    Ok(!load(&node.world)?.desktop_off.contains(scope))
}

#[cfg(windows)]
pub(crate) fn desktop_set(
    node: &crate::Node,
    scope: &fastctx_types::access::HubAccount,
    enabled: bool,
) -> Result<(), Failure> {
    update(&node.world, &node.features, |state| {
        if enabled {
            state.desktop_off.remove(scope);
        } else {
            state.desktop_off.insert(scope.clone());
        }
    })?;
    Ok(())
}
