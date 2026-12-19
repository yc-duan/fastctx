//! Operations on explicit file identities. A destructive change is
//! reviewed against the version that counted its uses.

use super::{Command, View, World, storage};
use anyhow::{Context, Result};
use fastctx_types::{NoticeId, storage::Entry};
use storage::FileAction;

fn selected<'a>(entries: &'a [Entry], ids: &[NoticeId]) -> Result<Vec<&'a Entry>> {
    let mut result = Vec::new();
    let index: std::collections::BTreeMap<_, _> = entries.iter().map(|e| (&e.file.original.id, e)).collect();
    let mut seen = std::collections::BTreeSet::new();
    for id in ids {
        if seen.insert(id) {
            result.push(*index.get(id).with_context(|| format!("no stored file {id} in this account"))?);
        }
    }
    Ok(result)
}

fn list(entries: &[&Entry], json: bool) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string_pretty(entries)?);
        return Ok(());
    }
    if entries.is_empty() {
        println!("no stored files");
    }
    for Entry { file, .. } in entries {
        println!(
            "{}  {}  {}  {}  {} uses{}",
            file.original.id,
            file.file.name,
            file.name,
            super::super::size(file.file.size),
            file.uses.len(),
            if file.kept { "  kept" } else { "" }
        );
    }
    Ok(())
}

pub(super) async fn run(world: &World, view: &View, command: Command, json: bool) -> Result<()> {
    let entries = storage::files(world, view).await?;
    let (ids, action) = match command {
        Command::Files => return list(&entries.iter().collect::<Vec<_>>(), json),
        Command::Keep { ref ids, remove, yes } => {
            let picked = selected(&entries, ids)?;
            if remove && !yes && picked.iter().any(|e| e.file.uses.is_empty()) {
                list(&picked, json)?;
                anyhow::bail!("removing protection also deletes unused originals. Add --yes to allow this");
            }
            (ids, FileAction::Keep(!remove))
        }
        Command::Move { computer, ref ids } => {
            let to = super::device(view, &computer, true)?;
            anyhow::ensure!(to.online, "the storage computer {computer} is offline");
            (ids, FileAction::Move(&to.id))
        }
        Command::Delete { ref ids, yes } => {
            if !yes {
                list(&selected(&entries, ids)?, json)?;
                eprintln!("every link to these originals will stop working. Add --yes to delete permanently");
                return Ok(());
            }
            (ids, FileAction::Delete)
        }
        Command::Save { id, path } => {
            let entry = selected(&entries, &[id])?[0];
            anyhow::ensure!(!path.try_exists()?, "{} already exists", path.display());
            storage::save_as(world, entry.file.download(), &path).await?;
            if json {
                println!("{}", serde_json::json!({"saved":path,"bytes":entry.file.file.size}));
            } else {
                println!("saved {} to {}", super::super::size(entry.file.file.size), path.display());
            }
            return Ok(());
        }
        Command::Attach { id, conversation } => {
            let entry = selected(&entries, &[id])?[0];
            let added = storage::add_to_draft(world, view, entry, &conversation).await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&added)?);
            } else {
                println!("{} added to the draft of {}", added.file.name, conversation.tag());
            }
            return Ok(());
        }
        _ => anyhow::bail!("expected a file operation"),
    };
    let mut changed = Vec::new();
    for entry in selected(&entries, ids)? {
        let id = &entry.file.original.id;
        let updated = storage::change(world, view, entry, action)
            .await
            .with_context(|| format!("changing {id} after {} completed operations", changed.len()))?;
        if json {
            changed.push(serde_json::json!({"id":id,"entry":updated}));
        } else {
            let result = match updated {
                Some(current) => {
                    format!("stored on {}{}", current.file.name, if current.file.kept { " (kept)" } else { "" })
                }
                None => "deleted".to_string(),
            };
            println!("{id}  {result}");
            changed.push(serde_json::Value::Null);
        }
    }
    if json {
        println!("{}", serde_json::to_string_pretty(&changed)?);
    }
    Ok(())
}
