//! Foreground context and explicit browsing use the same topic names and descriptions.

use super::{Book, Entry, Project};
use std::fmt::Write;

pub const NAME_CHARS: usize = 32;
pub const DESCRIPTION_CHARS: usize = 80;

/// Existing headings can still be read and their articles can be corrected.
/// New or changed fields use the same limit in the editor, files and tools.
pub fn check_heading(prior: Option<&Entry>, name: &str, description: &str) -> Result<(), String> {
    if name.trim().is_empty()
        || (prior.is_none_or(|e| e.title != name)
            && (name.chars().count() > NAME_CHARS || name.contains(char::is_control)))
    {
        return Err(format!("use up to {NAME_CHARS} characters on one line for the name"));
    }
    if prior.is_none_or(|e| e.description != description)
        && (description.chars().count() > DESCRIPTION_CHARS || description.contains(char::is_control))
    {
        return Err(format!("use up to {DESCRIPTION_CHARS} characters on one line for the description"));
    }
    Ok(())
}

pub fn label(s: &str, chars: usize) -> String {
    let mut raw = s.split_whitespace().flat_map(|w| std::iter::once(' ').chain(w.chars())).skip(1);
    let mut value: String = raw.by_ref().take(chars).collect();
    if raw.next().is_some() {
        value.push('…');
    }
    value
}

/// Keep existing @section queries working even though sections are no longer shown as a directory.
pub fn section(entry: &Entry) -> String {
    if !entry.section.trim().is_empty() {
        label(&entry.section, 36)
    } else if entry.supplemental() {
        "Notes".into()
    } else if entry.pinned {
        "User records".into()
    } else {
        match entry.category {
            super::Category::Preference => "Preferences",
            super::Category::Lesson => "Findings",
            super::Category::Decision => "Decisions",
            super::Category::Handoff => "Handoffs",
        }
        .into()
    }
}

pub fn heading(entry: &Entry) -> String {
    let mut name = entry.title.split_whitespace().collect::<Vec<_>>().join(" ");
    let description = entry.description.split_whitespace().collect::<Vec<_>>().join(" ");
    if !description.is_empty() {
        let _ = write!(name, " — {description}");
    }
    name
}

/// The account record bounds the directory. Deliver every live heading
/// without changing formats when an archive grows.
pub fn append(text: &mut String, book: &Book, project: Option<&Project>) {
    let mut entries = book.entries.iter().collect::<Vec<_>>();
    if entries.is_empty() {
        return;
    }
    entries.sort_unstable_by_key(|e| (!e.about_owner(), e.id));
    let prefix = match project {
        None => {
            text.push_str("[personal]\n");
            'p'
        }
        Some(p) => {
            let _ = writeln!(text, "[project {} · {}]", p.name, p.id);
            't'
        }
    };
    for entry in entries {
        let intro = if entry.about_owner() { " [about-me.md]" } else { "" };
        let _ = writeln!(text, "#{prefix}{}{intro} {}", entry.id, heading(entry));
    }
}
