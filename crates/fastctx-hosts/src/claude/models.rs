//! Claude Code resolves an alias when starting a session, but the mod
//! needs a full ID when overriding an individual request. The installed
//! program supplies current IDs and capabilities. A session's own model
//! options narrow that set, and explicit login edits take precedence.

mod order;

use super::discovery::{Catalog, EFFORTS as FIVE, Model};
use fastctx_types::agents::{AgentModel, ReasoningEffort};
use fastctx_types::logins::models::ModelEdits;
use fastctx_types::session::control::ModelOffer;

const NO_XHIGH: &[&str] = &["low", "medium", "high", "max"];
const NONE: &[&str] = &[];

/// A model's context window when Claude Code uses it without a `[1m]` suffix.
const MILLION: u64 = 1_000_000;
const TWO_HUNDRED_THOUSAND: u64 = 200_000;

/// One row of the table.
pub struct ClaudeModel {
    pub id: &'static str,
    pub name: &'static str,
    /// The alias Claude Code resolves to this model's family.
    pub family: &'static str,
    /// The efforts it takes; Claude Code quietly lowers an effort the model
    /// does not take to `high`, so only these are offered.
    pub efforts: &'static [&'static str],
    /// Claude Code's own default effort for it, which the account's settings
    /// may change; the World always names an effort.
    pub default_effort: Option<&'static str>,
    pub context_window: u64,
}

pub const MODELS: &[ClaudeModel] = &[
    row("claude-opus-5-5", "Opus 5.5", "opus", FIVE, Some("medium"), MILLION),
    row("claude-fable-5-2", "Fable 5.2", "fable", FIVE, Some("medium"), MILLION),
    row("claude-sonnet-5-5", "Sonnet 5.5", "sonnet", FIVE, Some("medium"), MILLION),
    row("claude-haiku-4-5-20251001", "Haiku 4.5", "haiku", NONE, None, TWO_HUNDRED_THOUSAND),
    row("claude-sonnet-5", "Sonnet 5", "sonnet", FIVE, Some("high"), MILLION),
    row("claude-opus-5", "Opus 5", "opus", FIVE, Some("high"), MILLION),
    row("claude-fable-5-1", "Fable 5.1", "fable", FIVE, Some("high"), MILLION),
    row("claude-fable-5", "Fable 5", "fable", FIVE, Some("high"), MILLION),
    row("claude-opus-4-8", "Opus 4.8", "opus", FIVE, Some("high"), MILLION),
    row("claude-opus-4-7", "Opus 4.7", "opus", FIVE, Some("xhigh"), MILLION),
    row("claude-opus-4-6", "Opus 4.6", "opus", NO_XHIGH, Some("high"), TWO_HUNDRED_THOUSAND),
    row("claude-sonnet-4-6", "Sonnet 4.6", "sonnet", NO_XHIGH, Some("high"), TWO_HUNDRED_THOUSAND),
    // Claude Code 2.1.293 and later.
    row("claude-haiku-5-5", "Haiku 5.5", "haiku", FIVE, Some("medium"), MILLION),
];

const fn row(
    id: &'static str,
    name: &'static str,
    family: &'static str,
    efforts: &'static [&'static str],
    default_effort: Option<&'static str>,
    context_window: u64,
) -> ClaudeModel {
    ClaudeModel { id, name, family, efforts, default_effort, context_window }
}

/// Select the established default before arranging the visible rows.
/// A new discovery is not a request to switch the login's default.
pub fn offers(aliases: Option<&[String]>, edits: &ModelEdits, catalog: Option<&Catalog>) -> Vec<ModelOffer> {
    let mut result: Vec<ModelOffer> = Vec::new();
    let allows = |id: &str, family: &str| {
        aliases.is_none_or(|rows| rows.iter().any(|alias| alias == id || family_of(alias).eq_ignore_ascii_case(family)))
    };
    let listed_only = catalog.is_some_and(|c| c.listed_only);
    let allowed_efforts = catalog.map_or(FIVE, |c| c.allowed_efforts);
    let mut insert = |id: &str| {
        if edits.removed.iter().any(|removed| removed == id) || result.iter().any(|row| row.id == id) {
            return;
        }
        let detected = catalog.and_then(|c| c.models.iter().find(|row| row.id == id));
        result.push(offer(id, detected, result.is_empty(), allowed_efforts));
    };
    for row in MODELS {
        if allows(row.id, row.family)
            && catalog.is_none_or(|c| {
                c.models
                    .iter()
                    .any(|m| m.id == row.id || (!listed_only && family_of(&m.alias).eq_ignore_ascii_case(row.family)))
            })
        {
            insert(row.id);
        }
    }
    if let Some(catalog) = catalog {
        for row in &catalog.models {
            let family = row
                .alias
                .strip_prefix("claude-")
                .and_then(|id| id.split_once('-'))
                .map_or_else(|| family_of(&row.alias), |(family, _)| family);
            if allows(&row.id, family) {
                insert(&row.id);
            }
        }
    }
    for id in aliases.unwrap_or_default() {
        if !listed_only
            && id.starts_with("claude-")
            && id.bytes().any(|b| b.is_ascii_digit())
            && fastctx_types::logins::models::check(id).is_ok()
        {
            insert(id);
        }
    }
    for id in &edits.added {
        insert(id);
    }
    order::arrange(&mut result, catalog);
    result
}

/// The login may name an alias like opusplan or sonnet[1m]. A full ID
/// in its list grants just that choice, never the entire family.
fn family_of(alias: &str) -> &str {
    ["opus", "fable", "sonnet", "haiku"]
        .into_iter()
        .find(|family| alias.get(..family.len()).is_some_and(|start| start.eq_ignore_ascii_case(family)))
        .unwrap_or_else(|| alias.strip_suffix("[1m]").unwrap_or(alias))
}

pub fn find(id: &str) -> Option<&'static ClaudeModel> {
    MODELS.iter().find(|model| model.id == id)
}

/// Only shorten a conventional, versioned name. Provider-specific IDs
/// remain distinguishable even when the picker just calls them "Opus".
fn display(id: &str) -> Option<String> {
    let mut pieces = id.strip_prefix("claude-")?.split('-');
    let family = match pieces.next()? {
        "opus" => "Opus",
        "sonnet" => "Sonnet",
        "haiku" => "Haiku",
        "fable" => "Fable",
        _ => return None,
    };
    let version = pieces.collect::<Vec<_>>();
    if !(1..=2).contains(&version.len())
        || version.iter().any(|v| v.is_empty() || v.len() == 8 || !v.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    Some(format!("{family} {}", version.join(".")))
}

fn offer(id: &str, detected: Option<&Model>, default: bool, allowed: &[&str]) -> ModelOffer {
    let old = find(id);
    let mut efforts = detected
        .and_then(|m| m.efforts.clone())
        .unwrap_or_else(|| old.map_or(NONE, |row| row.efforts).iter().map(|s| (*s).to_owned()).collect());
    efforts.retain(|level| allowed.contains(&level.as_str()));
    let default_effort = detected
        .and_then(|m| m.default_effort.as_deref())
        .or_else(|| old.and_then(|row| row.default_effort))
        .filter(|level| efforts.iter().any(|e| e == level))
        .map(str::to_owned);
    ModelOffer {
        id: id.to_owned(),
        name: old.map(|row| row.name.to_owned()).or_else(|| display(id)),
        description: None,
        efforts,
        default_effort,
        default,
        service_tiers: Vec::new(),
        input_modalities: Vec::new(),
        default_service_tier: None,
        context_window: detected.and_then(|m| m.window).or_else(|| old.map(|m| m.context_window)),
    }
}

pub fn agent_models(aliases: Option<&[String]>, edits: &ModelEdits, catalog: Option<&Catalog>) -> Vec<AgentModel> {
    offers(aliases, edits, catalog)
        .into_iter()
        .map(|row| {
            let detected = catalog.and_then(|c| c.models.iter().find(|m| m.id == row.id));
            let max_context_window = detected.and_then(|m| m.maximum).or(row.context_window);
            AgentModel {
                discovered: detected.is_some(),
                id: row.id.clone(),
                display_name: row.name.unwrap_or_else(|| row.id.clone()),
                model: row.id,
                description: String::new(),
                is_default: row.default,
                default_reasoning_effort: row.default_effort.unwrap_or_default(),
                reasoning_efforts: row
                    .efforts
                    .into_iter()
                    .map(|effort| ReasoningEffort { effort, description: String::new() })
                    .collect(),
                context_window: row.context_window,
                max_context_window,
            }
        })
        .collect()
}
