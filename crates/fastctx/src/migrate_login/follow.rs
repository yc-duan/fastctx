//! Follow a scheduled operation, not an open transaction owned by this
//! terminal. Losing the CLI or its progress responses never repeats a move.
use super::{MachineName, coordinator::send};
use anyhow::{Result, bail, ensure};
use fastctx_types::login_migration::{Command, Progress, Stage};
use std::{
    thread,
    time::{Duration, Instant},
};

fn done(stage: Stage) -> bool {
    matches!(stage, Stage::Finished | Stage::Failed | Stage::Declined)
}

pub(super) fn both(mut source: Progress, mut target: Progress, seconds: u64) -> Result<()> {
    ensure!(
        source.operation == target.operation
            && source.registration == target.registration
            && source.source == source.machine
            && source.destination == target.machine,
        "the endpoints reported different transfers"
    );
    let deadline = Instant::now() + Duration::from_secs(seconds);
    if seconds != 0 {
        target = wait(&target.machine, &source.operation, Some(&target.registration), deadline)?;
        if matches!(target.stage, Stage::Finished | Stage::Declined) {
            source = wait(&source.machine, &target.operation, Some(&source.registration), deadline)?;
        }
    }
    let ok = source.stage == Stage::Finished
        && target.stage == Stage::Finished
        && target.received_home.is_some()
        && source.total == Some(source.bytes)
        && target.total == Some(target.bytes)
        && source.bytes == target.bytes
        && source.files == target.files
        && source.rooms == target.rooms
        && source.archived == target.archived
        && source.guests == target.guests
        && source.grants == target.grants;
    let id = source.operation.clone();
    println!("{}", serde_json::to_string_pretty(&[source, target])?);
    if seconds != 0 && !ok {
        bail!("login transfer {id} did not finish; inspect the recorded decision before retrying");
    }
    Ok(())
}

pub(super) fn one(machine: &MachineName, operation: &str, seconds: u64) -> Result<()> {
    let report = wait(machine, operation, None, Instant::now() + Duration::from_secs(seconds))?;
    let ok = report.stage == Stage::Finished;
    println!("{}", serde_json::to_string_pretty(&report)?);
    ensure!(ok, "the transfer ended without acceptance on {machine}");
    Ok(())
}

fn wait(machine: &MachineName, operation: &str, registration: Option<&str>, deadline: Instant) -> Result<Progress> {
    let mut stage = None;
    let mut last = None;
    let mut pace = 1;
    let mut reason = None;
    loop {
        if Instant::now() >= deadline {
            let detail = reason.as_deref().unwrap_or("no final receipt was observed");
            bail!(
                "stopped waiting for {operation}: {detail}. The transfer was not cancelled. Check with fastctx migrate-login progress {machine} {operation}"
            );
        }
        match send(machine, Command::Progress { operation: operation.to_string() }) {
            Ok(status) => {
                ensure!(
                    status.operation == operation
                        && status.machine == *machine
                        && registration.is_none_or(|bound| bound == status.registration),
                    "this is a different login transfer"
                );
                if stage != Some(status.stage)
                    || last.is_none_or(|time: Instant| time.elapsed() >= Duration::from_secs(20))
                {
                    eprintln!("{machine}: {:?}, {} bytes in {} files", status.stage, status.bytes, status.files);
                    last = Some(Instant::now());
                }
                if done(status.stage) {
                    return Ok(status);
                }
                stage = Some(status.stage);
                pace = 2;
                reason = status.detail;
            }
            Err(error) => {
                // Both endpoints cross an offline journal boundary. Only
                // an explicit recorded result is a terminal decision.
                reason = Some(error.to_string());
                pace = (pace + 1).min(8);
            }
        }
        thread::sleep(Duration::from_secs(pace).min(deadline.saturating_duration_since(Instant::now())));
    }
}
