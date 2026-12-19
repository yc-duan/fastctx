//! Reading an original neither selects a destination nor closes the import.
use super::{Import, available, history_proof};
use crate::memories::{agent::Runner, evidence, organize::Archive, research::excerpt};
use fastctx_types::memories::source::Passage;
use serde_json::{Value, json};

impl Import {
    pub(in crate::memories) async fn original(
        runner: &mut Runner<'_>,
        archive: &mut Archive,
        input: &Value,
    ) -> Result<String, String> {
        let key = input["note"].as_str().ok_or("choose the key of an original")?;
        let start = input["start"].as_u64().unwrap_or(0) as usize;
        let item = runner.imports.originals.get_mut(key).ok_or("unknown original")?;
        if item.excluded {
            return Err("the requested original is excluded".into());
        }
        let library = runner.library;
        let account = &library.account().account;
        let source = item.resident.as_ref().and_then(|id| runner.feed.sources.get(id));
        let doc = if let Some(project) = &item.project {
            if library.scope(Some(&project.name)) != Some(Some(project.clone())) {
                return Err("the original has left this project".into());
            }
            library.link.history_current(account, &project.id, &item.name).await?
        } else {
            let source = source.filter(|s| s.still_owned(runner.node, library)).ok_or("the source is unavailable")?;
            library.link.conversation_history_read(account, &source.address, &item.name, None).await?
        };
        let rev = &doc.revision;
        if !available(rev)
            || rev.name != item.name
            || evidence::private(&doc.text)
            || evidence::opted_out(&doc.text)
            || source.is_some_and(|s| !s.still_owned(runner.node, library) || rev.author.stamp.at < s.entered)
        {
            item.excluded = true;
            return Err("the original was withdrawn or excluded".into());
        }
        let version = rev.version.to_string();
        if rev.version != item.version {
            item.version = rev.version;
            item.description = rev.description.clone();
        }
        if (start != 0 || input["version"].is_string()) && input["version"].as_str() != Some(&version) {
            return Err("the original changed, reopen the latest version".into());
        }
        let (part, next) = excerpt(&doc.text, start)?;
        let project = item.project.as_ref().or_else(|| source.and_then(|s| s.project.as_ref()));
        let scope = project.map_or(fastctx_types::memories::PERSONAL, |p| p.id.as_str());
        let proof = history_proof(&doc, source.map(|s| s.address.clone()));
        let passage =
            archive.research.remember_in(scope, Passage { evidence: proof, text: part.into() }, source.cloned());
        let result =
            json!({"passage":passage,"project":project,"note":key,"text":part,"version":version,"next_start":next});
        Ok(result.to_string())
    }
}
