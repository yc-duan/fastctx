//! A terminal opened after installation finds the placed fastctx. Windows
//! places the stable directory ahead of verified 0.x launchers. Linux uses
//! ~/.local/bin, which Ubuntu's login profile adds without editing the profile.
//! macOS links it there too, and its login shell, zsh, is told of that folder
//! by two marked lines in ~/.zprofile, which uninstalling takes out again.

use std::path::Path;

/// Repair an already mixed installation without claiming an unrelated
/// terminal command or a developer's environment.
pub fn recover(root: &Path) -> Result<Added, String> {
    let installed = crate::executable::installed_path(root);
    if !fastctx_platform::RELEASED
        || !installed.is_file()
        || !crate::upgrade::is_legacy_root(root).map_err(|e| e.to_string())?
    {
        return Ok(Added::Already);
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    let entries: &[&str] = if cfg!(windows) {
        &["fastctx.exe", "fastctx.cmd", "fastctx.ps1", "fastctx", "fastctx.bat"]
    } else {
        &["fastctx"]
    };
    let old = std::env::split_paths(&path)
        .filter(|entry| entry.is_absolute())
        .find_map(|dir| entries.iter().map(|s| dir.join(s)).find(|entry| entry.is_file()))
        .is_some_and(|path| crate::path_command::old_entry(&path));
    if !old || crate::path_command::old_entry(&installed) {
        return Ok(Added::Already);
    }
    add(installed.parent().ok_or("installed command has no directory")?)
}

/// What putting a directory on the PATH came to.
#[derive(Debug, PartialEq, Eq)]
pub enum Added {
    /// An entry already names it.
    Already,
    Added,
}

/// Puts `dir` on this user's PATH.
#[cfg(windows)]
pub fn add(dir: &Path) -> Result<Added, String> {
    let key =
        windows_registry::CURRENT_USER.create("Environment").map_err(|error| format!("HKCU\\Environment: {error}"))?;
    let added = add_to(&key, dir)?;
    if added == Added::Added {
        announce();
    }
    Ok(added)
}

#[cfg(unix)]
pub fn add(dir: &Path) -> Result<Added, String> {
    use std::os::unix::fs::symlink;
    let home = fastctx_platform::user_home().map_err(|error| error.to_string())?;
    let bin = home.join(".local/bin");
    std::fs::create_dir_all(&bin).map_err(|error| error.to_string())?;
    let link = bin.join("fastctx");
    let target = dir.join("fastctx");
    #[cfg(target_os = "macos")]
    on_login_path(&home)?;
    if crate::path_command::old_entry(&link) {
        return replace_legacy(&link, &target);
    }
    match symlink(&target, &link) {
        Ok(()) => Ok(Added::Added),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            if std::fs::read_link(&link).ok().as_ref() == Some(&target) {
                Ok(Added::Already)
            } else {
                Err(format!("{} already names another program", link.display()))
            }
        }
        Err(error) => Err(error.to_string()),
    }
}

/// Puts ~/.local/bin on zsh's login PATH, unless ~/.zprofile names it.
#[cfg(target_os = "macos")]
fn on_login_path(home: &Path) -> Result<(), String> {
    let profile = home.join(".zprofile");
    let text = match std::fs::read_to_string(&profile) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(format!("reading {}: {error}", profile.display())),
    };
    if text.contains(".local/bin") {
        return Ok(());
    }
    let separator = if text.is_empty() || text.ends_with('\n') { "" } else { "\n" };
    let lines = crate::uninstall::ZPROFILE_LINES;
    std::fs::write(&profile, format!("{text}{separator}{lines}"))
        .map_err(|error| format!("writing {}: {error}", profile.display()))
}

/// Keep the registry value's type and the relative order of all other
/// entries. Never replace a package manager's shims.
#[cfg(windows)]
pub fn add_to(key: &windows_registry::Key, dir: &Path) -> Result<Added, String> {
    use windows_registry::Type;
    let dir = dir.to_str().ok_or_else(|| format!("{} is not Unicode", dir.display()))?;
    let (kind, old) = match key.get_type("Path") {
        Ok(kind @ (Type::String | Type::ExpandString)) => {
            (kind, key.get_string("Path").map_err(|error| format!("reading Path: {error}"))?)
        }
        Ok(other) => return Err(format!("Path holds a {other:?}, not a string; it is left as it is")),
        Err(error) if error.code().0 == 0x80070002u32 as i32 => (Type::ExpandString, String::new()),
        Err(error) => return Err(format!("reading Path: {error}")),
    };
    let Some(new) = updated_path(&old, dir) else { return Ok(Added::Already) };
    if key.get_string("Path").unwrap_or_default() != old {
        return Err("Path changed during installation. Retry to keep the new entries.".into());
    }
    match kind {
        Type::String => key.set_string("Path", &new),
        _ => key.set_expand_string("Path", &new),
    }
    .map_err(|error| format!("writing Path: {error}"))?;
    Ok(Added::Added)
}

/// A directory as Windows compares them: case and the kind of slash do not
/// matter, nor a trailing one.
#[cfg(windows)]
fn normal(path: &str) -> String {
    path.replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

/// Prefer the installed program when a 0.x archive or npm launcher
/// shadows it. An unrecognized entry is never moved out of the way.
#[cfg(windows)]
fn updated_path(old: &str, dir: &str) -> Option<String> {
    use crate::uninstall::path::expand;
    let wanted = normal(dir);
    let mut entries: Vec<_> = old.split(';').collect();
    let mut found = None;
    let mut prior = None;
    for (i, entry) in entries.iter().enumerate() {
        let expanded = expand(entry.trim().trim_matches('"'));
        if normal(&expanded) == wanted {
            found = Some(i);
            break;
        }
        let location = Path::new(&expanded);
        if !location.is_absolute() || prior.is_some() {
            continue;
        }
        // Only a known command in this user's PATH justifies moving a
        // previously installed bin directory ahead of another directory.
        if ["fastctx.exe", "fastctx.cmd", "fastctx", "fastctx.ps1", "fastctx.bat"]
            .iter()
            .any(|name| crate::path_command::old_entry(&location.join(name)))
        {
            prior = Some(i);
        }
    }
    match (prior, found) {
        (None, Some(_)) => None,
        (None, None) => {
            Some(if old.is_empty() || old.ends_with(';') { format!("{old}{dir}") } else { format!("{old};{dir}") })
        }
        (Some(i), at) => {
            let entry = at.map_or(dir, |at| entries.remove(at));
            entries.insert(i, entry);
            Some(entries.join(";"))
        }
    }
}

#[cfg(windows)]
fn announce() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
    };
    let name: Vec<u16> = "Environment".encode_utf16().chain([0]).collect();
    // SAFETY: the UTF-16 string remains live through the synchronous broadcast.
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            0,
            name.as_ptr() as isize,
            SMTO_ABORTIFHUNG,
            5000,
            std::ptr::null_mut(),
        );
    }
}

#[cfg(unix)]
fn replace_legacy(link: &Path, target: &Path) -> Result<Added, String> {
    use std::os::unix::fs::{MetadataExt, symlink};
    let old = std::fs::symlink_metadata(link).map_err(|e| e.to_string())?;
    // Preserve the old file or symlink under a separate name. A rename
    // across filesystems, or a preexisting backup, must not overwrite it.
    let backup = link.with_file_name("fastctx.before-1.0");
    if let Err(e) = std::fs::hard_link(link, &backup) {
        let same = std::fs::symlink_metadata(&backup).is_ok_and(|m| m.ino() == old.ino() && m.dev() == old.dev());
        if !same {
            return Err(format!("cannot keep the former command at {}: {e}", backup.display()));
        }
    }
    let temp = link.with_file_name(format!(".fastctx-link-{}", std::process::id()));
    symlink(target, &temp).map_err(|e| e.to_string())?;
    let publish = || {
        let now = std::fs::symlink_metadata(link)?;
        if now.ino() != old.ino() || now.dev() != old.dev() || !crate::path_command::old_entry(link) {
            return Err(std::io::Error::other("the terminal command changed; retry installation"));
        }
        std::fs::rename(&temp, link)
    };
    if let Err(e) = publish() {
        let _ = std::fs::remove_file(temp);
        return Err(e.to_string());
    }
    Ok(Added::Added)
}
