//! A foreground agent gets a stable inventory and chooses what to open.
//! The byte budget applies to the rendered directory, never the articles.

use super::{Book, Entry, Project};
use jiff::Timestamp;
use std::{collections::BTreeMap, fmt::Write};

pub const NORMAL: usize = 16 * 1024;
pub const SHORT: usize = 8 * 1024;

#[derive(Copy, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Style {
    #[default]
    Described,
    Titles,
    Sections,
}

pub struct Directory {
    pub style: Style,
    pub text: String,
}

pub fn label(s: &str, chars: usize) -> String {
    let mut raw = s.split_whitespace().flat_map(|w| std::iter::once(' ').chain(w.chars())).skip(1);
    let mut value: String = raw.by_ref().take(chars).collect();
    if raw.next().is_some() {
        value.push('…');
    }
    value
}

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

pub struct Subject {
    pub id: String,
    pub title: String,
    pub description: String,
    pub terms: Vec<String>,
    pub section: String,
}

impl Subject {
    fn line(&self, style: Style) -> String {
        let mut row = self.id.clone();
        if !self.title.is_empty() {
            let _ = write!(row, " {}", self.title);
        }
        if style == Style::Described {
            if !self.description.is_empty() {
                let _ = write!(row, " — {}", self.description);
            }
            if !self.terms.is_empty() {
                let _ = write!(row, " · {}", self.terms.join(", "));
            }
        }
        row.push('\n');
        row
    }
}

pub struct Scope {
    pub name: String,
    pub subjects: Vec<Subject>,
}

impl Scope {
    // A reused short name must invalidate a previous directory basis.
    // Keep the project identity in the header, once per inventory.
    pub fn project_name(project: &Project) -> String {
        format!("project {} · {}", label(project.name.as_str(), 72), project.id)
    }

    pub fn book(book: &Book, now: Timestamp) -> Self {
        let (prefix, name) = match book.project.as_ref() {
            Some(project) => ("t", Self::project_name(project)),
            None => ("p", "personal".to_owned()),
        };
        let mut current = book.entries.iter().filter(|e| e.current(now)).collect::<Vec<_>>();
        current.sort_unstable_by_key(|e| e.id);
        let subjects = current
            .into_iter()
            .map(|e| Subject {
                id: format!("#{prefix}{}", e.id),
                title: label(&e.title, 72),
                description: label(&e.description, 36),
                terms: e.terms.iter().take(3).map(|t| label(t, 28)).collect(),
                section: section(e),
            })
            .collect();
        Self { name, subjects }
    }

    fn lines(&self, style: Style, room: usize) -> Option<String> {
        let mut text = format!("[{}]\n", self.name);
        for subject in &self.subjects {
            text.push_str(&subject.line(style));
            if text.len() > room {
                return None;
            }
        }
        Some(text)
    }

    fn sections(&self, room: usize) -> String {
        let mut groups = BTreeMap::new();
        for topic in &self.subjects {
            *groups.entry(&topic.section).or_insert(0usize) += 1;
        }
        let mut text = format!("[{} · {} topics]\n", self.name, self.subjects.len());
        let more = "… browse the remaining titles on demand.\n";
        for (group, count) in groups {
            let row = format!("@{group} ({count})\n");
            if text.len() + row.len() + more.len() > room {
                text.push_str(more);
                break;
            }
            text.push_str(&row);
        }
        if text.len() > room { String::new() } else { text }
    }
}

/// Try the most informative complete representation first. Always include
/// every nonempty scope. A shorter directory returns to the fuller style
/// only with a fifth of the budget left, so small edits do not oscillate.
pub fn render(scopes: &[Scope], budget: usize, previous: Style) -> Directory {
    let active = scopes.iter().filter(|s| !s.subjects.is_empty()).collect::<Vec<_>>();
    if active.is_empty() {
        return Directory { style: Style::Described, text: String::new() };
    }
    for style in [Style::Described, Style::Titles] {
        let allowance = if previous > style { budget.saturating_mul(4) / 5 } else { budget };
        let mut text = String::new();
        if active.iter().all(|s| {
            s.lines(style, allowance.saturating_sub(text.len())).is_some_and(|lines| {
                text.push_str(&lines);
                true
            })
        }) {
            return Directory { style, text };
        }
    }
    let share = budget / active.len();
    let mut parts = active.iter().map(|s| s.sections(share)).collect::<Vec<_>>();
    let mut free = budget - parts.iter().map(String::len).sum::<usize>();
    for (p, scope) in parts.iter_mut().zip(active) {
        let room = free + p.len();
        *p = scope.sections(room);
        free = room - p.len();
    }
    Directory { style: Style::Sections, text: parts.concat() }
}
