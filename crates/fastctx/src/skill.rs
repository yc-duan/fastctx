//! Reads a skill on the conversation's working computer, lists and finds the
//! account's skills, and keeps their versions: what each version was, one
//! made the newest again, a skill taken down or deleted for good, renamed.
//! Lists the sources of skills found where hosts keep their own, and uses
//! one, a folder named, or no longer; turns one skill of a source off or on.
//! The words of these are kept: a skill named as one is read with `show`.
use clap::Args;
use fastctx_types::skill_files::{Reply as Files, Request};
use fastctx_types::{Call, Reply};

#[derive(Args)]
pub(crate) struct SkillArgs {
    /// A skill's name, to read it; or `show NAME`, `log NAME`, `restore NAME`,
    /// `delete NAME`, `rename NAME NEW`, `sources`, `use SOURCE`,
    /// `drop SOURCE`, `off NAME`, `on NAME`.
    words: Vec<String>,
    /// Every skill, with what it is for.
    #[arg(long)]
    list: bool,
    /// The skills a word is found in, in their names or what they are for.
    #[arg(long, value_name = "WORD")]
    find: Option<String>,
    /// With `restore`: the version made the newest again.
    #[arg(long)]
    version: Option<u64>,
    /// With `delete`: every version of it too, for good.
    #[arg(long)]
    forever: bool,
}

const USAGE: &str = "name a skill to read it, or say `--list`, `--find WORD`, `show NAME`, `log NAME`, `restore NAME [--version N]`, `delete NAME [--forever]`, `rename NAME NEW`, `sources`, `use SOURCE` (a source's number or a word of its label, or a folder's whole path on this computer), `drop SOURCE`, `off NAME` or `on NAME`";

/// The words of commands, never read as a skill's name.
const WORDS: [&str; 10] = ["show", "log", "restore", "delete", "rename", "sources", "use", "drop", "off", "on"];

fn files(request: Request) -> anyhow::Result<Files> {
    let (reply, _) = crate::ask::call(Call::SkillFiles { hub: None, account: None, request })?;
    match reply {
        Reply::SkillFiles { result } => Ok(*result),
        _ => anyhow::bail!("the node answered something other than its skills"),
    }
}

pub(crate) fn run(args: SkillArgs) -> anyhow::Result<()> {
    if args.list || args.find.is_some() {
        return list(args.find.as_deref());
    }
    match args.words.as_slice() {
        [word, name] if word == "show" => show(name),
        [word, name] if word == "log" => log(name),
        [word, name] if word == "restore" => restore(name, args.version),
        [word, name] if word == "delete" => delete(name, args.forever),
        [word, name, new] if word == "rename" => rename(name, new),
        [word] if word == "sources" => sources(files(Request::Sources)?),
        [word, source] if word == "use" || word == "drop" => {
            let enabled = word == "use";
            let request = if std::path::Path::new(source).is_absolute() {
                Request::SourceFolder { path: source.clone(), named: enabled }
            } else {
                Request::UseSource { source: source.clone(), enabled, off: None }
            };
            sources(files(request)?)
        }
        [word, name] if word == "off" || word == "on" => {
            sources(files(Request::SourceSkill { name: name.clone(), on: word == "on", source: None })?)
        }
        [name] if !WORDS.contains(&name.as_str()) => show(name),
        _ => anyhow::bail!(USAGE),
    }
}

/// The sources of skills found on the account's computers, those in use
/// first.
fn sources(reply: Files) -> anyhow::Result<()> {
    let Files::Sources { mut sources, settings, folders, picks } = reply else {
        anyhow::bail!("the node did not list the skill sources")
    };
    if let Some(here) = folders.and_then(|folders| folders.here) {
        println!("the account's skills are folders here: {here}");
    }
    if sources.is_empty() && settings.folders.is_empty() {
        println!("{}", fastctx_types::skill_sources::words::NONE);
        return Ok(());
    }
    sources.sort_by(|a, b| {
        b.enabled
            .cmp(&a.enabled)
            .then(a.source.machine.cmp(&b.source.machine))
            .then(a.source.label.cmp(&b.source.label))
    });
    for listed in &sources {
        let source = &listed.source;
        let count = |among: &[String]| {
            source.items.iter().filter(|item| among.contains(&format!("{}/{}", source.id, item.name))).count()
        };
        // Of a source used whole, the skills turned off; of one that is not,
        // those picked one by one.
        let off = match (listed.enabled, count(&settings.off), count(picks.as_deref().unwrap_or_default())) {
            (true, off @ 1.., _) => format!(", {off} turned off"),
            (false, _, picked @ 1..) => format!(", {picked} picked"),
            _ => String::new(),
        };
        println!(
            "{} {} on {}: {}, {} skills{off}",
            if listed.enabled { "in use " } else { "not used" },
            source.id,
            source.machine,
            source.label,
            source.items.len()
        );
    }
    for folder in &settings.folders {
        if !sources.iter().any(|listed| {
            listed.source.kind == "folder"
                && listed.source.location == folder.path
                && listed.source.machine == folder.machine
        }) {
            println!("named, not found yet: the folder {} on {}", folder.path, folder.machine);
        }
    }
    Ok(())
}

/// The skill `name`: where its folder is, and its `SKILL.md` as written.
fn show(name: &str) -> anyhow::Result<()> {
    let (reply, _) = crate::ask::call(Call::Skill { name: name.into(), folder: true })?;
    match reply {
        Reply::Skill { skill, location } => {
            if let Some(location) = location {
                println!(
                    "Skill folder on {}: {}\nRead its files there; scripts run from this folder.\n",
                    location.machine, location.path
                );
            }
            println!("{}", skill.instructions.trim_end());
            Ok(())
        }
        _ => anyhow::bail!("the node answered something other than a skill"),
    }
}

/// Every skill not taken down, or those `word` is found in.
fn list(word: Option<&str>) -> anyhow::Result<()> {
    let listed: Vec<(String, String)> = match files(Request::Trees) {
        Ok(Files::Trees { heads }) => {
            heads.into_iter().filter(|head| !head.retired).map(|head| (head.name, head.description)).collect()
        }
        // A hub that keeps each skill as one record lists them by its index.
        _ => match files(Request::List)? {
            Files::Listed { skills } => skills.into_iter().map(|skill| (skill.name, skill.description)).collect(),
            _ => anyhow::bail!("the hub did not list the skills"),
        },
    };
    let word = word.map(str::to_lowercase);
    let mut shown = 0;
    for (name, description) in listed {
        let said = description.split_whitespace().collect::<Vec<_>>().join(" ");
        if word.as_ref().is_some_and(|word| !name.to_lowercase().contains(word) && !said.to_lowercase().contains(word))
        {
            continue;
        }
        println!("{name}: {said}");
        shown += 1;
    }
    if shown == 0 {
        println!("{}", if word.is_some() { "no skill is found by that word" } else { "no skills" });
    }
    Ok(())
}

/// Every version of the skill `name`.
fn log(name: &str) -> anyhow::Result<()> {
    match files(Request::Log { name: name.into() })? {
        Files::Log { versions } => {
            for head in versions {
                let by = head.by.map_or_else(String::new, |machine| format!(" on {machine}"));
                let down = if head.retired { ", taken down" } else { "" };
                println!(
                    "version {}  {}{by}  {} files, {} bytes{down}",
                    head.version,
                    head.at.strftime("%Y-%m-%d %H:%M:%S UTC"),
                    head.files,
                    head.bytes
                );
            }
            Ok(())
        }
        _ => anyhow::bail!("the hub did not give the skill's versions"),
    }
}

fn said(done: Files, what: &str) -> anyhow::Result<()> {
    match done {
        Files::Committed { head } => {
            println!(
                "{what}: {} is at version {}{}",
                head.name,
                head.version,
                if head.retired { ", taken down" } else { "" }
            );
            Ok(())
        }
        Files::Behind { head: Some(head), .. } => {
            anyhow::bail!("{} changed meanwhile and is at version {} now; look at it again", head.name, head.version)
        }
        // A hub of an earlier release keeps each skill as one record.
        Files::Written { metadata } => {
            println!("{what}: {} is at version {}", metadata.key, metadata.version);
            Ok(())
        }
        Files::Conflict { current: Some(current) } => {
            anyhow::bail!(
                "{} changed meanwhile and is at version {} now; look at it again",
                current.key,
                current.version
            )
        }
        Files::Log { .. } => {
            println!("{what}");
            Ok(())
        }
        _ => anyhow::bail!("the hub answered something else"),
    }
}

fn restore(name: &str, version: Option<u64>) -> anyhow::Result<()> {
    let what = match version {
        Some(version) => format!("version {version} made the newest"),
        None => "brought back".to_string(),
    };
    said(files(Request::Restore { name: name.into(), version })?, &what)
}

fn delete(name: &str, forever: bool) -> anyhow::Result<()> {
    if forever {
        return said(
            files(Request::Forget { name: name.into(), version: None })?,
            &format!("{name} and every version of it deleted for good"),
        );
    }
    said(
        files(Request::Retire { name: name.into(), version: 0 })?,
        "taken down; `fastctx skill restore` brings it back",
    )
}

fn rename(name: &str, new: &str) -> anyhow::Result<()> {
    said(files(Request::Rename { name: name.into(), to: new.into() })?, "renamed")
}
