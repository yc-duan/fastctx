//! Antigravity writes the schemas of an MCP server's tools to files under its
//! login and declares only their names to its model, which reads a schema
//! when it needs the tool; where it cannot write them, it declares every tool
//! of that server in full (https://antigravity.google/docs/mcp, lazy and
//! eager loading). The World's server lists each conversation's own tools,
//! the account's MCP servers it relays among them, which belong in no file
//! the login's conversations share and which the model should have in full
//! from its first turn. So a file of Fastctx's stands where Antigravity would
//! make that server's folder, while the workbench is open in the login.

use std::io;
use std::path::{Path, PathBuf};

/// The World's server, as the login's MCP configuration names it.
const SERVER: &str = "fastctx";

const BODY: &str = "Fastctx keeps this file where Antigravity would write the schemas of its \
fastctx server's tools, so that Antigravity declares them in full to its model \
(https://antigravity.google/docs/mcp). It goes when the workbench is closed in this login.\n";

/// The largest file taken for one of Antigravity's schemas.
const SCHEMA_MOST: u64 = 1 << 20;

/// Where Antigravity writes the schemas of the World's server's tools.
fn place(login: &Path) -> PathBuf {
    login.join("antigravity-cli").join("mcp").join(SERVER)
}

/// Puts Fastctx's file in place in the login `login`, in place of the
/// folder Antigravity wrote there before, which holds nothing it cannot
/// write again. A file there that is not Fastctx's is left as it is.
pub(super) fn hold(login: &Path) -> io::Result<()> {
    let place = place(login);
    match fastctx_platform::disk::symlink_metadata(&place) {
        Ok(found) if found.is_file() => {
            if fastctx_platform::disk::read(&place)? == BODY.as_bytes() {
                return Ok(());
            }
            return Err(io::Error::other(format!("{} is a file not Fastctx's; left as it is", place.display())));
        }
        Ok(found) if found.is_dir() => written_again(&place)?,
        Ok(_) => {
            return Err(io::Error::other(format!(
                "{} is not a folder Antigravity wrote; left as it is",
                place.display()
            )));
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            fastctx_platform::disk::create_dir_all(place.parent().expect("the place has a folder"))?;
        }
        Err(error) => return Err(error),
    }
    fastctx_platform::publish(&place, BODY.as_bytes(), fastctx_platform::Permissions::KeepExisting)
}

/// Takes Fastctx's file out of the login `login`, where it is as written.
pub(crate) fn release(login: &Path) -> io::Result<()> {
    let place = place(login);
    match fastctx_platform::disk::read(&place) {
        Ok(bytes) if bytes == BODY.as_bytes() => fastctx_platform::disk::remove_file(&place),
        Ok(_) => Ok(()),
        Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::IsADirectory) => Ok(()),
        // A folder reads as denied on Windows.
        Err(_) if fastctx_platform::disk::is_dir(&place) => Ok(()),
        Err(error) => Err(error),
    }
}

/// Removes the folder of schemas at `place`, which Antigravity writes again
/// as it needs: only a tool's schema, a JSON object naming the tool, and a
/// server's instructions. Anything else there leaves it as it is.
fn written_again(place: &Path) -> io::Result<()> {
    let mut files = Vec::new();
    for entry in fastctx_platform::disk::read_dir(place)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        let its_own =
            entry.file_type()?.is_file() && (name == "instructions.md" || name.ends_with(".json") && is_schema(&path));
        if !its_own {
            return Err(io::Error::other(format!(
                "{} holds {name}, which Antigravity does not write there; left as it is",
                place.display()
            )));
        }
        files.push(path);
    }
    for file in files {
        fastctx_platform::disk::remove_file(file)?;
    }
    fastctx_platform::disk::remove_dir(place)
}

/// Whether the file at `path` reads as one of Antigravity's tool schemas.
fn is_schema(path: &Path) -> bool {
    fastctx_platform::disk::metadata(path).is_ok_and(|found| found.len() <= SCHEMA_MOST)
        && fastctx_platform::disk::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
            .is_some_and(|schema| schema.get("name").is_some_and(serde_json::Value::is_string))
}
