//! Validate a group against a single archive snapshot and publish one
//! account-record change. Only the local working state is staged.

use super::{Archive, Library, Node, Value, edit::Revision, json, lines, read::Read, tools::parse};
use std::sync::Arc;

impl Archive {
    async fn operation(&mut self, library: &Library, name: &str, mut data: Value) -> Result<Value, String> {
        if name == "remove" {
            let handle = data.as_str().or_else(|| data["topic"].as_str()).ok_or("choose a topic")?;
            let entry = self
                .current
                .entries
                .iter()
                .find(|e| self.handle(e.id) == handle)
                .ok_or("that topic is not in the selected archive")?;
            if self.dream.is_some() && entry.supplemental() {
                return Err("this finding is still pending".into());
            }
            if data["version"].as_str().is_some_and(|v| v != entry.stamp()) {
                return Err("the article changed; read it again".into());
            }
            let id = entry.id;
            let next = Arc::make_mut(&mut self.current);
            next.entries.retain(|e| e.id != id);
            self.loaded.remove(handle);
            return Ok(json!({"removed":handle}));
        }
        if !matches!(name, "write" | "edit" | "revise") {
            return Err("use write, edit or remove".into());
        }
        let fields = data.as_object_mut().ok_or("supply article fields")?;
        let expected = fields.remove("version").map(parse::<String>).transpose()?;
        let edits = fields.remove("edits").map(parse::<Vec<lines::Edit>>).transpose()?;
        if name == "write" && !fields.contains_key("text") {
            return Err("supply the complete article text".into());
        }
        let handle = data["topic"].as_str().map(str::to_owned);
        if name == "edit" && handle.is_none() {
            return Err("select an article to edit".into());
        }
        if self.dream.is_some() && handle.is_none() {
            return Err("Dream cannot add articles".into());
        }
        if let Some(handle) = handle.as_deref() {
            self.load_topics(library, &parse::<Read>(json!({"topics":[handle]}))?).await?;
            let entry = self.writable(handle)?;
            if expected.is_some_and(|stamp| stamp != entry.stamp()) {
                return Err(format!("{handle} changed; read it again"));
            }
        } else if expected.is_some() {
            return Err("a new article has no version".into());
        }
        let mut ranges = Vec::new();
        if let Some(edits) = edits {
            if data.get("text").is_some() || data.get("patch").is_some() {
                return Err("supply edits without text or patch".into());
            }
            let prior = self.writable(handle.as_deref().ok_or("select an article for line edits")?)?;
            let (body, locations) = lines::apply(&prior.text, edits)?;
            data["text"] = json!(body);
            ranges = locations;
        }
        let change = parse::<Revision>(data)?;
        for handle in change.targets() {
            self.load_topics(library, &parse::<Read>(json!({"topics":[handle]}))?).await?;
        }
        let saved = self.revise(change)?;
        let entry = self.writable(&saved)?;
        let mut report = json!({"saved":saved,"version":entry.stamp(),"lines":entry.text.lines().count()});
        if !ranges.is_empty() {
            report["changed_lines"] = json!(ranges);
        }
        Ok(report)
    }

    pub(super) async fn apply(
        &mut self,
        node: &Arc<Node>,
        library: &Library,
        name: &str,
        input: Value,
    ) -> Result<String, String> {
        let (operations, single): (Vec<(String, Value)>, bool) = if name == "batch" {
            let items = input.get("operations").and_then(Value::as_array).ok_or("supply operations")?;
            let mut operations = Vec::new();
            for operation in items {
                let fields = operation
                    .as_object()
                    .filter(|o| o.len() == 1)
                    .ok_or("each operation is one write, edit or remove")?;
                let (method, data) = fields.iter().next().expect("one operation");
                operations.push((method.clone(), data.clone()));
            }
            (operations, false)
        } else if let Some(articles) = input.get("articles").and_then(Value::as_array) {
            (articles.iter().map(|data| (name.to_owned(), data.clone())).collect(), false)
        } else {
            (vec![(name.to_owned(), input)], true)
        };
        if operations.is_empty() {
            return Err("supply at least one operation".into());
        }
        let original = self.current.clone();
        let mut results = Vec::new();
        for (index, (method, fields)) in operations.into_iter().enumerate() {
            match self.operation(library, &method, fields).await {
                Ok(value) => results.push(value),
                Err(error) => {
                    self.current = original;
                    self.loaded.clear();
                    return Err(format!("nothing saved; operation {} ({method}): {error}", index + 1));
                }
            }
        }
        self.commit(node, library).await?;
        if single {
            return Ok(results.remove(0).to_string());
        }
        let count = results.len();
        let mut bytes = 0;
        results.retain(|row| {
            bytes += row.to_string().len() + 1;
            bytes < 28_000
        });
        Ok(json!({"saved_operations":count,"results":results,"more":results.len()<count}).to_string())
    }
}
