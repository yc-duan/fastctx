//! Match the exact workbench used in the listing; two hosts may have
//! been explicitly configured to use the same directory.
use anyhow::{Result, bail};
use fastctx_types::{
    MachineName,
    memories::{Choice, Runner},
};
use std::path::PathBuf;

#[derive(clap::Args)]
pub(crate) struct Login {
    /// Computer providing the login. It receives the task material.
    machine: MachineName,
    #[arg(long)]
    home: PathBuf,
    /// Disambiguate overlapping home directories.
    #[arg(long,value_parser=["codex","antigravity"])]
    host: Option<String>,
    #[arg(long)]
    model: Option<String>,
    #[arg(long)]
    effort: Option<String>,
}

impl Login {
    pub(crate) fn select(self, choices: Vec<Choice>) -> Result<Runner> {
        let mut matches = choices.into_iter().filter(|c| {
            c.runner.machine == self.machine
                && c.runner.dir == self.home
                && self.host.as_deref().is_none_or(|host| c.runner.host.name() == host)
        });
        let Some(choice) = matches.next() else { bail!("choose an online workbench login from the login list") };
        if matches.next().is_some() {
            bail!("choose a workbench with --host codex or --host antigravity");
        }
        let runner = choice.select(self.model, self.effort).map_err(anyhow::Error::msg)?;
        if let Some(via) = &runner.via {
            eprintln!("Task material will be processed by the selected login on {}.", runner.machine);
            match &via.keeper {
                Some(k) => eprintln!("Keep {} online to coordinate the task.", k.machine),
                None => eprintln!("Connect a private computer signed in to this account to coordinate the task."),
            }
        }
        Ok(runner)
    }
}
