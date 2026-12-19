//! One short, versioned list. The drawing can arrive after its text.

use super::film::Illustration;
use crate::Address;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Done,
    Focus,
    Next,
    Waiting,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub text: String,
    pub state: State,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Brief {
    pub title: String,
    /// None is a finished text-only card. A film without strokes is still being drawn.
    pub picture: Option<Picture>,
    pub steps: Vec<Step>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Picture {
    Film(Illustration),
    /// A local fallback, also used by cards saved before custom artwork.
    Original(String),
}

impl Picture {
    pub fn pending(&self) -> bool {
        matches!(self, Self::Film(Illustration { strokes: None, .. }))
    }

    fn valid(&self) -> bool {
        match self {
            Self::Film(art) => art.validate(),
            Self::Original(name) => PICTURES.contains(&name.as_str()),
        }
    }
}

const PICTURES: &[&str] = &[
    "phone",
    "memory",
    "interview",
    "writing",
    "research",
    "comparison",
    "code",
    "design",
    "network",
    "transfer",
    "lesson",
    "journey",
    "experiment",
    "release",
    "audio",
    "data",
    "repair",
    "checklist",
];

pub(super) fn line(text: &str, limit: usize) -> bool {
    !text.trim().is_empty()
        && text.trim() == text
        && !text.chars().any(|c| c.is_control() || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        && text.chars().map(|c| if c.is_ascii() { 1 } else { 2 }).sum::<usize>() <= limit
}

impl Brief {
    pub fn pending(&self) -> bool {
        self.picture.as_ref().is_some_and(Picture::pending)
    }

    pub fn validate(&self) -> Result<(), String> {
        if !line(&self.title, 28)
            || self.picture.as_ref().is_some_and(|picture| !picture.valid())
            || !(1..=5).contains(&self.steps.len())
            || self.steps.iter().filter(|s| s.state == State::Focus).count() > 1
            || self
                .steps
                .iter()
                .enumerate()
                .any(|(n, step)| !line(&step.text, 32) || self.steps[..n].iter().any(|e| e.text == step.text))
        {
            return Err("the plan summary is not a valid short list".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Publication {
    pub owner: Address,
    pub version: u64,
    pub at: Timestamp,
    pub settings: u64,
    pub brief: Option<Brief>,
}

/// A card's first publication fixes its place. A later illustration of
/// the same plan version updates the contents, never the placement.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edition {
    pub published: Timestamp,
    pub revision: u64,
    #[serde(flatten)]
    pub card: Publication,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page {
    /// The settings revision authorizing this page. A change invalidates older reads.
    pub settings: u64,
    pub cards: Vec<Edition>,
    pub before: Option<u64>,
    /// Old hubs can supply only the most recent live card.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub latest_only: bool,
}
