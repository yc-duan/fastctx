//! Each long revision is read in order. Only its last summary is published.
//! A previous scene is a visual reference, never a source of plan facts.

use super::Session;
use fastctx_types::background::{
    brief::{Brief, Picture, Step},
    film::Illustration,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub(super) const INVALID: &str = "The plan agent returned an invalid plan summary";
pub(super) fn instructions(illustrate: bool) -> &'static str {
    if illustrate {
        concat!(include_str!("summary.txt"), "\n", include_str!("composition.txt"))
    } else {
        include_str!("summary.txt")
    }
}

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Image {
    Keep,
    Replace,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Draft {
    title: String,
    steps: Vec<Step>,
    #[serde(skip_serializing_if = "Option::is_none")]
    scene: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    image: Option<Image>,
}

fn schema(illustrate: bool) -> Value {
    let mut spec = json!({
        "type":"object","additionalProperties":false,"required":["title","steps"],
        "properties":{
            "title":{"type":"string"},
            "steps":{"type":"array","minItems":1,"maxItems":5,"items":{
                "type":"object","additionalProperties":false,"required":["state","text"],
                "properties":{"state":{"type":"string","enum":["done","focus","next","waiting"]},
                    "text":{"type":"string"}}
            }}
        }
    });
    if illustrate {
        spec["required"] = json!(["title", "steps", "scene", "image"]);
        spec["properties"]["scene"] = json!({"type":"string"});
        spec["properties"]["image"] = json!({"type":"string","enum":["keep","replace"]});
    }
    spec
}

impl Draft {
    fn brief(&self, illustrate: bool, previous: Option<&Brief>) -> Option<Brief> {
        let picture = match (illustrate, &self.image, self.scene.as_deref()) {
            (false, None, None) => None,
            (true, Some(Image::Keep), Some("")) => Some(previous?.picture.clone()?),
            (true, Some(Image::Replace), Some(scene)) => {
                Some(Picture::Film(Illustration { scene: scene.to_owned(), strokes: None }))
            }
            _ => return None,
        };
        let brief = Brief { title: self.title.clone(), steps: self.steps.clone(), picture };
        brief.validate().ok()?;
        Some(brief)
    }
}

pub(super) async fn summarize(
    session: &mut Session<'_>,
    markdown: &str,
    illustrate: bool,
    previous: Option<&Brief>,
) -> Result<(Brief, bool), String> {
    let size = (session.window() / 3).clamp(8192, 256 * 1024);
    let mut rest = markdown;
    let mut parts = Vec::new();
    while !rest.is_empty() {
        let end = rest.floor_char_boundary(size.min(rest.len()));
        let end = if end < rest.len() {
            rest[..end].rfind('\n').filter(|i| *i > size / 2).map_or(end, |i| i + 1)
        } else {
            end
        };
        let (text, next) = rest.split_at(end);
        parts.push(text);
        rest = next;
    }
    let schema = schema(illustrate);
    let mut summary = None;
    for (n, part) in parts.iter().enumerate() {
        let mut input = json!({"part":n+1,"parts":parts.len(),"plan":part,"prior_summary":summary});
        if illustrate {
            input["previous_summary"] = previous
                .and_then(|p| {
                    let Picture::Film(art) = p.picture.as_ref()? else { return None };
                    Some(json!({"title":p.title,"steps":p.steps,"scene":art.scene}))
                })
                .unwrap_or(Value::Null);
        }
        let parse = |text: &str| {
            let draft = serde_json::from_str::<Draft>(text).ok()?;
            let brief = draft.brief(illustrate, previous)?;
            Some((draft, brief))
        };
        let output = session.ask(&input.to_string(), schema.clone()).await?;
        let (draft, brief) = match parse(&output) {
            Some(valid) => valid,
            None => {
                let correction = "Correct the last summary. Use only the schema. Respect every length limit and use focus at most once. Keep the facts unchanged.";
                parse(&session.ask(correction, schema.clone()).await?).ok_or(INVALID)?
            }
        };
        if n + 1 == parts.len() {
            return Ok((brief, draft.image == Some(Image::Keep)));
        }
        summary = Some(draft);
    }
    Err("a plan needs text".into())
}
