//! The models a Codex login offers, as its app-server lists them, each with
//! the context window the catalog in its home gives it.

use std::path::Path;

use fastctx_types::{
    agents::{AgentModel, ReasoningEffort},
    memories::model_id,
    session::control::{ModelOffer, ServiceTierOffer},
};
use serde::Deserialize;
use serde_json::json;

use super::{CodexHost, offers::pages, provider::Provider, server::AppServer};

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Model {
    id: String,
    model: String,
    display_name: Option<String>,
    description: Option<String>,
    is_default: bool,
    default_reasoning_effort: Option<String>,
    supported_reasoning_efforts: Vec<Effort>,
    input_modalities: Vec<String>,
    service_tiers: Vec<ServiceTierOffer>,
    default_service_tier: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Effort {
    reasoning_effort: String,
    #[serde(default)]
    description: String,
}

impl CodexHost {
    /// Match the currently running server even if its login was edited
    /// mid-turn. Replacement waits until the new settings can take effect.
    pub(super) fn provider(&self) -> Provider {
        self.lock().server.as_ref().map(|(_, launch)| launch.provider.clone()).unwrap_or_default()
    }
}

/// The same selection feeds login discovery, live conversations and
/// background assignments. `model`, not the catalog entry ID, starts a thread.
async fn listed(server: &AppServer, provider: &Provider) -> Result<Vec<Model>, String> {
    let entries = pages(server, "model/list", json!({"includeHidden":false})).await?;
    let mut models = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for entry in entries {
        let model: Model = serde_json::from_value(entry).map_err(|e| format!("reading model/list: {e}"))?;
        if model_id(&model.model) && seen.insert(model.model.clone()) {
            models.push(model);
        }
    }
    if provider.custom {
        // A provider without a catalog can inherit the host's built-in
        // list. Its explicitly configured deployment may not be in it.
        let config = server.request("config/read", json!({"includeLayers":false})).await.ok();
        let selected = config
            .as_ref()
            .and_then(|v| {
                let cfg = &v["config"];
                let profile = cfg["profile"].as_str().map(|name| &cfg["profiles"][name]);
                profile.and_then(|p| p["model"].as_str()).or_else(|| cfg["model"].as_str())
            })
            .filter(|m| model_id(m))
            .or(provider.model.as_deref());
        if let Some(slug) = selected {
            let listed = models.iter().any(|m| m.model == slug);
            if !listed && !provider.own_catalog {
                models.clear();
            }
            for model in &mut models {
                model.is_default = model.model == slug;
            }
            if !listed {
                models.insert(
                    0,
                    Model {
                        id: slug.to_owned(),
                        model: slug.to_owned(),
                        is_default: true,
                        default_reasoning_effort: provider.effort.clone(),
                        supported_reasoning_efforts: provider
                            .effort
                            .iter()
                            .map(|effort| Effort { reasoning_effort: effort.clone(), description: String::new() })
                            .collect(),
                        ..Model::default()
                    },
                );
            }
        }
    }
    Ok(models)
}

pub(super) async fn models(server: &AppServer, home: &Path, provider: &Provider) -> Result<Vec<AgentModel>, String> {
    let list = listed(server, provider).await?;
    let catalog = catalog(home, provider);
    Ok(list
        .into_iter()
        .map(|model| {
            let (context_window, max_context_window) = windows(catalog.as_ref(), provider, &model.model);
            AgentModel {
                discovered: false,
                id: if model.id.is_empty() { model.model.clone() } else { model.id },
                display_name: model.display_name.unwrap_or_else(|| model.model.clone()),
                model: model.model,
                description: model.description.unwrap_or_default(),
                is_default: model.is_default,
                default_reasoning_effort: model.default_reasoning_effort.unwrap_or_default(),
                reasoning_efforts: model
                    .supported_reasoning_efforts
                    .into_iter()
                    .map(|effort| ReasoningEffort { effort: effort.reasoning_effort, description: effort.description })
                    .collect(),
                context_window,
                max_context_window,
            }
        })
        .collect())
}

pub(super) async fn offers(server: &AppServer, provider: &Provider) -> Result<Vec<ModelOffer>, String> {
    Ok(listed(server, provider)
        .await?
        .into_iter()
        .map(|model| ModelOffer {
            id: model.model,
            input_modalities: model.input_modalities,
            name: model.display_name,
            description: model.description,
            efforts: model.supported_reasoning_efforts.into_iter().map(|e| e.reasoning_effort).collect(),
            default_effort: model.default_reasoning_effort,
            default: model.is_default,
            service_tiers: model.service_tiers,
            default_service_tier: model.default_service_tier,
            context_window: None,
        })
        .collect())
}

/// Each model's context window and the most it may be set to, as the catalog
/// Codex keeps in its home from its service lists them: `model/list` does
/// not say. A catalog it has not written yet leaves them unsaid.
#[derive(Deserialize)]
struct Catalog {
    models: Vec<Entry>,
}
#[derive(Deserialize)]
struct Entry {
    slug: String,
    context_window: Option<u64>,
    max_context_window: Option<u64>,
}
fn catalog(home: &Path, provider: &Provider) -> Option<Catalog> {
    let path = match &provider.catalog {
        Some(path) => path.clone(),
        None if provider.custom && !provider.own_catalog => return None,
        None => home.join("models_cache.json"),
    };
    // Read only a local regular catalog, never a URL or a credentials file.
    if !path.starts_with(home) || path.components().any(|part| part == std::path::Component::ParentDir) {
        return None;
    }
    let metadata = std::fs::symlink_metadata(&path).ok()?;
    if !metadata.is_file() || metadata.len() > 16 * 1024 * 1024 {
        return None;
    }
    let bytes = fastctx_platform::disk::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

pub(super) fn maximum(home: &Path, provider: &Provider, slug: &str) -> Option<u64> {
    let (standard, most) = windows(catalog(home, provider).as_ref(), provider, slug);
    if provider.custom { standard.or(most) } else { most.or(standard) }
}

fn windows(catalog: Option<&Catalog>, provider: &Provider, slug: &str) -> (Option<u64>, Option<u64>) {
    let entry = catalog.and_then(|catalog| catalog.models.iter().find(|e| e.slug == slug));
    let standard = entry.and_then(|e| e.context_window).filter(|n| *n > 0);
    let most = entry.and_then(|e| e.max_context_window).filter(|n| *n > 0);
    let configured = provider.window.filter(|_| provider.model.as_deref() == Some(slug));
    (configured.or(standard).or(most), most.or(standard).or(configured))
}
