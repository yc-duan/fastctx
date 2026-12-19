//! The local four-tool contract for existing file-only installations.
//! These requests never pass through a shell or a remote machine.

mod inspect;
mod paths;
mod search;

use fastctx_types::layout::WorldDir;
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const TEXT_BYTES: usize = 192 * 1024;
pub(crate) const FILE_BYTES: u64 = 16 << 20;

#[derive(Clone, Deserialize)]
#[serde(untagged)]
enum Patterns {
    One(String),
    Many(Vec<String>),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Glob {
    path: Option<PathBuf>,
    pattern: Patterns,
    filter_mode: Option<String>,
    sort: Option<String>,
    output_mode: Option<String>,
    offset: Option<usize>,
    limit: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Grep {
    path: Option<PathBuf>,
    pattern: String,
    glob: Option<Patterns>,
    #[serde(rename = "type")]
    kind: Option<String>,
    output_mode: Option<String>,
    case_insensitive: Option<bool>,
    line_numbers: Option<bool>,
    only_matching: Option<bool>,
    before_context: Option<usize>,
    after_context: Option<usize>,
    context: Option<usize>,
    multiline: Option<bool>,
    head_limit: Option<usize>,
    offset: Option<usize>,
    encoding: Option<String>,
    fallback_encoding: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Replace {
    path: PathBuf,
    pub pattern: String,
    pub replacement: String,
    glob: Option<Patterns>,
    pub literal: Option<bool>,
    pub case_insensitive: Option<bool>,
    pub dot_all: Option<bool>,
    pub max_replacements: Option<usize>,
    pub dry_run: Option<bool>,
    pub encoding: Option<String>,
    pub fallback_encoding: Option<String>,
}

fn root(path: Option<&Path>) -> Result<PathBuf, String> {
    match path {
        Some(path) => {
            let path = fastctx_platform::local_path(path).map_err(|e| e.to_string())?;
            if !path.is_absolute() {
                return Err("use an absolute path".into());
            }
            Ok(path.to_path_buf())
        }
        None => std::env::current_dir().map_err(|e| e.to_string()),
    }
}

fn arguments<T: serde::de::DeserializeOwned>(value: Value) -> Result<T, String> {
    serde_json::from_value(value).map_err(|e| e.to_string())
}

pub fn dispatch(world: &WorldDir, name: &str, args: Value) -> Result<Vec<Value>, String> {
    let text = match name {
        "inspect_local_file" => return inspect::read(arguments(args)?),
        "glob" => paths::glob(arguments(args)?)?,
        "grep" => search::grep(arguments(args)?)?,
        "replace" => {
            let mut request: Replace = arguments(args)?;
            let at = root(Some(&request.path))?;
            if at.is_dir() && request.encoding.is_some() {
                return Err("use fallback_encoding for directory searches".into());
            }
            let files = paths::matching(&at, request.glob.take(), None, paths::Filter::Project)?;
            let writer = crate::write::Writer::new(world, "local").map_err(|e| e.to_string())?;
            writer.legacy_replace(request, &files, at.is_dir())?
        }
        _ => return Err("unsupported file request".into()),
    };
    Ok(vec![json!({"type":"text","text":text})])
}
