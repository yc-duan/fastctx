//! The model a conversation's next turn runs with: chosen among those its
//! host lists, then how hard it reasons where the model takes efforts, and
//! the speed where it offers more than one. The host keeps a choice for
//! the turns to come; a refusal is said as the host said it.

use fastctx_types::session::control::{Control, ModelOffer};

use super::TalkPage;
use super::menu::Over;
use super::slash::After;
use crate::app::{Act, Ctx};
use crate::kit::panel::{Item, Menu};
use crate::pages::quiet;

impl TalkPage {
    /// The model chosen for the next turn, as its host lists it.
    fn model_offer(&self) -> Option<&ModelOffer> {
        let offers = self.offers.as_ref()?;
        let chosen = offers.model.as_deref()?;
        offers.models.iter().find(|model| model.id == chosen)
    }

    /// What the next turn runs with: the model, its effort and a speed
    /// other than the standard one.
    pub(super) fn model_said(&self, ctx: &Ctx) -> String {
        let words = &ctx.words;
        let Some(offers) = &self.offers else { return self.model.clone().unwrap_or_default() };
        let offer = self.model_offer();
        let name = offer
            .and_then(|model| model.name.clone())
            .or_else(|| offers.model.clone())
            .or_else(|| self.model.clone())
            .unwrap_or_default();
        let mut more = Vec::new();
        if let Some(effort) = &offers.effort {
            more.push(words.effort(effort));
        }
        if let Some(tier) = offers.service_tier.as_deref().filter(|tier| *tier != "default") {
            let named = offer.and_then(|model| model.service_tiers.iter().find(|one| one.id == tier));
            more.push(named.map_or_else(|| tier.to_string(), |named| named.name.clone()));
        }
        if let Some(engine) = offers.compaction_model.as_deref()
            && offers
                .model
                .as_deref()
                .is_some_and(|model| engine.trim_end_matches("[1m]") != model.trim_end_matches("[1m]"))
        {
            let label = offers.models.iter().find(|m| m.id == engine).and_then(|m| m.name.as_deref()).unwrap_or(engine);
            more.push(words.model_compaction(label));
        }
        if more.is_empty() { name } else { format!("{name} · {}", more.join(" · ")) }
    }

    /// The panel `id` names opens: the models, the efforts of the one
    /// chosen, or its speeds.
    pub(super) fn open_model(&mut self, ctx: &Ctx, id: &str) -> Act {
        let words = &ctx.words;
        let Some(offers) = &self.offers else {
            self.note = Some(quiet(ctx, words.slash_reading()));
            return match self.offers_anew() {
                Some(ask) => Act::Ask(ask),
                None => Act::Stay,
            };
        };
        match id {
            "model" if offers.models.is_empty() => self.note = Some(quiet(ctx, words.model_none_listed())),
            "model" => {
                let chosen = offers.model.clone();
                let used = self.transcript.context().map(|(used, _)| used);
                let items = offers
                    .models
                    .iter()
                    .map(|model| {
                        let mut about = model.description.as_deref().map(crate::text::first_line).unwrap_or_default();
                        if model.default {
                            about = if about.is_empty() {
                                words.model_default().to_string()
                            } else {
                                format!("{about}  ·  {}", words.model_default())
                            };
                        }
                        // A conversation already longer than the model's
                        // context does not fit on it.
                        if used.zip(model.context_window).is_some_and(|(used, window)| used > window) {
                            about = words.model_too_long().to_string();
                        }
                        Item::new(model.name.clone().unwrap_or_else(|| model.id.clone()), model.id.clone())
                            .about(about)
                            .also(model.id.clone())
                    })
                    .collect();
                let menu = Menu::new(words.model_title(), items).finding().on(move |id| Some(id) == chosen.as_ref());
                self.over = Some(Over::Model(menu));
            }
            "effort" => match self.effort_menu(ctx, None) {
                Some(menu) => self.over = Some(Over::Effort(None, menu)),
                None => self.note = Some(quiet(ctx, words.model_no_efforts())),
            },
            _ => {
                let tiers = self.model_offer().map(|model| model.service_tiers.clone()).unwrap_or_default();
                if tiers.is_empty() {
                    self.note = Some(quiet(ctx, words.model_no_speeds()));
                    return Act::Stay;
                }
                // The standard speed is the one no tier names.
                let chosen = tiers
                    .iter()
                    .find(|tier| Some(&tier.id) == offers.service_tier.as_ref())
                    .map_or_else(|| "default".to_string(), |tier| tier.id.clone());
                let mut items = vec![Item::new(words.model_standard(), "default".to_string())];
                for tier in tiers {
                    items.push(Item::new(tier.name, tier.id).about(crate::text::first_line(&tier.description)));
                }
                let menu = Menu::new(words.model_speed(), items).on(move |id| *id == chosen);
                self.over = Some(Over::Speed(menu));
            }
        }
        Act::Stay
    }

    /// The efforts of `model`, or of the model chosen now, to choose among;
    /// none where it takes no efforts.
    fn effort_menu(&self, ctx: &Ctx, model: Option<&str>) -> Option<Menu<String>> {
        let words = &ctx.words;
        let offers = self.offers.as_ref()?;
        let offer = match model {
            Some(id) => offers.models.iter().find(|one| one.id == id),
            None => self.model_offer(),
        }?;
        if offer.efforts.is_empty() {
            return None;
        }
        // The effort it runs with now where the model takes that one, else
        // the model's own.
        let chosen = offers
            .effort
            .clone()
            .filter(|effort| offer.efforts.contains(effort))
            .or_else(|| offer.default_effort.clone());
        let default = offer.default_effort.clone();
        let items = offer
            .efforts
            .iter()
            .map(|effort| {
                let about = if Some(effort) == default.as_ref() { words.model_default() } else { "" };
                Item::new(words.effort(effort), effort.clone()).about(about)
            })
            .collect();
        let title = format!("{} · {}", offer.name.clone().unwrap_or_else(|| offer.id.clone()), words.model_effort());
        Some(Menu::new(title, items).on(move |effort| Some(effort) == chosen.as_ref()))
    }

    /// A model was taken: its effort is asked where it takes several, else
    /// the model is chosen as it is.
    pub(super) fn model_taken(&mut self, ctx: &Ctx, model: String) -> Act {
        match self.effort_menu(ctx, Some(&model)) {
            Some(menu) if menu.len() > 1 => {
                self.over = Some(Over::Effort(Some(model), menu));
                Act::Stay
            }
            _ => {
                self.over = None;
                crate::chosen::set_last(&self.agent, "model", &model);
                self.control(Control::Model { model: Some(model), effort: None }, After::Nothing)
            }
        }
    }

    pub(super) fn effort_taken(&mut self, model: Option<String>, effort: String) -> Act {
        self.over = None;
        if let Some(model) = &model {
            crate::chosen::set_last(&self.agent, "model", model);
        }
        crate::chosen::set_last(&self.agent, "effort", &effort);
        self.control(Control::Model { model, effort: Some(effort) }, After::Nothing)
    }

    pub(super) fn speed_taken(&mut self, tier: String) -> Act {
        self.over = None;
        self.control(Control::Command { name: "tier".into(), args: tier, path: None }, After::Nothing)
    }
}
