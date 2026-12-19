//! An active login is owned by the node. Removing the MCP stanza alone
//! would leave the workbench enabled on the next connection.

use super::{Places, change_login, here, homes::Homes, say, shown};
use fastctx_install::apply::{self, Host, Standing};
use fastctx_types::layout::WorldDir;

pub(super) fn selected(places: &Places, homes: &Homes) -> anyhow::Result<()> {
    let others = homes.others()?;
    let primary = homes.places(places, false)?;
    let mut errors = Vec::new();
    let mut changed = false;
    let has_node = WorldDir::under(&places.root).machine_file().is_file();
    let mut online = None;
    let mut remove = |agent: &str, dir: &std::path::Path| -> anyhow::Result<()> {
        let machine = match &online {
            Some(machine) => machine,
            None => online.insert(here()?),
        };
        change_login(machine, agent, dir, false, false, false, None)?;
        println!("Removed Fastctx from {agent} in {}.", shown(dir));
        Ok(())
    };
    for (agent, home) in others {
        match remove(agent.name, &home) {
            Ok(()) => changed = true,
            Err(error) => errors.push(format!("removing {} from {}: {error}", agent.title, shown(&home))),
        }
    }
    for (places, mut hosts) in primary {
        for (agent, host, selected, dir) in [
            ("codex", Host::Codex, &mut hosts.codex, &places.codex_home),
            ("claude", Host::Claude, &mut hosts.claude, &places.claude_home),
        ] {
            if *selected && has_node && dir.is_dir() && matches!(apply::status_at(&places, host, dir), Ok(Standing::In))
            {
                *selected = false;
                match remove(agent, dir) {
                    Ok(()) => changed = true,
                    Err(error) => errors.push(format!("removing {agent} from {}: {error}", shown(dir))),
                }
            }
        }
        // A standalone installation, legacy record or missing directory
        // still needs the installer's recovery and ownership checks.
        if hosts.codex || hosts.claude {
            match apply::unapply(&places, hosts) {
                Ok(report) => {
                    changed |= !report.changed.is_empty()
                        || !report.commands.is_empty()
                        || !report.notices.is_empty()
                        || !report.leftovers.is_empty();
                    say(&report);
                }
                Err(error) => errors.push(error.to_string()),
            }
        }
    }
    if !errors.is_empty() {
        anyhow::bail!("{}", errors.join("\n"));
    }
    if changed {
        println!("Reopen the agent to load the restored settings.");
    } else {
        println!("Fastctx was not connected to the selected logins.");
    }
    Ok(())
}
