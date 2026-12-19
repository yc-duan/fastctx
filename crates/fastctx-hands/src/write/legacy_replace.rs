//! Retain the old replacement count guard across an entire request. Compute
//! matches without the writer lock. Recheck the selected inputs under it
//! before publishing each file through the same path as edit.

use super::Writer;
use super::storage::{PublishedEncoding, Target};
use crate::encoding::file::{Replacement, Source};
use crate::legacy_files::Replace;
use std::path::PathBuf;

const LIMIT: usize = 64 << 20;

struct Prepared {
    target: Target,
    hash: String,
    after: Vec<u8>,
    label: Option<&'static str>,
    selection: Option<String>,
}

impl Writer {
    pub(crate) fn legacy_replace(&self, args: Replace, files: &[PathBuf], directory: bool) -> Result<String, String> {
        if args.pattern.is_empty() {
            return Err("provide a non-empty pattern".into());
        }
        if !directory && args.fallback_encoding.is_some() {
            return Err("fallback_encoding needs a directory".into());
        }
        let pattern = if args.literal.unwrap_or(false) { regex::escape(&args.pattern) } else { args.pattern.clone() };
        let regex = regex::RegexBuilder::new(&pattern)
            .case_insensitive(args.case_insensitive.unwrap_or(false))
            .dot_matches_new_line(args.dot_all.unwrap_or(false))
            .size_limit(4 << 20)
            .build()
            .map_err(|e| e.to_string())?;
        let mut pending = Vec::new();
        let mut count = 0usize;
        let mut kept_bytes = 0usize;
        let mut skipped = 0usize;
        for file in files {
            let target = Target::new(file, self)?;
            if target.resolved.starts_with(&self.world) || target.requested.starts_with(&self.world) {
                if directory {
                    skipped += 1;
                    continue;
                }
                return Err("a file-only tool cannot modify Fastctx's records".into());
            }
            if std::fs::metadata(&target.resolved).map_err(|e| e.to_string())?.len() > crate::legacy_files::FILE_BYTES {
                return Err(format!("{} exceeds the 16 MiB replacement limit; narrow the selection", file.display()));
            }
            let before = target.required()?;
            let mut selection = args.encoding.as_deref();
            let mut doc = Source::decode(before.bytes, selection)?;
            if doc.issue().is_some()
                && let Some(label) = args.fallback_encoding.as_deref()
            {
                selection = Some(label);
                doc = Source::decode(doc.raw, selection)?;
            }
            if doc.issue().is_some() || doc.text.contains('\0') {
                if directory {
                    skipped += 1;
                    continue;
                }
                return Err(format!("{} is binary or undecodable", file.display()));
            }
            let hash = crate::files::content_hash(&doc.raw);
            let mut edits = Vec::new();
            let mut expanded = 0usize;
            for caps in regex.captures_iter(&doc.text) {
                let m = caps.get(0).expect("full regex match");
                if m.is_empty() && args.max_replacements.is_none() {
                    return Err("zero-width matches require max_replacements; nothing was written".into());
                }
                count += 1;
                if args.max_replacements.is_some_and(|max| count > max) {
                    return Err("more than max_replacements matches; nothing was written".into());
                }
                if count > 100_000 {
                    return Err("over 100000 matches; narrow the selection".into());
                }
                let mut content = String::new();
                caps.expand(&args.replacement, &mut content);
                expanded += content.len();
                if expanded > LIMIT {
                    return Err("replacement too large; nothing was written".into());
                }
                edits.push(Replacement { text: m.range(), context: m.range(), content });
            }
            if edits.is_empty() {
                continue;
            }
            doc.replace(&edits)?;
            kept_bytes += doc.raw.len();
            if kept_bytes > LIMIT {
                return Err("replace fewer files at once; nothing was written".into());
            }
            let label = doc.label();
            pending.push(Prepared { target, hash, after: doc.raw, label, selection: selection.map(str::to_string) });
        }
        let noun = |n| if n == 1 { "file" } else { "files" };
        let mut summary = format!(
            "{count} {} in {} {}",
            if count == 1 { "match" } else { "matches" },
            pending.len(),
            noun(pending.len())
        );
        if skipped != 0 {
            summary.push_str(&format!(" ({skipped} binary, undecodable or protected files skipped)"));
        }
        if args.dry_run.unwrap_or(false) {
            return Ok(format!("Preview: {summary}. Nothing written."));
        }
        let mut done = 0;
        for item in pending {
            let result = (|| {
                let _lock = self.lock().map_err(|e| e.to_string())?;
                let before = item.target.required()?;
                if crate::files::content_hash(&before.bytes) != item.hash {
                    return Err(format!("{} changed during replacement", item.target.requested.display()));
                }
                if before.bytes != item.after {
                    let selection = item.selection.as_deref();
                    item.target.publish(
                        Some(&before),
                        &item.after,
                        PublishedEncoding { before_selection: selection, label: item.label, selection },
                        self,
                        &mut Vec::new(),
                    )?;
                    done += 1;
                }
                Ok(())
            })();
            result.map_err(|e: String| format!("{done} files changed before this error: {e}"))?;
        }
        Ok(format!("{summary}. {done} {} changed.", noun(done)))
    }
}
