//! The active provider in a Codex login. Only the host authenticates or
//! sends a request. A fingerprint detects transport changes without putting
//! a provider table, its credentials or its endpoint into a login snapshot.

use fastctx_types::logins::Identity;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use toml::{Table, Value};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Provider {
    pub custom: bool,
    pub external_auth: bool,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub window: Option<u64>,
    pub catalog: Option<PathBuf>,
    pub own_catalog: bool,
    signature: Option<[u8; 32]>,
    catalog_stamp: Option<(u64, std::time::SystemTime)>,
}

impl Provider {
    pub fn of(home: &Path, table: &Table) -> Self {
        let profile = table.get("profile").and_then(Value::as_str).and_then(|name| table.get("profiles")?.get(name));
        let get = |key: &str| profile.and_then(|p| p.get(key)).or_else(|| table.get(key));
        let text = |key: &str| get(key).and_then(Value::as_str).filter(|s| !s.is_empty());
        let id = text("model_provider").unwrap_or("openai");
        let custom = id != "openai";
        let settings = table.get("model_providers").and_then(|items| items.get(id));
        let external_auth = custom
            && (settings.is_some() || matches!(id, "ollama" | "lmstudio"))
            && settings.and_then(|v| v.get("requires_openai_auth")).and_then(Value::as_bool) != Some(true);
        let url = text("model_catalog_url");
        let catalog = text("model_catalog_json").map(|path| home.join(path));
        let own_catalog = catalog.is_some() || url.is_some();
        if !custom && !own_catalog && settings.is_none() {
            return Self::default();
        }
        let catalog_stamp = catalog.as_ref().and_then(|path| {
            let meta = fastctx_platform::disk::metadata(path).ok()?;
            Some((meta.len(), meta.modified().ok()?))
        });
        let mut hash = Sha256::new();
        hash.update(id);
        hash.update([0]);
        if let Some(settings) = settings {
            hash.update(settings.to_string());
        }
        if let Some(url) = url {
            hash.update([0]);
            hash.update(url);
        }
        Self {
            custom,
            external_auth,
            own_catalog,
            catalog,
            catalog_stamp,
            signature: Some(hash.finalize().into()),
            model: text("model").filter(|s| fastctx_types::memories::model_id(s)).map(str::to_owned),
            effort: text("model_reasoning_effort").map(str::to_owned),
            window: get("model_context_window")
                .and_then(Value::as_integer)
                .and_then(|window| u64::try_from(window).ok())
                .filter(|n| *n > 0),
        }
    }

    pub fn read(home: &Path) -> Self {
        super::launch::read_config(home).map(|config| Self::of(home, &config)).unwrap_or_default()
    }

    pub fn credential(&self) -> Option<[u8; 32]> {
        self.signature.filter(|_| self.external_auth)
    }
}

pub(super) fn api_identity() -> Identity {
    Identity { logged_in: true, method: Some("apiProvider".into()), ..Identity::default() }
}
