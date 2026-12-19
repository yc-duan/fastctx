use super::{FILE_BYTES, Grep, TEXT_BYTES, paths, root};
use crate::encoding::file::Source;
use std::io::Read;
use std::path::Path;

/// Bound both the number of results and the serialized size of a page.
/// Offset counts the rows emitted in the selected output mode.
struct Page {
    skip: usize,
    left: usize,
    next: usize,
    text: String,
}

impl Page {
    fn push(&mut self, row: String) -> bool {
        if self.skip != 0 {
            self.skip -= 1;
            return true;
        }
        let row = crate::answer::prefix(&row, 8192);
        if self.left == 0 || self.text.len() + row.len() + 1 > TEXT_BYTES {
            return false;
        }
        self.text.push_str(row);
        self.text.push('\n');
        self.left -= 1;
        self.next += 1;
        true
    }
}

fn document(path: &Path, args: &Grep) -> Result<Source, String> {
    let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    if !f.metadata().is_ok_and(|m| m.is_file() && m.len() <= FILE_BYTES) {
        return Err("not a searchable regular file or larger than 16 MiB".into());
    }
    let mut raw = Vec::new();
    f.take(FILE_BYTES + 1).read_to_end(&mut raw).map_err(|e| e.to_string())?;
    if raw.len() as u64 > FILE_BYTES {
        return Err("file grew during search".into());
    }
    let source = Source::decode(raw, args.encoding.as_deref())?;
    let source = match (source.issue(), args.fallback_encoding.as_deref()) {
        (Some(_), Some(label)) => Source::decode(source.raw, Some(label))?,
        _ => source,
    };
    if source.issue().is_some() || source.text.contains('\0') {
        return Err("binary or undecodable".into());
    }
    Ok(source)
}

fn lines(path: &Path, text: &str, regex: &regex::Regex, args: &Grep, page: &mut Page) -> bool {
    let before = args.before_context.or(args.context).unwrap_or(0);
    let after = args.after_context.or(args.context).unwrap_or(0);
    let numbered = args.line_numbers.unwrap_or(true);
    let only = args.only_matching.unwrap_or(false);
    let show = |number: usize, line: &str| {
        if numbered {
            format!("{}:{number}:{}", path.display(), crate::answer::prefix(line, 4096))
        } else {
            format!("{}:{}", path.display(), crate::answer::prefix(line, 4096))
        }
    };
    let mut previous = std::collections::VecDeque::new();
    let mut through = 0;
    for (i, line) in text.lines().enumerate() {
        let n = i + 1;
        if regex.is_match(line) {
            for (index, prior) in previous.drain(..) {
                if !page.push(show(index, prior)) {
                    return false;
                }
            }
            if only {
                for m in regex.find_iter(line) {
                    if !page.push(show(n, m.as_str())) {
                        return false;
                    }
                }
            } else if !page.push(show(n, line)) {
                return false;
            }
            through = n.saturating_add(after);
        } else if n <= through {
            if !page.push(show(n, line)) {
                return false;
            }
        } else if before != 0 {
            if previous.len() == before.min(1000) {
                previous.pop_front();
            }
            previous.push_back((n, line));
        }
    }
    true
}

pub(super) fn grep(args: Grep) -> Result<String, String> {
    let at = root(args.path.as_deref())?;
    let single = at.is_file();
    if (single && args.fallback_encoding.is_some()) || (!single && args.encoding.is_some()) {
        return Err("use encoding for one file or fallback_encoding for a directory".into());
    }
    let mode = args.output_mode.as_deref().unwrap_or("files_with_matches");
    if !matches!(mode, "summary" | "files_with_matches" | "content" | "count") {
        return Err("unknown output_mode".into());
    }
    let regex = regex::RegexBuilder::new(&args.pattern)
        .case_insensitive(args.case_insensitive.unwrap_or(false))
        .multi_line(true)
        .crlf(true)
        .size_limit(4 << 20)
        .build()
        .map_err(|e| e.to_string())?;
    let files = paths::matching(&at, args.glob.clone(), args.kind.as_deref(), paths::Filter::Project)?;
    let offset = args.offset.unwrap_or(0);
    let mut page =
        Page { skip: offset, left: args.head_limit.unwrap_or(250).clamp(1, 10000), next: offset, text: String::new() };
    let mut count = 0;
    let mut matched = 0;
    let mut skipped = 0;
    let mut more = false;
    for file in files {
        let contents = match document(&file, &args) {
            Ok(v) => v,
            Err(e) if single => return Err(e),
            Err(_) => {
                skipped += 1;
                continue;
            }
        };
        let text = &contents.text;
        let multiline = args.multiline.unwrap_or(false);
        if mode == "content" && !multiline {
            if !lines(&file, text, &regex, &args, &mut page) {
                more = true;
                break;
            }
            continue;
        }
        let found = if multiline {
            regex.find_iter(text).count()
        } else {
            text.lines().map(|s| regex.find_iter(s).count()).sum::<usize>()
        };
        if found == 0 {
            continue;
        }
        count += found;
        matched += 1;
        let complete = match mode {
            "summary" => true,
            "count" => page.push(format!("{}:{found}", file.display())),
            "content" => {
                let mut line = 1;
                let mut start = 0;
                regex.find_iter(text).all(|m| {
                    line += text[start..m.start()].bytes().filter(|&c| c == b'\n').count();
                    start = m.start();
                    page.push(format!("{}:{line}:{}", file.display(), crate::answer::prefix(m.as_str(), 4096)))
                })
            }
            _ => page.push(file.display().to_string()),
        };
        if !complete {
            more = true;
            break;
        }
    }
    if mode == "summary" {
        page.text = format!("{count} matches in {matched} files.\n");
    }
    if skipped != 0 {
        page.text.push_str(&format!("Skipped {skipped} unreadable, binary or oversized files.\n"));
    }
    if more {
        page.text.push_str(&format!("Partial; continue with offset {}.", page.next));
    } else {
        page.text.push_str("Complete.");
    }
    Ok(page.text)
}
