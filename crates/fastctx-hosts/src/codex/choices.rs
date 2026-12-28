//! Persistent choices for the next World turn. They belong to a single
//! thread, independently of whether Codex currently has it loaded.

use std::path::Path;

use fastctx_platform::{Permissions, ensure_private_dir, publish};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::CodexHost;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(super) struct Selection {
    pub model: Option<String>,
    pub effort: Option<String>,
    #[serde(default)]
    pub service_tier: Option<String>,
}

impl Selection {
    pub(super) fn read(path: &Path) -> Result<Self, String> {
        match std::fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|error| format!("reading {}: {error}", path.display())),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(format!("reading {}: {error}", path.display())),
        }
    }

    pub(super) fn write(&self, path: &Path) -> Result<(), String> {
        ensure_private_dir(path.parent().expect("choices directory"))
            .and_then(|()| publish(path, &serde_json::to_vec(self)?, Permissions::Private))
            .map_err(|error| format!("saving the next turn's model: {error}"))
    }

    pub(super) fn apply(&self, params: &mut Value) {
        if let Some(model) = &self.model {
            params["model"] = json!(model);
        }
        if let Some(effort) = &self.effort {
            params["effort"] = json!(effort);
        }
        if let Some(tier) = &self.service_tier {
            params["serviceTier"] = json!(tier);
        }
    }
}

impl CodexHost {
    /// Serialize with this thread's resume, never with another thread's
    /// notification processing or file I/O.
    async fn save_choice(
        &self,
        thread: &str,
        last_model: Option<String>,
        change: impl FnOnce(Selection, Selection) -> Result<Selection, String> + Send + 'static,
    ) -> Result<Selection, String> {
        let gate = self.loading.gate(thread);
        let _loading = gate.lock().await;
        let (path, loaded, current) = {
            let mut state = self.lock();
            let entry = state.threads.get(thread).ok_or("unknown Codex thread")?;
            let spec = entry.spec.as_ref().ok_or("how the Codex thread was started is not known")?;
            let current = Selection {
                model: entry.model.clone().or(last_model).or_else(|| spec.started("model")),
                effort: entry.effort.clone().or_else(|| spec.started("model_reasoning_effort")),
                service_tier: entry.service_tier.clone(),
            };
            (spec.choices.clone(), entry.loaded.then(|| entry.selection.clone()), current)
        };
        let selected = fastctx_platform::task::blocking(move || {
            let kept = match loaded {
                Some(kept) => kept,
                None => Selection::read(&path)?,
            };
            let selected = change(kept, current)?;
            selected.write(&path)?;
            Ok::<_, String>(selected)
        })
        .await?;
        let mut state = self.lock();
        let entry = state.threads.get_mut(thread).ok_or("unknown Codex thread")?;
        entry.selection = selected.clone();
        Ok(selected)
    }

    /// Save the selection without waking the thread. Return its resolved
    /// effort so a model switch cannot restore an incompatible old effort.
    pub async fn select_model(
        &self,
        thread: &str,
        model: Option<String>,
        effort: Option<String>,
        last_model: Option<String>,
    ) -> Result<Option<String>, String> {
        let models = self.catalog();
        let selected = self.save_choice(thread, last_model, move |kept, current| {
            let switched = model.as_ref().is_some_and(|next| kept.model.as_ref().or(current.model.as_ref()) != Some(next));
            let explicit_effort = effort.is_some();
            let mut selection = Selection {
                model: model.or(kept.model).or(current.model),
                effort: effort.or(kept.effort).or(current.effort),
                service_tier: kept.service_tier.or(current.service_tier),
            };
            let selected = selection.model.as_deref().ok_or("Codex has not reported this thread's model")?;
            if let Some(models) = &models {
                let model = models
                    .iter()
                    .find(|model| model.id == selected)
                    .ok_or_else(|| format!("Codex does not offer model {selected}"))?;
                if switched {
                    if !explicit_effort && selection.effort.as_ref().is_some_and(|e| !model.efforts.contains(e)) {
                        selection.effort = model.default_effort.clone();
                    }
                    if selection
                        .service_tier
                        .as_deref()
                        .is_some_and(|id| id != "default" && !model.service_tiers.iter().any(|t| t.id == id))
                    {
                        selection.service_tier = Some("default".into());
                    }
                }
                if let Some(effort) = &selection.effort
                    && !model.efforts.contains(effort)
                {
                    return Err(format!(
                        "model {selected} does not offer reasoning effort {effort}; choose one of: {}",
                        model.efforts.join(", ")
                    ));
                }
                if let Some(tier) = &selection.service_tier
                    && tier != "default"
                    && !model.service_tiers.iter().any(|offer| &offer.id == tier)
                {
                    return Err(format!(
                        "model {selected} does not offer service tier {tier}; select /tier default before changing models"
                    ));
                }
            }
            Ok(selection)
        }).await?;
        Ok(selected.effort)
    }

    /// Select a tier ID, or toggle a catalog tier by its slash name. Settings
    /// are saved only after validating the model currently selected for World.
    pub async fn select_tier(
        self: &std::sync::Arc<Self>,
        thread: &str,
        id: &str,
        toggle: bool,
    ) -> Result<String, String> {
        // Kept for the next turn: the thread is not loaded for it, and the
        // catalog is the one last listed.
        if id != "default" && !super::offers::Speeds::of(&self.read_config(thread).await?).on(id) {
            return Err(format!(
                "Codex has {} turned off; it would leave this service tier out of its requests",
                super::offers::Speeds::mode(id)
            ));
        }
        let models = self.catalog();
        let id = id.to_string();
        let selection = self
            .save_choice(thread, None, move |mut kept, current| {
                let model = kept
                    .model
                    .as_ref()
                    .or(current.model.as_ref())
                    .ok_or("Codex has not reported this thread's model")?;
                if id != "default"
                    && let Some(models) = &models
                {
                    let offer = models
                        .iter()
                        .find(|offer| &offer.id == model)
                        .ok_or("the selected model is absent from the catalog")?;
                    if !offer.service_tiers.iter().any(|tier| tier.id == id) {
                        return Err(format!("model {model} does not offer service tier {id}"));
                    }
                }
                // A catalog default does not mean that a tier is active.
                let active = kept.service_tier.as_ref().or(current.service_tier.as_ref());
                kept.service_tier = Some(if toggle && active == Some(&id) { "default".into() } else { id });
                Ok(kept)
            })
            .await?;
        selection.service_tier.ok_or_else(|| "no service tier was selected".into())
    }
}
