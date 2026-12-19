//! Reconcile one directory at a time. Compare topic digests, fetch only
//! changed bodies in bounded pages, and never wait on the hub under a file lock.

use super::{
    Library, Node,
    disk::{self, Draft, Scan, Versions},
    markdown, paths,
    queue::{Job, Need, Ready},
};
use crate::replicas::{bodies::Text, files};
use fastctx_net::memories;
use fastctx_types::memories::{Book, Entry, FileEdit, Manual, PAGE_ENTRIES, PERSONAL, Project};
use std::{collections::BTreeMap, io, path::Path, sync::Arc};

async fn local<T: Send + 'static>(
    node: &Arc<Node>,
    library: &Arc<Library>,
    job: &Job,
    apply: impl FnOnce(&Node, &Library, &Path) -> io::Result<T> + Send + 'static,
) -> Result<T, String> {
    let (node, library, job) = (node.clone(), library.clone(), job.clone());
    fastctx_platform::task::blocking(move || {
        let _held = node.replicas.state.publication.read();
        if !library.files.valid(&job) {
            return Err(io::Error::other("memory directory changed"));
        }
        let folder = paths::folder(&node, &library, &job.key)?;
        apply(&node, &library, &folder)
    })
    .await
    .map_err(|e| e.to_string())
}

struct Candidate {
    edit: FileEdit,
    file: String,
    seen: Text,
}

/// Never adopt a changed file as a new topic if its original ID has
/// disappeared. A stale edit is kept beside the new projection for recovery.
fn changed(
    node: &Node,
    library: &Library,
    folder: &Path,
    book: &Book,
    version: Option<u64>,
    scan: &mut Scan,
    draft: Draft,
) -> io::Result<Option<Candidate>> {
    let path = folder.join(&draft.name);
    let prior = draft.id.and_then(|id| scan.versions.entries.get(&id).map(|local| (id, local)));
    let intro = book.project.is_none() && draft.name == "about-me.md";
    let article = if let Some((id, local)) = prior {
        let Some(article) = book.find(id).filter(|e| e.stamp() == local.digest) else {
            return Ok(None);
        };
        Some(article)
    } else {
        if intro && book.entries.iter().any(Entry::about_owner) {
            super::recovery::finish(folder, &draft.name)?;
            return Ok(None);
        }
        None
    };
    let Some(bytes) = files::settled(&path, markdown::MAX)? else { return Ok(None) };
    let checked = markdown::parse(&bytes, library.revision, prior.map(|(id, v)| (id, v.digest.as_str())), intro)
        .and_then(|edit| {
            edit.validate(article).map_err(io::Error::other)?;
            Ok(edit)
        });
    let edit = match checked {
        Ok(edit) => edit,
        Err(why) => {
            // Leave invalid new files alone. Preserve an invalid replacement
            // before restoring the last acknowledged text at its stable name.
            if let Some((id, _)) = prior {
                disk::keep(node, library, &path, &bytes, &why.to_string())?;
                disk::retire(node, library, &path, &Text::of_bytes(&bytes))?;
                scan.missing.insert(id);
            }
            return Ok(None);
        }
    };
    let seen = Text::of_bytes(&bytes);
    if edit.id.is_none()
        && book.entries.iter().any(|entry| {
            entry.title == edit.name
                && entry.description == edit.description
                && entry.about_owner() == edit.about_owner
                && entry.text_hash() == format!("raw:{}", Text::of(edit.text.trim()).hash)
        })
    {
        // Lost receipt after adding a new file. Do not duplicate the article.
        disk::retire(node, library, &path, &seen)?;
        super::recovery::finish(folder, &draft.name)?;
        return Ok(None);
    }
    if edit.id.is_none() && !super::recovery::begin(folder, &draft.name, &seen, version)? {
        disk::keep(node, library, &path, &bytes, "the archive changed before a draft could be confirmed")?;
        disk::retire(node, library, &path, &seen)?;
        super::recovery::finish(folder, &draft.name)?;
        return Ok(None);
    }
    Ok(Some(Candidate { edit, file: draft.name, seen }))
}

async fn commit(
    node: &Arc<Node>,
    library: &Arc<Library>,
    job: &Job,
    version: Option<u64>,
    candidate: Candidate,
) -> Result<(), String> {
    let Candidate { edit, file, seen } = candidate;
    let added = edit.id.is_none();
    if !library.files.valid(job) || !paths::permitted(node, library, &job.key) {
        return Err("the memory directory changed before submission".into());
    }
    let written =
        memories::write(&library.link, &library.account().account, &job.key, version, &Manual::File { edit }).await?;
    library.books.changed(Some(&job.key), Some(written));
    library.files.changed(Some(&job.key), false);
    let (node, library, key) = (node.clone(), library.clone(), job.key.clone());
    fastctx_platform::task::blocking(move || {
        let _held = node.replicas.state.publication.read();
        let folder = paths::folder(&node, &library, &key)?;
        if added && file != "about-me.md" {
            disk::retire(&node, &library, &folder.join(&file), &seen)?;
        }
        if added {
            super::recovery::finish(&folder, &file)?;
        }
        disk::tell(
            &node,
            &library,
            format!("Memory {file} saved in the {} archive.", if key == PERSONAL { "personal" } else { "project" }),
        );
        Ok::<(), io::Error>(())
    })
    .await
    .map_err(|e| e.to_string())
}

fn missing(book: &Book, scan: &Scan) -> (Vec<Entry>, Vec<u64>) {
    let mut live = BTreeMap::new();
    let mut want = Vec::new();
    for entry in &book.entries {
        live.insert(entry.id, entry.about_owner());
        if scan.missing.contains(&entry.id)
            || scan.versions.entries.get(&entry.id).is_none_or(|old| old.digest != entry.stamp())
        {
            want.push(entry.clone());
        }
    }
    let gone = scan
        .versions
        .entries
        .iter()
        .filter_map(|(id, old)| (live.get(id) != Some(&old.intro)).then_some(*id))
        .collect();
    (want, gone)
}

async fn materialize(
    node: &Arc<Node>,
    library: &Arc<Library>,
    job: &Job,
    project: Option<Project>,
    version: Option<u64>,
    mut versions: Versions,
    want: Vec<Entry>,
) -> Result<(), String> {
    versions.revision = None;
    let mut remaining = want.into_iter().peekable();
    while remaining.peek().is_some() {
        if !library.files.valid(job) || !paths::permitted(node, library, &job.key) {
            return Err("the memory directory changed during download".into());
        }
        let mut page = Book { project: project.clone(), ..Book::default() };
        let mut size = 0usize;
        while let Some(row) = remaining.peek() {
            size = size.saturating_add(row.resident_bytes());
            if page.entries.len() == PAGE_ENTRIES || (size > 2 << 20 && !page.entries.is_empty()) {
                break;
            }
            page.entries.push(remaining.next().expect("peeked topic"));
        }
        library.articles.fill(library, version, &mut page).await?;
        let key = job.key.clone();
        versions = local(node, library, job, move |n, l, folder| {
            for entry in page.entries {
                disk::present(n, l, folder, &key, &mut versions, &entry)?;
            }
            disk::save(folder, &versions)?;
            Ok(versions)
        })
        .await?;
    }
    versions.revision = version;
    local(node, library, job, move |_, _, folder| disk::save(folder, &versions)).await
}

pub(super) async fn reconcile(
    node: &Arc<Node>,
    library: &Arc<Library>,
    job: &Job,
    project: Option<Project>,
) -> Result<Ready, String> {
    let key = job.key.clone();
    let thorough = job.need == Need::Verify;
    let scan = local(node, library, job, move |n, l, folder| disk::scan(n, l, folder, &key, thorough)).await?;
    if let Some(ready) = job.prior
        && job.need != Need::Refresh
        && scan.missing.is_empty()
        && scan.edits.is_empty()
    {
        return Ok(ready);
    }
    if let Some(v) = job.announced
        && scan.versions.revision == Some(v)
        && scan.missing.is_empty()
        && scan.edits.is_empty()
    {
        fastctx_platform::readings::counter("memories.files.already_current").add(1);
        return Ok(Ready { version: Some(v) });
    }
    // Bringing many inactive projects onto the organizer's disk must not
    // evict a running organizer's or an open conversation's hot directory.
    let (version, book) = match library.books.versioned(project.as_ref()) {
        Some(found) => found,
        None => {
            fastctx_platform::readings::counter("memories.files.directory_read").add(1);
            let (version, book) = memories::book(&library.link, &library.account().account, project.clone()).await?;
            (version, Arc::new(book))
        }
    };
    let (mut scan, candidate) = if scan.edits.is_empty() {
        (scan, None)
    } else {
        let book = book.clone();
        local(node, library, job, move |node, library, folder| {
            let mut scan = scan;
            for draft in std::mem::take(&mut scan.edits) {
                if let Some(edit) = changed(node, library, folder, &book, version, &mut scan, draft)? {
                    return Ok((scan, Some(edit)));
                }
            }
            Ok((scan, None))
        })
        .await?
    };
    if let Some(edit) = candidate {
        commit(node, library, job, version, edit).await?;
        return Ok(Ready { version });
    }
    let (want, gone) = missing(&book, &scan);
    let changed = !gone.is_empty();
    if changed {
        let key = job.key.clone();
        scan.versions = local(node, library, job, move |node, library, folder| {
            let mut versions = scan.versions;
            for id in gone {
                if let Some(old) = versions.entries.remove(&id) {
                    let path = folder.join(disk::name(&key, id, old.intro));
                    disk::retire(node, library, &path, &old.projected.text)?;
                }
            }
            Ok(versions)
        })
        .await?;
    }
    if !want.is_empty() || changed || scan.versions.revision != version {
        materialize(node, library, job, project, version, scan.versions, want).await?;
    }
    Ok(Ready { version })
}
