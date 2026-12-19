//! Keeping the World's tools in a login as this fastctx writes them
//! (`world-agent-logins.md`, 接入跟着版本走), by itself and without asking:
//! what the World put in is written as this version writes it, whoever
//! changed it since, the user, another program or the host itself; a
//! plugin taken out or turned off is put back, and its record brought to
//! this version; Codex's shared output limit is raised where it was set
//! lower. Before anything someone else changed is taken back, the files as
//! they were are kept aside. What cannot be done by itself is said.

use std::path::PathBuf;

use super::*;

/// What keeping one login up to date came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refresh {
    /// The World's tools are not in it.
    Out,
    /// They are as this fastctx writes them.
    Current,
    /// They were brought up to date: the files written, the plugin commands
    /// run, and where the files were kept as they were when something
    /// someone else changed was taken back.
    Refreshed { files: Vec<PathBuf>, commands: Vec<String>, kept: Option<PathBuf> },
    /// They could not be brought up to date by themselves: where, and why.
    Changed { location: String, reason: String },
}

/// Brings the World's tools in `host`'s selected home up to what this
/// fastctx writes.
pub fn refresh(places: &Places, host: Host) -> Result<Refresh, Error> {
    let home = match host {
        Host::Codex => &places.codex_home,
        Host::Claude => &places.claude_home,
    };
    // Keeping a login up to date never makes one: a login whose directory is
    // not there — the disk it was moved to not mounted (`fastctx
    // move-login`), or taken away — is said, and nothing is written in its
    // place.
    if !std::fs::metadata(home).is_ok_and(|found| found.is_dir()) {
        return Ok(Refresh::Changed {
            location: home.display().to_string(),
            reason: "the login's directory is not there (is the disk it is on mounted?); nothing is written".into(),
        });
    }
    match status_at(places, host, home)? {
        Standing::In => {}
        Standing::Old if host == Host::Codex => {
            if homes::legacy(places)?.is_none() {
                return Ok(Refresh::Current);
            }
            let report = apply_made(places, host.only(), Approval::Require, Edits::Keep, None, None, Purpose::Migrate)?;
            return Ok(Refresh::Refreshed { files: report.changed, commands: report.commands, kept: None });
        }
        _ => return Ok(Refresh::Out),
    }
    // What keeping everyone else's changes would leave says whether any is
    // taken back.
    let taken = match preview(places, host, true, Edits::Keep) {
        Ok(kept) => !kept.kept.is_empty() || kept.output_limit.is_some(),
        Err(Error::Edit(crate::Error::Conflict { .. })) => true,
        Err(error) => return Err(error),
    };
    let preview = match preview(places, host, true, Edits::TakeBack) {
        Ok(preview) => preview,
        Err(Error::Edit(crate::Error::Conflict { location, reason })) => {
            return Ok(Refresh::Changed { location, reason });
        }
        Err(error) => return Err(error),
    };
    if preview.files.is_empty() && preview.commands.is_empty() {
        return Ok(Refresh::Current);
    }
    let files: Vec<PathBuf> = preview.files.iter().map(|file| file.path.clone()).collect();
    let agent = match host {
        Host::Codex => "codex",
        Host::Claude => "claude",
    };
    let kept = if taken { Some(keep(places, agent, &files)?) } else { None };
    apply_reporting(places, host.only(), Approval::RaiseOutputLimit, Edits::TakeBack, None)?;
    Ok(Refresh::Refreshed { files, commands: preview.commands, kept })
}

/// Copies of `files` as they are now, in a folder of their own under
/// fastctx's directory named for the moment and the agent. Of Claude Code's
/// global state only Fastctx's entry is kept: the rest of it is the user's
/// account and history.
pub(super) fn keep(places: &Places, agent: &str, files: &[PathBuf]) -> Result<PathBuf, Error> {
    let folder =
        places.root.join("kept").join(format!("{}-{agent}", jiff::Timestamp::now().strftime("%Y-%m-%d-%H%M%S")));
    std::fs::create_dir_all(&folder).map_err(io("keeping the files taken back"))?;
    let state = if agent == "claude" { Some(state::print(places)?) } else { None };
    for file in files {
        if let Some((path, entry)) = &state
            && path == file
        {
            if let Some(entry) = entry {
                std::fs::write(folder.join("mcpServers.fastctx.json"), entry)
                    .map_err(io("keeping the files taken back"))?;
            }
            continue;
        }
        let Some(name) = file.file_name() else { continue };
        match std::fs::copy(file, folder.join(name)) {
            Ok(_) => {}
            // It was not there: kept as having been absent.
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let mut absent = name.to_os_string();
                absent.push(".absent");
                std::fs::write(folder.join(absent), b"").map_err(io("keeping the files taken back"))?;
            }
            Err(error) => return Err(io("keeping the files taken back")(error)),
        }
    }
    Ok(folder)
}

/// Preserve precisely the bytes used in the reviewed plan. Keep them out
/// of the integration's own created-file list so a later removal cannot
/// take its recovery copy away.
pub(super) fn keep_legacy(
    places: &Places,
    operation: &str,
    config: &Snapshot,
    guide: &Snapshot,
    receipt: &Snapshot,
) -> Result<PathBuf, Error> {
    let kept = places.root.join("kept");
    crate::disk::ensure_private_dir(&kept).map_err(io("creating the recovery directory"))?;
    let folder = kept.join(format!("0.x-codex-{operation}"));
    crate::disk::ensure_private_dir(&folder).map_err(io("creating the recovery directory"))?;
    let mut copies = Vec::new();
    for (name, file) in [("config.toml", config), ("AGENTS.md", guide), ("legacy-settings.toml", receipt)] {
        if let Some(bytes) = file.bytes() {
            let before = Snapshot::read(folder.join(name))?;
            if before.bytes().is_some() {
                return Err(Error::Io("the recovery destination is already in use".into()));
            }
            copies.push(FileChange::private(before, bytes.to_vec()));
        }
    }
    Transaction::new(copies).commit().map_err(|failure| Error::Files(failure.to_string()))?;
    Ok(folder)
}
