//! Reads carry exact evidence. A successful revision already has a hub receipt.

use super::{Archive, Library, Node, Value, json, read::Read};
use serde::{Deserialize, de::DeserializeOwned};
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Response {
    id: String,
    text: String,
}

pub(super) fn parse<T: DeserializeOwned>(input: Value) -> Result<T, String> {
    serde_json::from_value(input).map_err(|_| "use only the documented fields and types for this tool".into())
}

impl Archive {
    pub(super) async fn commit(&mut self, node: &Node, library: &Library) -> Result<(), String> {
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
        if self.dream.is_some()
            && (!fastctx_types::memories::archive_tools(true).contains(&tool) || input.get("suggestions").is_some())
        {
            return Err("Dream works only in existing memory archives".into());
        }
        match tool {
            "read" => {
                if input["archives"] == true {
                    let view = library.link.view();
                    let start = input["start"].as_u64().unwrap_or(0) as usize;
                    let mut projects = fastctx_net::memories::projects(&view, &library.account().account).skip(start);
                    let rows = projects.by_ref().take(100).collect::<Vec<_>>();
                    let next = projects.next().map(|_| start + rows.len());
                    return Ok(
                        json!({"personal":"personal","selected":self.key(),"rows":rows,"next_start":next}).to_string()
                    );
                }
                if input.get("topic").is_some() {
                    return self.read_lines(library, input).await;
                }
                let query = parse::<Read>(input)?.checked()?;
                self.load_topics(library, &query).await?;
                if !self.valid(node, library) {
                    return Err("the archive changed while reading".into());
                }
                self.read(query)
            }
            "remove" | "revise" | "write" | "edit" | "batch" => self.apply(node, library, tool, input).await,
            "rg" => self.find(library, input).await,
            "pending" => {
                let messages: Vec<_> = self
                    .received
                    .iter()
                    .filter(|r| !r.done)
                    .filter_map(|r| {
                        r.wake.owner.as_ref().map(|m| json!({"id":m.id,"text":m.text,"scope":r.wake.key()}))
                    })
                    .collect();
                Ok(json!({"messages":messages}).to_string())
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
