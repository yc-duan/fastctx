//! Archived jobs stay local to the installation that retained them.
use anyhow::Result;
use fastctx_install::upgrade::history::{self, State};
use std::path::PathBuf;

#[derive(clap::Args)]
pub(super) struct Args {
    /// Read the retained output of this 0.x job.
    job: Option<String>,
    /// Save the retained bytes to a new file without overwriting an existing file.
    #[arg(long, requires="job",value_parser=crate::paths::parser())]
    output: Option<PathBuf>,
    /// Include the original working directories and full archive paths.
    #[arg(long, conflicts_with = "job")]
    json: bool,
}

pub(super) fn run(args: Args) -> Result<()> {
    if let Some(selector) = args.job {
        let job = history::local_job(&selector)?;
        let incomplete = match args.output {
            Some(path) => job.save(&std::path::absolute(path)?)?,
            None => job.output(&mut std::io::stdout().lock())?,
        };
        if incomplete {
            eprintln!("{}: only the output available so far could be recovered", job.id);
        }
        return Ok(());
    }
    let list = history::local_list()?;
    if args.json {
        println!("{}", serde_json::to_string_pretty(&list)?);
        return Ok(());
    }
    for problem in &list.problems {
        eprintln!("{problem}");
    }
    if list.jobs.is_empty() {
        println!("No 0.x jobs found here.");
    }
    for job in list.jobs {
        let state = match job.status {
            State::Running => "running".into(),
            State::Exited { code } => format!("exited {code}"),
            State::Interrupted => "interrupted".into(),
            State::Unknown => "unknown".into(),
            State::Killed => "stopped".into(),
        };
        println!(
            "{}  {}  {}{}  {}",
            job.selector,
            job.started_at,
            state,
            if job.incomplete { " (partial)" } else { "" },
            job.command.chars().take(150).map(|ch| if ch.is_control() { ' ' } else { ch }).collect::<String>()
        );
    }
    Ok(())
}
