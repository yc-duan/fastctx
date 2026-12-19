//! The archivist can inspect its collection and stage cited revisions.

use super::{Archive, Library, Node, Value, edit::Revision, json, read::Read};
use serde::{Deserialize, de::DeserializeOwned};
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Finish {
    wakes: Vec<u64>,
}

fn parse<T: DeserializeOwned>(input: Value) -> Result<T, String> {
    serde_json::from_value(input).map_err(|_| "use only the documented fields and types for this tool".into())
}

impl Archive {
    pub async fn call(
        &mut self,
        node: &Arc<Node>,
        library: &Library,
        tool: &str,
        input: Value,
    ) -> Result<String, String> {
        if !self.valid(node, library) {
            return Err("this assignment or its sources changed".into());
        }
        self.attempts += 1;
        if self.attempts > 128 {
            return Err("the archive turn has reached its operation limit".into());
        }
        if tool != "read"
            && let Some((&wake, &start)) = self.restore.first_key_value()
        {
            return Err(format!(
                "Nothing changed. Recover all pending material with read after compaction. Next: wake {wake}, start {start}."
            ));
        }
        match tool {
            "read" => {
                let query = parse::<Read>(input)?.checked()?;
                self.load_topics(library, &query).await?;
                if !self.valid(node, library) {
                    return Err("the archive changed while reading".into());
                }
                self.read(query)
            }
            "revise" => self.revise(parse::<Revision>(input)?),
            "finish" => {
                let Finish { wakes } = parse(input)?;
                // A thread survives only fully committed turns. Earlier
                // numbers in this thread are already acknowledged, even
                // when compaction has discarded the calls that did it.
                let first = self.received.first().ok_or("no wakes delivered")?.number;
                if wakes.is_empty()
                    || wakes.len() > 32
                    || wakes.iter().any(|&n| n == 0 || (n >= first && !self.received.iter().any(|r| r.number == n)))
                {
                    return Err(format!("acknowledge delivered wake numbers only. Pending: {:?}", self.pending()));
                }
                for record in &mut self.received {
                    record.done |= wakes.contains(&record.number);
                }
                Ok(json!({"remaining":self.pending()}).to_string())
            }
            _ => Err("unknown archive tool".into()),
        }
    }

    pub fn exhausted(&self) -> bool {
        self.attempts > 128
    }
}
