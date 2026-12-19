//! Local readers share the same job selection and bounded text preview.
//! Export always uses the original log rather than the displayed string.

use super::{Inventory, Job};
use anyhow::{Result, ensure};
use serde::Serialize;
use std::{
    io::{self, Write},
    path::PathBuf,
};

fn root() -> Result<PathBuf> {
    ensure!(
        std::env::var_os("FASTCTX_RESIDENT").is_none() && std::env::var_os("FASTCTX_CONVERSATION").is_none(),
        "open the local terminal or application to view pre-workbench jobs"
    );
    Ok(fastctx_platform::fastctx_root()?)
}

/// Opening settings does not load every command or output.
pub fn available() -> bool {
    let Ok(root) = root() else { return false };
    let jobs = root.join("jobs");
    if super::files::check_path(&jobs).is_ok()
        && let Ok(mut entries) = std::fs::read_dir(jobs)
        && entries.any(|entry| {
            let Ok(entry) = entry else { return false };
            let meta = entry.path().join("meta.json");
            super::jobs::name(&entry.path()).is_some() && super::files::check_path(&meta).is_ok() && meta.is_file()
        })
    {
        return true;
    }
    super::record::job_paths(&root, super::record::Jobs::First).is_ok_and(|paths| !paths.is_empty())
}

pub fn local_list() -> Result<Inventory> {
    super::list(&root()?)
}
/// Bound the per-row text retained for a browsing session. Export reads
/// the original files and rechecks their identity when selected.
pub fn local_brief() -> Result<Inventory> {
    super::collect(&root()?, true)
}

pub fn local_job(selector: &str) -> Result<Job> {
    super::find(&root()?, selector)
}

#[derive(Serialize)]
pub struct Preview {
    pub text: String,
    pub more: bool,
    pub partial: bool,
    pub lossy: bool,
}

#[derive(Default)]
struct Beginning {
    bytes: Vec<u8>,
    more: bool,
}

impl Write for Beginning {
    fn write(&mut self, part: &[u8]) -> io::Result<usize> {
        if part.is_empty() {
            return Ok(0);
        }
        let take = part.len().min(16 * 1024 - self.bytes.len());
        if take == 0 {
            self.more = true;
            return Err(io::Error::other("end of output preview"));
        }
        self.bytes.extend_from_slice(&part[..take]);
        Ok(take)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Job {
    pub fn preview(&self) -> Result<Preview> {
        let mut start = Beginning::default();
        let result = self.output(&mut start);
        let partial = if start.more {
            self.incomplete || !matches!(self.status, super::State::Exited { .. } | super::State::Killed)
        } else {
            result?
        };
        let mut bytes = &start.bytes[..];
        if let Err(error) = std::str::from_utf8(bytes)
            && error.error_len().is_none()
            && start.more
        {
            bytes = &bytes[..error.valid_up_to()];
        }
        let raw = String::from_utf8_lossy(bytes);
        let lossy = matches!(raw, std::borrow::Cow::Owned(_));
        let text =
            raw.chars().map(|ch| if ch.is_control() && !matches!(ch, '\t' | '\n' | '\r') { '�' } else { ch }).collect();
        Ok(Preview { text, more: start.more, partial, lossy })
    }
}
