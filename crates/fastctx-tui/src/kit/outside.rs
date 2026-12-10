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

/// Whether the user reaches this computer from another, over SSH: what is
/// opened here is not opened where they sit.
pub fn remote() -> bool {
    ["SSH_CONNECTION", "SSH_TTY", "SSH_CLIENT"].iter().any(|name| std::env::var_os(name).is_some())
}

/// Opens a web link with this computer's browser. Only a link to the web
/// is opened: nothing else is handed to the system to run.
pub fn open_link(link: &str) -> Result<(), String> {
    if !(link.starts_with("https://") || link.starts_with("http://")) {
        return Err(format!("not a web link: {link}"));
    }
    #[cfg(windows)]
    let mut command = {
        let mut command = std::process::Command::new("rundll32");
        command.args(["url.dll,FileProtocolHandler", link]);
        command
    };
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = std::process::Command::new("open");
        command.arg(link);
        command
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = {
        let mut command = std::process::Command::new("xdg-open");
        command.arg(link);
        command
    };
    command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|error| error.to_string())
}

/// Opens the file at `path` with this computer's program for its kind. The
/// caller sees to it that it is no program itself (`places::file::keep::runs`).
pub fn open_file(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    let mut command = {
        let mut command = std::process::Command::new("rundll32");
        command.arg("url.dll,FileProtocolHandler").arg(path);
        command
    };
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = std::process::Command::new("open");
        command.arg(path);
        command
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = {
        let mut command = std::process::Command::new("xdg-open");
        command.arg(path);
        command
    };
    command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|error| error.to_string())
}

#[cfg(windows)]
const DEFAULT: &str = "notepad";
#[cfg(not(windows))]
const DEFAULT: &str = "vi";
