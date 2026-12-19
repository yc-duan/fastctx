//! What an Antigravity session is taken up with each time its process
//! starts, kept among its conversation's records: where it works, the
//! instructions it reads after Antigravity's own system prompt, the model
//! and thinking level chosen for it through the World, and what it last
//! offered, for its menus while no process of it runs.

use std::path::PathBuf;

use fastctx_types::ResidentId;
use fastctx_types::ipc::Failure;
use serde::{Deserialize, Serialize};

use crate::Node;

const FILE: &str = "antigravity.json";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Spec {
    pub cwd: PathBuf,
    /// Who it is and its hands, as the World tells it after Antigravity's own
    /// system prompt; its context is read anew and told with them each time
    /// its session is taken up.
    pub instructions: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    /// Its session's options (ACP `configOptions`), as last told.
    #[serde(default)]
    pub options: serde_json::Value,
    /// Its session's commands (ACP `availableCommands`), as last told.
    #[serde(default)]
    pub commands: serde_json::Value,
    /// The tokens its turns counted, all told: carried on across its
    /// processes, so its usage is told as one count that only grows.
    #[serde(default)]
    pub counted: u64,
}

pub(crate) fn read(node: &Node, id: &ResidentId) -> Result<Spec, Failure> {
    let path = node.world.conversation(id).path().join(FILE);
    let bytes = fastctx_platform::disk::read(&path)
        .map_err(|error| Failure::new(format!("reading how {id}'s Antigravity session is taken up: {error}")))?;
    serde_json::from_slice(&bytes)
        .map_err(|error| Failure::new(format!("reading how {id}'s Antigravity session is taken up: {error}")))
}

/// Makes `change` to `id`'s spec over the version on disk, one change at a
/// time on this node: changes made apart do not undo one another.
pub(crate) fn update(node: &Node, id: &ResidentId, change: impl FnOnce(&mut Spec)) -> Result<Spec, Failure> {
    static WRITING: std::sync::LazyLock<fastctx_platform::sync::Mutex<()>> = std::sync::LazyLock::new(Default::default);
    let _writing = WRITING.lock();
    let mut spec = read(node, id)?;
    change(&mut spec);
    write(node, id, &spec)?;
    Ok(spec)
}

pub(crate) fn write(node: &Node, id: &ResidentId, spec: &Spec) -> Result<(), Failure> {
    let path = node.world.conversation(id).path().join(FILE);
    let bytes = serde_json::to_vec_pretty(spec).expect("a spec serializes");
    fastctx_platform::atomic::publish(&path, &bytes, fastctx_platform::Permissions::Private)
        .map_err(|error| Failure::new(format!("keeping how {id}'s Antigravity session is taken up: {error}")))
}
