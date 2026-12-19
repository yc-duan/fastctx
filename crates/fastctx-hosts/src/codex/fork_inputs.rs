//! Only handover identities and file references carry over from the
//! official thread. Release the rest of each page as it arrives.

use super::{CodexHost, history, items};
use fastctx_types::session::{Happened, UserMessage, attachments::Envelope};
use serde_json::json;
use std::collections::BTreeSet;
use std::sync::Arc;

#[derive(Default)]
pub struct ForkInputs {
    pub clients: BTreeSet<String>,
    pub files: Vec<Envelope>,
}

impl ForkInputs {
    fn take(&mut self, text: &str, message: &UserMessage) {
        if let Some(client) = &message.client_id {
            self.clients.insert(client.clone());
        }
        let before = self.files.len();
        self.files
            .extend(message.content.iter().filter_map(|block| Some(Envelope::read(block.get("text")?.as_str()?)?.0)));
        if self.files.len() == before
            && let Some((envelope, _)) = Envelope::read(text)
        {
            self.files.push(envelope);
        }
    }
}

impl CodexHost {
    /// Collect only the inputs in the fork that the host actually created.
    pub async fn fork_inputs(
        self: &Arc<Self>,
        thread: &str,
        owner: &fastctx_types::Address,
    ) -> Result<ForkInputs, String> {
        let server = self.server().await?;
        let meta = server.request("thread/read", json!({"threadId": thread, "includeTurns": false})).await?;
        let mut inputs = ForkInputs::default();
        if meta["thread"]["historyMode"] == "paginated" {
            history::each_page(
                &server,
                "thread/items/list",
                json!({"threadId": thread, "sortDirection": "asc"}),
                &mut |entry| {
                    let item = &entry["item"];
                    if item["type"] == "userMessage"
                        && let items::Read::Words { text, message } = items::read(item, true)
                    {
                        inputs.take(&text, &message);
                    }
                    Ok(())
                },
            )
            .await
            .map_err(|e| e.to_string())?;
        } else {
            for event in self.history(thread, owner).await? {
                if let Happened::Heard { message: Some(message), text, .. } = event.happened {
                    inputs.take(&text, &message);
                }
            }
        }
        Ok(inputs)
    }
}
