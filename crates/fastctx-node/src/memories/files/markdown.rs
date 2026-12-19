//! The front matter contains only the human name and description. JSON
//! strings are single-line YAML scalars even for older multiline names.

use crate::replicas::bodies::normalized;
use fastctx_types::memories::{Entry, FileEdit, TOPIC_BYTES};
use std::io;

pub(super) const MAX: u64 = (TOPIC_BYTES * 2 + 8192) as u64;

pub(super) fn name(personal: bool, id: u64, intro: bool) -> String {
    if personal && intro {
        return "about-me.md".to_owned();
    }
    format!("{}{id}.md", if personal { 'p' } else { 't' })
}

pub(super) fn render(entry: &Entry) -> String {
    let scalar = |s: &str| serde_json::to_string(s).expect("a text field serializes");
    format!(
        "---\nname: {}\ndescription: {}\n---\n{}\n",
        scalar(&entry.title),
        scalar(&entry.description),
        normalized(&entry.text).trim_end()
    )
}

fn field(line: Option<&str>, key: &str) -> io::Result<String> {
    let value = line
        .and_then(|row| row.strip_prefix(key))
        .map(str::trim)
        .ok_or_else(|| io::Error::other(format!("expected {key} in the memory file header")))?;
    if value.starts_with('"') {
        serde_json::from_str::<String>(value).map_err(|_| io::Error::other("invalid quoted memory field"))
    } else {
        Ok(value.to_owned())
    }
}

pub(super) fn parse(bytes: &[u8], settings: u64, prior: Option<(u64, &str)>, intro: bool) -> io::Result<FileEdit> {
    let body = normalized(std::str::from_utf8(bytes).map_err(|_| io::Error::other("save memory files as UTF-8"))?);
    let mut lines = body.splitn(5, '\n');
    if lines.next() != Some("---") {
        return Err(io::Error::other("expected Markdown front matter"));
    }
    let name = field(lines.next(), "name:")?;
    let description = field(lines.next(), "description:")?;
    if lines.next() != Some("---") {
        return Err(io::Error::other("expected --- after the memory description"));
    }
    let text = lines.next().unwrap_or_default().trim().to_owned();
    if name.trim().is_empty() || text.is_empty() || text.len() > TOPIC_BYTES {
        return Err(io::Error::other("a memory needs a name and nonempty Markdown up to 512 KiB"));
    }
    if [&name, &description, &text].iter().any(|s| crate::credential_shape::in_text(s)) {
        return Err(io::Error::other("remove credentials before saving a memory"));
    }
    Ok(FileEdit {
        settings,
        id: prior.map(|(id, _)| id),
        before: prior.map(|(_, s)| s.to_owned()),
        name,
        description,
        text,
        about_owner: intro,
    })
}
