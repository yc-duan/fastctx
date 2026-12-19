use super::{Glob, Patterns, TEXT_BYTES, root};
use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use std::path::{Path, PathBuf};

pub(super) enum Filter {
    Project,
    Ignore,
    All,
}

fn patterns(input: Option<Patterns>) -> Result<(GlobSet, GlobSet), String> {
    let sources = match input {
        Some(Patterns::One(value)) => vec![value],
        Some(Patterns::Many(values)) if values.is_empty() => return Err("provide at least one glob".into()),
        Some(Patterns::Many(values)) => values,
        None => Vec::new(),
    };
    let (mut include, mut exclude) = (GlobSetBuilder::new(), GlobSetBuilder::new());
    for raw in sources {
        let (set, pattern) = match raw.strip_prefix('!') {
            None => (&mut include, raw.as_str()),
            Some(exclusion) => (&mut exclude, exclusion),
        };
        if pattern.is_empty() {
            return Err("a glob must not be empty".into());
        }
        let pattern = if pattern.contains('/') { pattern.to_owned() } else { format!("**/{pattern}") };
        set.add(GlobBuilder::new(&pattern).literal_separator(true).build().map_err(|e| e.to_string())?);
    }
    Ok((include.build().map_err(|e| e.to_string())?, exclude.build().map_err(|e| e.to_string())?))
}

pub(super) fn matching(
    at: &Path,
    filters: Option<Patterns>,
    kind: Option<&str>,
    filter: Filter,
) -> Result<Vec<PathBuf>, String> {
    if at.is_file() {
        if filters.is_some() || kind.is_some() {
            return Err("file filters require a directory".into());
        }
        return Ok(vec![at.to_owned()]);
    }
    if !at.is_dir() {
        return Err(format!("{} is not a directory", at.display()));
    }
    let (include, exclude) = patterns(filters)?;
    let mut walk = ignore::WalkBuilder::new(at);
    walk.hidden(false).follow_links(false);
    match filter {
        Filter::Project => {
            walk.filter_entry(|e| e.file_name() != ".git");
        }
        Filter::Ignore => {
            walk.standard_filters(false).ignore(true);
        }
        Filter::All => {
            walk.standard_filters(false);
        }
    }
    if let Some(kind) = kind {
        let mut types = ignore::types::TypesBuilder::new();
        types.add_defaults().select(kind);
        walk.types(types.build().map_err(|e| e.to_string())?);
    }
    let mut found = Vec::new();
    let mut bytes = 0usize;
    for item in walk.build() {
        let file = item.map_err(|e| e.to_string())?;
        if !file.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        let relative = file.path().strip_prefix(at).map_err(|e| e.to_string())?;
        if (!include.is_empty() && !include.is_match(relative)) || exclude.is_match(relative) {
            continue;
        }
        bytes += file.path().as_os_str().len();
        if found.len() >= 100_000 || bytes > 32 << 20 {
            return Err("too many matches; narrow the directory or glob".into());
        }
        found.push(file.into_path());
    }
    found.sort_unstable();
    Ok(found)
}

pub(super) fn glob(args: Glob) -> Result<String, String> {
    let at = root(args.path.as_deref())?;
    if !at.is_dir() {
        return Err("glob needs a directory".into());
    }
    let filters = match args.filter_mode.as_deref().unwrap_or("ignore") {
        "project" | "ignore" => Filter::Ignore,
        "all" => Filter::All,
        _ => return Err("filter_mode must be ignore or all".into()),
    };
    let mut paths = matching(&at, Some(args.pattern), None, filters)?;
    match args.sort.as_deref().unwrap_or("path") {
        "path" => {}
        "modified" => paths.sort_by_cached_key(|p| std::cmp::Reverse(p.metadata().and_then(|m| m.modified()).ok())),
        _ => return Err("sort must be path or modified".into()),
    }
    let details = match args.output_mode.as_deref().unwrap_or("paths") {
        "paths" => false,
        "details" => true,
        _ => return Err("output_mode must be paths or details".into()),
    };
    let mut next = args.offset.unwrap_or(0);
    let limit = args.limit.unwrap_or(100).clamp(1, 1000);
    let mut result = String::new();
    for file in paths.iter().skip(next).take(limit) {
        let line = if details {
            let meta = file.metadata().map_err(|e| e.to_string())?;
            let modified =
                jiff::Timestamp::try_from(meta.modified().map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
            serde_json::json!({"path":file,"size":meta.len(),"modified":modified.to_string()}).to_string()
        } else {
            file.display().to_string()
        };
        if result.len() + line.len() > TEXT_BYTES {
            break;
        }
        result.push_str(&line);
        result.push('\n');
        next += 1;
    }
    if next < paths.len() {
        result.push_str(&format!("Partial; continue with offset {next}."));
    } else {
        result.push_str(&format!("Complete. {} files.", paths.len()));
    }
    Ok(result)
}
