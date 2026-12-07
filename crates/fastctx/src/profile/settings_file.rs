//! Reading the JSON file a `fastctx profile` setting is written from: the
//! settings themselves, or the whole answer their read printed.

use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::path::Path;

/// Reads the settings in `path`. `within` names the keys the read's answer
/// holds them under, outermost first, and a file holding one of them is read
/// from inside it. A key the settings do not take, with anything in it, is
/// refused rather than dropped, so a file that is not the settings never
/// writes their defaults over the account's.
pub(super) fn read<T: DeserializeOwned + Serialize>(path: &Path, within: &[&str]) -> anyhow::Result<T> {
    let refused = |why: String| anyhow::anyhow!("{} is not the settings as JSON: {why}", path.display());
    let mut value: Value = serde_json::from_slice(&std::fs::read(path)?).map_err(|error| refused(error.to_string()))?;
    for key in within {
        let inner = value.get_mut(*key).filter(|inner| inner.is_object()).map(Value::take);
        if let Some(inner) = inner {
            value = inner;
        }
    }
    let Some(given) = value.as_object() else {
        return Err(refused("it is not an object".into()));
    };
    let settings: T = serde_json::from_value(value.clone()).map_err(|error| refused(error.to_string()))?;
    let taken = serde_json::to_value(&settings)?;
    let left: Vec<&str> = given
        .iter()
        .filter(|(key, held)| taken.get(key.as_str()).is_none() && !empty(held))
        .map(|(key, _)| key.as_str())
        .collect();
    if !left.is_empty() {
        return Err(refused(format!("the settings take no {}", left.join(", "))));
    }
    Ok(settings)
}

/// Whether a value says nothing, as a key the settings leave out when they
/// are written may hold.
fn empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::Bool(on) => !on,
        Value::Number(number) => number.as_f64() == Some(0.0),
        Value::String(text) => text.is_empty(),
        Value::Array(items) => items.is_empty(),
        Value::Object(keys) => keys.is_empty(),
    }
}
