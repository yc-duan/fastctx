//! The command line's help, grouped by what each command acts on: the same
//! for a person at a terminal and for a conversation's shell, since what one
//! does in the app the other does here.

use std::collections::BTreeSet;

use clap::Command;

const GROUPS: &[(&str, &[&str])] = &[
    (
        "Files and commands on any machine",
        &["view", "attachment", "edit", "write", "copy", "on", "w", "output", "stop", "wait", "nodes"],
    ),
    ("Conversations", &["talk", "conversation", "goal", "plan", "attach"]),
    (
        "Projects, notes, skills and the account's settings",
        &["project", "history", "memory", "skill", "profile", "mcp"],
    ),
    (
        "Agents and their logins",
        &["agent", "logins", "week", "pause", "unpause", "apply", "unapply", "move-login", "migrate-login"],
    ),
    (
        "Machines, networks and accounts",
        &[
            "machine", "rename", "group", "remove", "direct", "relay", "share", "assist", "disallow", "proxy",
            "accounts", "login", "logout", "token", "account", "hub", "dissolve",
        ],
    ),
    (
        "This computer",
        &["data", "update", "settings", "service", "renew", "server", "uninstall", "doctor", "ui", "node", "serve"],
    ),
];

const FILES: &str = "\
The account's skills, subagents and prompts are files in the World's folder on the account's own computer (~/.fastctx by default): skills/NAME/SKILL.md and the files beside it, agents/NAME.md, prompts/CLAUDE.md, prompts/AGENTS.md and prompts/subagents.md. Any program may change them; each change becomes their next version on every machine.";

/// Every command a person or a conversation may run, by group, with the
/// first line of what each does, then where the account's files are.
pub(crate) fn grouped(command: &Command) -> String {
    let shown: Vec<&Command> = command
        .get_subcommands()
        .filter(|subcommand| !subcommand.is_hide_set() && subcommand.get_name() != "help")
        .collect();
    let width = shown.iter().map(|subcommand| subcommand.get_name().len()).max().unwrap_or(0);
    let line = |subcommand: &Command| {
        let about = subcommand.get_about().map(ToString::to_string).unwrap_or_default();
        let first = about.lines().next().unwrap_or_default().to_string();
        format!("  {:width$}  {first}\n", subcommand.get_name())
    };
    let mut text = String::new();
    let mut listed = BTreeSet::new();
    for (heading, names) in GROUPS {
        let members: Vec<&Command> = names
            .iter()
            .filter_map(|name| shown.iter().copied().find(|subcommand| subcommand.get_name() == *name))
            .collect();
        if members.is_empty() {
            continue;
        }
        text.push_str(&format!("{heading}:\n"));
        for subcommand in members {
            text.push_str(&line(subcommand));
            listed.insert(subcommand.get_name().to_string());
        }
        text.push('\n');
    }
    let rest: Vec<&Command> = shown.into_iter().filter(|subcommand| !listed.contains(subcommand.get_name())).collect();
    if !rest.is_empty() {
        text.push_str("Other:\n");
        for subcommand in rest {
            text.push_str(&line(subcommand));
        }
        text.push('\n');
    }
    text.push_str(FILES);
    text
}
