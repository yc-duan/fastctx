//! Reads carry exact evidence. A successful revision already has a hub receipt.

use super::{Archive, Library, Node, Value, edit::Revision, json, read::Read};
use serde::{Deserialize, de::DeserializeOwned};
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Response {
    id: String,
    text: String,
}

fn parse<T: DeserializeOwned>(input: Value) -> Result<T, String> {
    serde_json::from_value(input).map_err(|_| "use only the documented fields and types for this tool".into())
}

impl Archive {
    async fn commit(&mut self, node: &Node, library: &Library) -> Result<(), String> {
        match self.publish(node, library).await {
            Ok(change) => {
                self.activity = Some(change);
                Ok(())
            }
            Err(error) => {
                self.publication_error = true;
                self.current = self.original.clone();
                Err(error)
            }
        }
    }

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
        match tool {
            "read" => {
                let query = parse::<Read>(input)?.checked()?;
                self.load_topics(library, &query).await?;
                if !self.valid(node, library) {
                    return Err("the archive changed while reading".into());
                }
                self.read(query)
            }
            "remove" => {
                let handle = input.get("topic").and_then(Value::as_str).ok_or("choose a topic")?;
                let Some(entry) = self.current.entries.iter().find(|e| self.handle(e.id) == handle) else {
                    return Err("that topic is not in this archive".into());
                };
                let id = entry.id;
                let mut next = (*self.current).clone();
                next.entries.retain(|e| e.id != id);
                self.current = Arc::new(next);
                self.loaded.remove(handle);
                self.commit(node, library).await?;
                Ok(json!({"removed":handle}).to_string())
            }
            "revise" => {
                for citation in input.get("evidence").and_then(Value::as_array).into_iter().flatten() {
                    if let Some(id) = citation["passage"].as_u64() {
                        self.research.verify(node, library, self.project.as_ref(), id).await?;
                    }
                }
                let change = parse::<Revision>(input)?;
                for handle in change.targets() {
                    let query = parse::<Read>(json!({"topics":[handle]}))?.checked()?;
                    self.load_topics(library, &query).await?;
                }
                let handle = self.revise(change)?;
                self.commit(node, library).await?;
                Ok(json!({"saved":handle}).to_string())
            }
            "reply" => {
                let response = parse::<Response>(input)?;
                let record = self
                    .received
                    .iter_mut()
                    .find(|r| !r.done && r.wake.owner.as_ref().is_some_and(|m| m.id == response.id))
                    .ok_or("choose an unanswered owner message")?;
                if response.text.trim().is_empty()
                    || response.text.len() > 32 * 1024
                    || crate::credential_shape::in_text(&response.text)
                {
                    return Err("send a short reply without credentials".into());
                }
                super::super::mail::receipt(library, record.wake.key(), &response.id, Some(&response.text)).await?;
                record.done = true;
                Ok(json!({"replied":response.id}).to_string())
            }
            _ => Err("unknown archive tool".into()),
        }
    }
}
