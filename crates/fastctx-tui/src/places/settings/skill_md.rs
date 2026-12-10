//! A skill's SKILL.md as text: written the way hosts write one, and its
//! front matter changed a field at a time with every other line of it kept
//! as it was written.

use fastctx_types::skill_files::File;

/// The file every skill has.
pub(super) const SKILL_FILE: &str = "SKILL.md";

fn quoted(text: &str) -> String {
    serde_json::Value::String(text.to_string()).to_string()
}

/// A SKILL.md as hosts write one: its name and when it applies in the
/// front matter, what to do after it.
pub(super) fn skill_text(name: &str, description: &str, instructions: &str) -> String {
    format!("---\nname: {}\ndescription: {}\n---\n\n{}\n", quoted(name), quoted(description), instructions.trim_end())
}

/// `text`, a SKILL.md, with the front matter's `fields` each set to the
/// value given, every other line of it kept as written; a front matter is
/// begun where it has none. A value written over several lines is replaced
/// whole.
pub(super) fn with_fields(text: &str, fields: &[(&str, &str)]) -> String {
    if fields.is_empty() {
        return text.to_string();
    }
    let bom = if text.starts_with('\u{feff}') { "\u{feff}" } else { "" };
    let body = &text[bom.len()..];
    let newline = if body.contains("\r\n") { "\r\n" } else { "\n" };
    let all: Vec<&str> = body.split_inclusive('\n').collect();
    // The line opening the front matter, its lines, the line closing it,
    // and what follows; all empty where it has none.
    let mut parts: (&str, Vec<String>, &str, &str) = ("", Vec::new(), "", body);
    if all.first().is_some_and(|first| first.trim_end() == "---")
        && let Some(close) = (1..all.len()).find(|at| matches!(all[*at].trim_end(), "---" | "..."))
    {
        let bare = |line: &&str| {
            line.strip_suffix('\n').map_or(*line, |cut| cut.strip_suffix('\r').unwrap_or(cut)).to_string()
        };
        let before: usize = all[..=close].iter().map(|line| line.len()).sum();
        parts = (all[0], all[1..close].iter().map(bare).collect(), all[close], &body[before..]);
    }
    let (open, mut lines, close, rest) = parts;
    let indented = |line: Option<&String>| line.is_some_and(|line| line.starts_with([' ', '\t']));
    for (key, value) in fields {
        let line = format!("{key}: {}", quoted(value));
        match lines.iter().position(|one| one.starts_with(&format!("{key}:"))) {
            // The name first, then when it applies, before the rest.
            None => {
                let at = match *key {
                    "name" => 0,
                    _ => lines.iter().position(|one| one.starts_with("name:")).map_or(0, |at| at + 1),
                };
                lines.insert(at, line);
            }
            Some(at) => {
                let mut end = at + 1;
                while end < lines.len()
                    && (indented(lines.get(end)) || (lines[end].is_empty() && indented(lines.get(end + 1))))
                {
                    end += 1;
                }
                lines.splice(at..end, [line]);
            }
        }
    }
    let said: String = lines.iter().map(|line| format!("{line}{newline}")).collect();
    if open.is_empty() {
        return format!("{bom}---{newline}{said}---{newline}{newline}{rest}");
    }
    let close = if close.ends_with('\n') { close.to_string() } else { format!("{close}{newline}") };
    format!("{bom}{open}{said}{close}{rest}")
}

/// A file's text; none where its bytes are not text.
pub(super) fn text_of(file: &File) -> Option<String> {
    let bytes = file.bytes().ok()??;
    if bytes.contains(&0) {
        return None;
    }
    String::from_utf8(bytes).ok()
}

/// How many bytes a file holds.
pub(super) fn size_of(file: &File) -> u64 {
    file.bytes().ok().flatten().map_or(0, |bytes| bytes.len() as u64)
}
