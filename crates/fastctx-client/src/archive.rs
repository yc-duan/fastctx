//! Portable copies of a project's visible record or a collection of notes.
//! No filesystem traversal is involved. Each document comes from the same
//! authorized, versioned interface used to display it.

mod package;

use crate::{Error, TownRecord, World};
use fastctx_platform::task::blocking;
use fastctx_types::TownName;
use fastctx_types::history::{HistoryCall, HistoryReply, HistoryRevision, Scope, markdown};
use futures_util::{StreamExt, TryStreamExt, stream};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Source {
    Project { project: TownName },
    Notes { scope: Scope },
}

impl Source {
    fn scope(&self) -> Scope {
        match self {
            Self::Project { project } => Scope::Project { project: project.clone() },
            Self::Notes { scope } => scope.clone(),
        }
    }

    pub fn filename(&self) -> String {
        match self {
            Self::Project { project } => format!("fastctx-project-{project}.zip"),
            Self::Notes { scope: Scope::Project { project } } => format!("fastctx-notes-{project}.zip"),
            Self::Notes { scope: Scope::Conversation { resident, .. } } => format!("fastctx-notes-{resident}.zip"),
        }
    }

    async fn record(&self, world: &World) -> Result<Option<TownRecord>, Error> {
        if let Self::Project { project } = self {
            return world.town(Some(project.clone())).await.map(Some);
        }
        Ok(None)
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Progress {
    pub done: usize,
    pub total: usize,
}

/// A completed, private archive. Dropping it cancels publication.
pub struct Archive {
    pub file: NamedTempFile,
    pub notes: usize,
}

const CHANGED: &str = "The project or notes changed during export. Try again.";

async fn catalog(world: &World, scope: Scope) -> Result<Vec<HistoryRevision>, Error> {
    let HistoryReply::Catalog { mut catalog } = world.history(HistoryCall::List { scope }).await? else {
        return Err(Error::Unexpected("expected a note catalog".into()));
    };
    catalog.documents.retain(|entry| !entry.retired && !entry.deleted);
    catalog.documents.sort_by(|left, right| left.name.cmp(&right.name));
    for note in &catalog.documents {
        markdown::check_name(&note.name).map_err(Error::Other)?;
    }
    Ok(catalog.documents)
}

async fn document(world: &World, scope: Scope, revision: &HistoryRevision) -> Result<String, Error> {
    let read = HistoryCall::Read { scope, name: revision.name.clone(), version: Some(revision.version) };
    let HistoryReply::Document { document } = world.history(read).await? else {
        return Err(Error::Unexpected("expected a note".into()));
    };
    if &document.revision != revision {
        return Err(Error::Other(CHANGED.into()));
    }
    Ok(document.text)
}

/// Pin the visible revisions, keep only a small number of reads in flight,
/// and recheck access and versions before handing the file to the caller.
pub async fn prepare(
    world: &World,
    source: Source,
    directory: PathBuf,
    progress: impl Fn(Progress) + Send + Sync,
) -> Result<Archive, Error> {
    let record = source.record(world).await?;
    let scope = source.scope();
    let notes = catalog(world, scope.clone()).await?;
    let total = notes.len();
    progress(Progress { done: 0, total });
    let (mut writer, record) = blocking(move || {
        let mut writer = package::Package::start(&directory)?;
        if let Some(snapshot) = &record {
            writer.project(snapshot)?;
        }
        Ok::<_, Error>((writer, record))
    })
    .await?;
    {
        let mut inputs = stream::iter(0..total).map(|index| document(world, scope.clone(), &notes[index])).buffered(4);
        let mut done = 0;
        while let Some(text) = inputs.try_next().await? {
            let name = notes[done].name.clone();
            let version = notes[done].version;
            writer = blocking(move || {
                writer.note(&name, version, &text)?;
                Ok::<_, Error>(writer)
            })
            .await?;
            done += 1;
            progress(Progress { done, total });
        }
    }
    if catalog(world, scope).await? != notes || source.record(world).await? != record {
        return Err(Error::Other(CHANGED.into()));
    }
    let file = blocking(move || writer.finish(&source)).await?;
    Ok(Archive { file, notes: total })
}

/// Publish a finished ZIP beside its staging file without replacing a
/// destination created while remote notes were being read.
pub async fn save(world: &World, source: Source, path: &Path) -> Result<usize, Error> {
    let directory = crate::export_file::directory(path)?;
    let archive = prepare(world, source, directory.to_path_buf(), |_| {}).await?;
    let destination = path.to_path_buf();
    blocking(move || {
        crate::export_file::publish(archive.file, &destination)?;
        Ok(archive.notes)
    })
    .await
}
