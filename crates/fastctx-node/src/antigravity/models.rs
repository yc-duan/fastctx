//! The models and thinking levels an Antigravity login offers, as its last
//! session opened or taken up told them (its `configOptions`), kept in the
//! World by login: what a new conversation in it may be started on.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use fastctx_types::agents::{AgentModel, ReasoningEffort};
use serde_json::Value;

use crate::Node;

/// One change of the table at a time: two logins written at once both stay.
static WRITING: fastctx_platform::sync::Mutex<()> = fastctx_platform::sync::Mutex::new(());

const FILE: &str = "antigravity-models.json";

/// Keeps what a session of the login `dir` told of its options.
pub(crate) fn remember(node: &Node, dir: &Path, options: &Value) {
    if !options.is_array() {
        return;
    }
    let _writing = WRITING.lock();
    let mut kept = all(node);
    if kept.iter().any(|(known, told)| crate::homes::same_dir(known, dir) && told == options) {
        return;
    }
    kept.retain(|(known, _)| !crate::homes::same_dir(known, dir));
    kept.push((dir.to_path_buf(), options.clone()));
    let map: BTreeMap<PathBuf, Value> = kept.into_iter().collect();
    let bytes = serde_json::to_vec_pretty(&map).expect("options serialize");
    if let Err(error) =
        fastctx_platform::atomic::publish(&node.world.path().join(FILE), &bytes, fastctx_platform::Permissions::Private)
    {
        node.log.line(format_args!("keeping the models of the Antigravity login {}: {error}", dir.display()));
    }
}

/// ACP reports thinking levels for the selected model only.
pub(crate) fn of(node: &Node, dir: &Path) -> Vec<AgentModel> {
    let Some((_, options)) = all(node).into_iter().find(|(known, _)| crate::homes::same_dir(known, dir)) else {
        return Vec::new();
    };
    let option = |category: &str| {
        options.as_array().and_then(|all| all.iter().find(|one| one["category"] == category || one["id"] == category))
    };
    let choices = |option: Option<&Value>| -> Vec<(String, String)> {
        option
            .and_then(|option| option["options"].as_array())
            .into_iter()
            .flatten()
            .flat_map(|choice| match choice["options"].as_array() {
                Some(grouped) => grouped.clone(),
                None => vec![choice.clone()],
            })
            .filter_map(|choice| {
                let value = choice["value"].as_str()?.to_string();
                let name = choice["name"].as_str().unwrap_or(&value).to_string();
                Some((value, name))
            })
            .collect()
    };
    let levels = choices(option("thought_level"));
    let level = option("thought_level").and_then(|level| level["currentValue"].as_str()).unwrap_or_default();
    let current = option("model").and_then(|model| model["currentValue"].as_str()).unwrap_or_default();
    choices(option("model"))
        .into_iter()
        .map(|(value, name)| AgentModel {
            discovered: false,
            id: value.clone(),
            is_default: value == current,
            model: value.clone(),
            display_name: name,
            description: String::new(),
            default_reasoning_effort: if value == current { level.to_string() } else { String::new() },
            reasoning_efforts: levels
                .iter()
                .filter(|_| value == current)
                .map(|(effort, name)| ReasoningEffort { effort: effort.clone(), description: name.clone() })
                .collect(),
            context_window: None,
            max_context_window: None,
        })
        .collect()
}

fn all(node: &Node) -> Vec<(PathBuf, Value)> {
    fastctx_platform::disk::read(node.world.path().join(FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<BTreeMap<PathBuf, Value>>(&bytes).ok())
        .map(|kept| kept.into_iter().collect())
        .unwrap_or_default()
}
