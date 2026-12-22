//! Share model-only settings, never the login directory, with the CLI probe.

use std::ffi::OsString;
use std::io;
use std::path::Path;

use serde_json::{Value, json};

const MODEL_ENV: &[&str] = &[
    "ANTHROPIC_MODEL",
    "ANTHROPIC_DEFAULT_OPUS_MODEL",
    "ANTHROPIC_DEFAULT_SONNET_MODEL",
    "ANTHROPIC_DEFAULT_HAIKU_MODEL",
    "ANTHROPIC_DEFAULT_FABLE_MODEL",
    "ANTHROPIC_CUSTOM_MODEL_OPTION",
    "CLAUDE_CODE_DISABLE_1M_CONTEXT",
    "CLAUDE_CODE_MAX_CONTEXT_TOKENS",
];

#[derive(Clone, PartialEq, Eq)]
pub struct Settings(Vec<u8>);

impl Settings {
    pub fn read(dir: &Path, env: &[(OsString, OsString)]) -> io::Result<Self> {
        use jsonc_parser::JsonValue;
        let bytes = match fastctx_platform::disk::read_bounded(dir.join("settings.json"), 1024 * 1024) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e),
        };
        let text = std::str::from_utf8(&bytes).map_err(|_| io::ErrorKind::InvalidData)?;
        let mut source = match jsonc_parser::parse_to_value(text.trim_start_matches('\u{feff}'), &Default::default())
            .map_err(|_| io::ErrorKind::InvalidData)?
        {
            Some(JsonValue::Object(source)) => source,
            None => jsonc_parser::JsonObject::new(Default::default()),
            _ => return Err(io::ErrorKind::InvalidData.into()),
        };
        // The UI applies autoCompactWindow separately. It would cap even
        // rawMaxTokens and hide the model's actual capacity here.
        let mut settings = json!({"env": {}});
        for &key in MODEL_ENV {
            let inherited = env.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).and_then(|(_, v)| v.to_str());
            let configured = source.get_object("env").and_then(|o| o.get_string(key)).map(|v| v.as_ref());
            if let Some(value) = inherited.or(configured)
                && value.len() <= 256
            {
                settings["env"][key] = value.into();
            }
        }
        for key in ["model", "maxEffortLevel"] {
            if let Some(value) = source.get_string(key) {
                settings[key] = value.as_ref().into();
            }
        }
        if let Some(picker) = source.get_object("modelPicker")
            && let Some(options) = picker.get_array("options")
        {
            // Labels and descriptions do not affect model resolution.
            let ids: Vec<_> = options
                .iter()
                .filter_map(|option| match option {
                    JsonValue::Object(row) => row.get_string("model").map(|id| json!({"model": id})),
                    _ => None,
                })
                .collect();
            settings["modelPicker"] = json!({
                "replaceBuiltInOptions": picker.get_boolean("replaceBuiltInOptions").unwrap_or(false),
                "options": ids,
            });
        }
        if let Some(value) = source.get_boolean("enforceAvailableModels") {
            settings["enforceAvailableModels"] = value.into();
        }
        if let Some(list) = source.get_array("availableModels") {
            settings["availableModels"] = Value::Array(
                list.iter()
                    .filter_map(|entry| match entry {
                        JsonValue::String(id) => Some(Value::String(id.to_string())),
                        _ => None,
                    })
                    .collect(),
            );
        }
        if let Some(overrides) = source.take_object("modelOverrides") {
            for (key, value) in overrides {
                if let JsonValue::String(id) = value {
                    settings["modelOverrides"][key.as_ref()] = id.as_ref().into();
                }
            }
        }
        let bytes = serde_json::to_vec(&settings)?;
        if bytes.len() > 64 * 1024 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(Self(bytes))
    }

    pub(super) fn environment(
        &self,
        home: &Path,
        system: &[(OsString, OsString)],
    ) -> io::Result<Vec<(OsString, OsString)>> {
        let config = home.join(".claude");
        fastctx_platform::ensure_private_dir(&config)?;
        fastctx_platform::disk::write(config.join("settings.json"), &self.0)?;
        let mut env: Vec<_> = system
            .iter()
            .filter(|(name, _)| {
                ["PATH", "SystemRoot", "WINDIR", "COMSPEC", "PATHEXT", "LANG", "CLAUDE_CODE_GIT_BASH_PATH"]
                    .iter()
                    .any(|k| name.eq_ignore_ascii_case(k))
            })
            .cloned()
            .collect();
        for name in ["HOME", "USERPROFILE", "APPDATA", "LOCALAPPDATA", "TEMP", "TMP", "TMPDIR", "CLAUDE_CODE_TMPDIR"] {
            env.push((name.into(), home.as_os_str().to_owned()));
        }
        env.push(("CLAUDE_CONFIG_DIR".into(), config.into_os_string()));
        for name in [
            "DISABLE_TELEMETRY",
            "DISABLE_ERROR_REPORTING",
            "DISABLE_AUTOUPDATER",
            "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC",
        ] {
            env.push((name.into(), "1".into()));
        }
        Ok(env)
    }
}
