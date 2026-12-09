//! A text handed to the user's own editor: written to a file of its own,
//! the terminal given to the editor named by `VISUAL` or `EDITOR` until it
//! exits, and the file read back.

use std::path::{Path, PathBuf};

use fastctx_types::calls::HostCommand;

/// The file a text is edited in, and the command that edits it. `name`
/// ends the file's name, so the editor knows what kind of text it is.
pub fn begin(text: &str, name: &str) -> std::io::Result<(PathBuf, HostCommand)> {
    let name: String =
        name.chars().map(|c| if c.is_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '-' }).collect();
    let file = std::env::temp_dir().join(format!("fastctx-{}-{name}", std::process::id()));
    std::fs::write(&file, text)?;
    let asked =
        std::env::var("VISUAL").ok().or_else(|| std::env::var("EDITOR").ok()).filter(|asked| !asked.trim().is_empty());
    // The command may carry its own arguments, as `code --wait` does.
    let mut words = asked.as_deref().unwrap_or(DEFAULT).split_whitespace().map(str::to_string);
    let program = PathBuf::from(words.next().unwrap_or_else(|| DEFAULT.to_string()));
    let mut args: Vec<String> = words.collect();
    args.push(file.display().to_string());
    Ok((file, HostCommand { hold: None, program, args, env: Vec::new() }))
}

/// What the editor left in the file, which is then removed.
pub fn end(file: &Path) -> std::io::Result<String> {
    let text = std::fs::read_to_string(file);
    let _ = std::fs::remove_file(file);
    text
}

#[cfg(windows)]
const DEFAULT: &str = "notepad";
#[cfg(not(windows))]
const DEFAULT: &str = "vi";
