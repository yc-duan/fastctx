//! The presets of model collaboration: what a callee is asked for
//! (`world-colleagues.md`). A preset is a kind of work with two texts: the
//! one its callers are given, on when to ask it and how, and the rules it is
//! given itself. The World carries a reviewer, which an account that turns
//! collaboration on has from the start, and a scout, which waits until the
//! account turns it on; an account writes its own beside them.

use serde::{Deserialize, Serialize};

use crate::collab_prompt::DEFAULT_PROMPT;

/// Which of the World's presets a callee is, or the account's own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Takes a piece of work whole and apart: reviews, looks into, tries
    /// out, makes. What every callee was before presets.
    #[default]
    Review,
    /// Looks, searches and checks, reading only, and brings back what it saw.
    Scout,
    /// The account's own: both texts are the account's. A kind a later
    /// release names reads as this one, with the texts written for it.
    #[serde(other)]
    Own,
}

impl Kind {
    /// The World's presets, in the order they are shown.
    pub const WORLDS: [Kind; 2] = [Kind::Review, Kind::Scout];

    /// What it does, under its name where a caller chooses a callee.
    pub fn does(self) -> &'static str {
        match self {
            Kind::Review => REVIEW_DOES,
            Kind::Scout => SCOUT_DOES,
            Kind::Own => "",
        }
    }

    /// The World's text for its callers, which an account may rewrite.
    pub fn prompt(self) -> &'static str {
        match self {
            Kind::Review => DEFAULT_PROMPT,
            Kind::Scout => SCOUT_PROMPT,
            Kind::Own => "",
        }
    }

    /// The World's rules for it. An account's own preset is given how its
    /// words travel and no more: what it does is the account's to write.
    pub fn rules(self) -> String {
        match self {
            Kind::Review => format!("{ROUTING}\n{REVIEW_SCOPE}"),
            Kind::Scout => format!("{ROUTING}\n{SCOUT_SCOPE}"),
            Kind::Own => ROUTING.to_string(),
        }
    }
}

/// What a callee is asked for, as a client that knows presets wrote it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preset {
    pub kind: Kind,
    /// Its text for callers; none is the World's for its kind, as each
    /// release words it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    /// What the account adds to its rules, after the World's for its kind;
    /// for a preset of the account's own, what it does.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub rules: String,
}

impl Preset {
    /// The most either text holds: a callee's settings are kept whole with
    /// each colleague born of it.
    pub const TEXT_MOST: usize = 64 * 1024;

    /// The text its callers are given.
    pub fn prompt(&self) -> &str {
        self.prompt.as_deref().unwrap_or(self.kind.prompt())
    }

    /// Whether a machine from before presets would start it as it is meant:
    /// such a machine gives every callee the reviewer's rules.
    pub fn plain(&self) -> bool {
        self.kind == Kind::Review && self.rules.is_empty()
    }

    pub fn validate(&self, name: &str) -> Result<(), String> {
        let long = |text: &str| text.len() > Self::TEXT_MOST;
        if self.prompt.as_deref().is_some_and(long) || long(&self.rules) {
            return Err(format!("a text of {name} is longer than {} KiB", Self::TEXT_MOST / 1024));
        }
        Ok(())
    }
}

/// The World's texts for one of its presets, for a page that shows them and
/// puts them back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Texts {
    pub kind: Kind,
    pub does: String,
    pub prompt: String,
}

/// The texts of each of the World's presets.
pub fn texts() -> Vec<Texts> {
    Kind::WORLDS
        .into_iter()
        .map(|kind| Texts { kind, does: kind.does().to_string(), prompt: kind.prompt().to_string() })
        .collect()
}

/// The World's text for callers as it reads for a callee in `agent`'s host.
/// The World's texts are written of GPT, run by Codex; a callee in Claude
/// Code is Claude, in the same words otherwise. An account's own text is
/// its own and is never put through this.
pub fn in_host<'a>(text: &'a str, agent: &str) -> std::borrow::Cow<'a, str> {
    let (model, host) = match agent {
        "claude" => ("Claude", "Claude Code"),
        "antigravity" => ("Gemini", "Antigravity"),
        _ => return std::borrow::Cow::Borrowed(text),
    };
    std::borrow::Cow::Owned(
        text.replace("GPT, run by Codex", &format!("{model}, run by {host}"))
            .replace("unless you are GPT too", &format!("unless you are {model} too")),
    )
}

pub const REVIEW_DOES: &str =
    "It reviews code and designs, checks evidence, runs isolated experiments and prepares drafts.";

pub const SCOUT_DOES: &str = "It searches and checks facts without changing the material.";

pub const SCOUT_PROMPT: &str = r#"A scout is GPT, run by Codex, sent to look up facts across files, logs and machines. Give it a specific question and the scope to check. It returns findings with sources and gaps in coverage. Its task is read-only."#;

const ROUTING: &str = r#"Your final message goes to the requesting conversation. `message_colleague` reaches the original requester during the turn. When the user speaks to you directly, answer them with `message_user` (status `reply`)."#;

const REVIEW_SCOPE: &str = "Review, research and drafts leave shared files unchanged. Use your own scratch directory for experiments or deliverables. Run full builds or long tests only on request. Report evidence, impact and gaps, with locations or reproduction steps where relevant.";

const SCOUT_SCOPE: &str = "This is a read-only lookup. Use queries without side effects and handle the search here. Return findings with sources, separating observations, inferences and unexamined areas.";

#[cfg(test)]
mod tests {
    use super::*;

    /// Every word of the World's texts that names its host names Claude
    /// Code's for a callee there, and nothing else of them changes.
    #[test]
    fn the_worlds_texts_read_for_a_callee_in_claude_code() {
        for kind in Kind::WORLDS {
            let claude = in_host(kind.prompt(), "claude");
            assert!(!claude.contains("GPT") && !claude.contains("Codex"), "{kind:?}");
            assert!(claude.contains("Claude, run by Claude Code"), "{kind:?}");
            assert_eq!(in_host(kind.prompt(), "codex"), kind.prompt());
        }
    }

    #[test]
    fn a_kind_a_later_release_names_is_the_accounts_own() {
        let preset: Preset = serde_json::from_str(r#"{"kind":"architect","prompt":"p","rules":"r"}"#).unwrap();
        assert_eq!(preset, Preset { kind: Kind::Own, prompt: Some("p".into()), rules: "r".into() });
        assert_eq!(serde_json::to_string(&Preset::default()).unwrap(), r#"{"kind":"review"}"#);
    }
}
