//! Adapters from the user's settings and project records into named context.

use super::{Change, Receipt, storage, words};
use crate::Node;
use fastctx_types::{Address, ResidentId, TownName, access::Acting, ipc::Failure, project::Writer, residents::Origin};
use std::{io, sync::Arc};

/// How long a conversation's start waits for its history to be read, as a
/// turn's words wait for their context (`turn::AFRESH_WAITS`).
const HISTORY_WAITS: std::time::Duration = std::time::Duration::from_secs(2);

static SOURCES: std::sync::LazyLock<crate::record_gates::Gates> = std::sync::LazyLock::new(|| {
    crate::record_gates::Gates::new(fastctx_platform::doing::Rank::EMITTING, "local context source")
});

mod answer;

pub(crate) fn for_answer(node: &Node, id: &ResidentId) -> io::Result<(Vec<String>, Receipt)> {
    let gate = SOURCES.get(node.world.conversation(id).path());
    let _refreshing = gate.lock();
    let (about, town) = node.residents.about(id).ok_or_else(|| io::Error::other(words::UNKNOWN))?;
    let town = town.as_ref();
    if node.earlier.collect_held()
        && let Some(collected) = answer::unchanged(node, &about, town)?
    {
        fastctx_platform::readings::counter("context.answer.current").add(1);
        return Ok(collected);
    }
    local_current(node, id, town, &about.acting)?;
    super::collect(node, id)
}

pub(crate) fn refresh_local_now(node: &Node, id: &ResidentId) -> io::Result<()> {
    let gate = SOURCES.get(node.world.conversation(id).path());
    let _refreshing = gate.lock();
    let (about, town) = node.residents.about(id).ok_or_else(|| io::Error::other(words::UNKNOWN))?;
    local_current(node, id, town.as_ref(), &about.acting)
}

fn local(node: &Node, id: &ResidentId, town: Option<&TownName>, acting: &Acting) -> io::Result<()> {
    let gate = SOURCES.get(node.world.conversation(id).path());
    let _refreshing = gate.lock();
    local_current(node, id, town, acting)
}

pub(crate) fn refresh_part_now(node: &Node, id: &ResidentId, part: super::parts::Part) -> io::Result<()> {
    let gate = SOURCES.get(node.world.conversation(id).path());
    let _refreshing = gate.lock();
    let (about, town) = node.residents.about(id).ok_or_else(|| io::Error::other(words::UNKNOWN))?;
    local_part(node, id, town.as_ref(), &about.acting, part)
}

fn local_current(node: &Node, id: &ResidentId, town: Option<&TownName>, acting: &Acting) -> io::Result<()> {
    for part in [super::parts::Part::User, super::parts::Part::Project, super::parts::Part::Focus] {
        local_part(node, id, town, acting, part)?;
    }
    crate::memories::project(node, id, town, acting)
}

fn local_part(
    node: &Node,
    id: &ResidentId,
    town: Option<&TownName>,
    acting: &Acting,
    part: super::parts::Part,
) -> io::Result<()> {
    let Some(source) = read_local(node, id, town, acting, part)? else { return Ok(()) };
    storage::set(
        &node.world,
        id,
        source.name,
        &source.text,
        Change { by: source.by.as_ref(), version: &source.version, fact: &source.fact, full: true },
    )?;
    if source.moved {
        crate::town::described::written(node, id);
    }
    Ok(())
}

struct Local {
    name: &'static str,
    text: String,
    version: String,
    by: Option<Address>,
    fact: String,
    moved: bool,
}

fn read_local(
    node: &Node,
    id: &ResidentId,
    town: Option<&TownName>,
    acting: &Acting,
    part: super::parts::Part,
) -> io::Result<Option<Local>> {
    use super::parts::Part;
    if node.residents.sealed(id).is_some() || node.residents.stopped(id).is_some() {
        return Ok(None);
    }
    let source = match part {
        Part::User => {
            let agent = crate::here::agent_of(node, id).unwrap_or_default();
            let text = crate::profile::session::text(&crate::profile::session::prompt(node, acting, &agent));
            Local {
                name: "user",
                text,
                version: String::new(),
                by: None,
                fact: words::changed("user", words::USER),
                moved: false,
            }
        }
        Part::Project => {
            let (text, author, version, by, moved) = match town {
                Some(town) => match crate::town::instructions::current(node, town, acting)? {
                    Some((text, record)) => {
                        let version = format!("{town}:{}", record.version);
                        let writer = fastctx_hands::town::writer(&record.by, record.on.as_ref());
                        // Its description's place, this session's own: one
                        // that moved is told as no one's change. While it is
                        // first looked for, as after the node started, a
                        // session told this very block but for its place
                        // keeps what it was told.
                        let rendered = text;
                        let (text, moved, looking) = crate::town::described::told(node, id, town, &rendered);
                        if looking && but_for_place(node, id, &version, &rendered)? {
                            return Ok(None);
                        }
                        let by = match record.by {
                            Writer::Resident { address } if !moved => Some(address),
                            _ => None,
                        };
                        (text, by, version, writer, moved)
                    }
                    None => (String::new(), None, String::new(), words::USER.into(), false),
                },
                None => (String::new(), None, String::new(), words::USER.into(), false),
            };
            Local { name: "project", text, version, by: author, fact: words::changed("project", &by), moved }
        }
        Part::Focus => {
            let text = crate::focus::shown(node, id, &node.world.conversation(id), acting)?
                .unwrap_or_else(|| crate::focus::READING_AGAIN.to_string());
            Local {
                name: "focus",
                text,
                version: "selection".into(),
                by: None,
                fact: words::changed("focus", words::USER),
                moved: false,
            }
        }
        _ => unreachable!("not a local context source"),
    };
    Ok(Some(source))
}

/// Whether the project block `id` keeps is of `version` and says what
/// `rendered` says, all but the place of its description.
fn but_for_place(node: &Node, id: &ResidentId, version: &str, rendered: &str) -> io::Result<bool> {
    let Some((before, after)) = rendered.split_once(crate::town::instructions::ELSEWHERE.as_str()) else {
        return Ok(false);
    };
    Ok(storage::kept_block(&node.world, id, "project")?.is_some_and(|(kept, text)| {
        kept == version && text.len() >= before.len() + after.len() && text.starts_with(before) && text.ends_with(after)
    }))
}

pub(crate) async fn prepare(
    node: &Arc<Node>,
    id: &ResidentId,
    town: Option<&TownName>,
    origin: &Origin,
    acting: &Acting,
) -> Result<(String, Receipt), Failure> {
    let directory = node.world.conversation(id);
    fastctx_platform::task::spawn_blocking(move || fastctx_platform::ensure_private_dir(directory.path()))
        .await
        .map_err(|error| Failure::new(error.to_string()))?
        .map_err(crate::record_migration::failure)?;
    if let Some(town) = town {
        crate::town::access::ready(node, acting, town).await?;
    }
    let memory = crate::memories::prepare(node, id, town, acting);
    if node.residents.about(id).is_some() {
        crate::focus::refresh(node, id).await?;
    }
    // A place told by a computer slow to answer is told by the background
    // once found: the start goes on meanwhile.
    let _ = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        crate::town::described::find(node, id, town, origin, acting),
    )
    .await;
    let (local_town, local_acting) = (town.cloned(), acting.clone());
    super::blocking::with(node, id, move |node, id| local(node, id, local_town.as_ref(), &local_acting))
        .await
        .map_err(crate::record_migration::failure)?;
    // Skills are the account's; one whose hub cannot be asked now keeps what
    // it was told, and the conversation goes on without waiting for it.
    // What keeps failing the same way at each refresh is told once.
    let told = skills(node, id, acting).await;
    if node.said.changed(id, "skills", told.as_ref().err().map(|failure| failure.message.as_str()))
        && let Err(failure) = told
    {
        node.log.line(format_args!("telling {id} its skills: {}", failure.message));
    }
    let registered = crate::record_ownership::register(node, id, acting).await;
    if node.said.changed(id, "records", registered.as_ref().err().map(|failure| failure.message.as_str()))
        && let Err(failure) = registered
    {
        node.log.line(format_args!("registering the records of {id}: {}", failure.message));
    }
    if !plan_guide(node, id, origin, acting).await.map_err(|error| Failure::new(error.to_string()))? {
        node.contexts.owe_guide(id);
    }
    crate::plan::context(node, id, acting).await?;
    // History a hub cannot list now, or not soon, is told with a later turn:
    // the start waits for it as a turn's words wait for their context, and
    // the reading goes on meanwhile rather than being cut as it writes.
    let reading = {
        let (node, id, town, origin, acting) =
            (node.clone(), id.clone(), town.cloned(), origin.clone(), acting.clone());
        fastctx_platform::task::spawn(async move { map(&node, &id, town.as_ref(), &origin, &acting).await })
    };
    match tokio::time::timeout(HISTORY_WAITS, reading).await {
        Ok(Ok(Ok(()))) => {}
        Ok(Ok(Err(failure))) => node.log.line(format_args!("telling {id} its history: {}", failure.message)),
        Ok(Err(error)) => node.log.line(format_args!("telling {id} its history: {error}")),
        Err(_) => node.log.line(format_args!(
            "telling {id} its history: not read within {} s; a later turn tells it",
            HISTORY_WAITS.as_secs()
        )),
    }
    memory.await;
    let (current, owner) = (town.cloned(), acting.clone());
    super::blocking::with(node, id, move |node, id| {
        crate::memories::project(node, id, current.as_ref(), &owner)?;
        storage::opening(&node.world, id, &node.context_bodies)
    })
    .await
    .map_err(crate::record_migration::failure)
}

/// The names and sentences of the skills of the account the conversation
/// works for, as the "skills" block (`crate::skills`); kept as it was where
/// the hub cannot be asked now.
pub(crate) async fn skills(node: &Arc<Node>, id: &ResidentId, acting: &Acting) -> Result<(), Failure> {
    let Some((index, version, current, account)) = crate::skills::context(node, acting).await else { return Ok(()) };
    super::blocking::with(node, id, move |node, id| {
        // An index newer than this one, which the skills followed for the
        // account write as they read it, is not written over.
        if !current.holds() {
            return Ok(());
        }
        write_skills(node, id, account.as_ref(), &index, &version)
    })
    .await
    .map_err(crate::record_migration::failure)
}

/// The skills block, as `version` of `account`'s index has it.
pub(crate) fn set_skills(
    node: &Node,
    id: &ResidentId,
    account: &fastctx_types::access::HubAccount,
    index: &fastctx_types::skills::Index,
    version: &str,
) -> Result<(), Failure> {
    write_skills(node, id, Some(account), index, version).map_err(|error| Failure::new(error.to_string()))
}

/// The skills written last for each conversation: whose index, and which of
/// its versions.
type SkillsWritten = std::collections::HashMap<ResidentId, (fastctx_types::access::HubAccount, u64)>;
static SKILLS_WRITTEN: std::sync::LazyLock<fastctx_platform::sync::Mutex<SkillsWritten>> =
    std::sync::LazyLock::new(Default::default);

/// Writes the skills block where the two that write it meet: what a refresh
/// read, and what the skills followed for the account read. An index of the
/// same account older than the one written does not go over it, whichever
/// finished last.
fn write_skills(
    node: &Node,
    id: &ResidentId,
    account: Option<&fastctx_types::access::HubAccount>,
    index: &fastctx_types::skills::Index,
    version: &str,
) -> io::Result<()> {
    let gate = SOURCES.get(node.world.conversation(id).path());
    let _writing = gate.lock();
    // The index record's own version, before what the sources add to it.
    let number = version.split('+').next().and_then(|number| number.parse::<u64>().ok());
    if let (Some(account), Some(number)) = (account, number)
        && SKILLS_WRITTEN.lock().get(id).is_some_and(|(kept, at)| kept == account && *at > number)
    {
        return Ok(());
    }
    let change = Change { by: None, version, fact: &words::changed("skills", words::USER), full: true };
    let text = told_skills(node, id, account, index);
    super::set_account(node, id, "skills", &text, change)?;
    let mut written = SKILLS_WRITTEN.lock();
    match (account, number) {
        (Some(account), Some(number)) => {
            written.insert(id.clone(), (account.clone(), number));
        }
        _ => {
            written.remove(id);
        }
    }
    Ok(())
}

/// What the conversation `id` is told of its skills: `index`, less the
/// skills of sources on this computer its host lists itself, with where the
/// account's skills are folders here, a model making and changing them with
/// any program.
fn told_skills(
    node: &Node,
    id: &ResidentId,
    account: Option<&fastctx_types::access::HubAccount>,
    index: &fastctx_types::skills::Index,
) -> String {
    let mut index = index.clone();
    if let Some(account) = account
        && let Some(link) = node.link_of(&account.hub)
    {
        let native = crate::skills::sources::left_out(node, id);
        if !native.is_empty() {
            index.skills.retain(|listed| {
                !crate::skills::sources::host_lists(node, &link, &account.account, &listed.name, &native)
            });
        }
    }
    let text = fastctx_types::skills::context(&index);
    match account.and_then(|account| crate::skills::folder::kept_at(node, account)) {
        Some(folder) => fastctx_types::skills::words::kept_at(&text, &folder),
        None => text,
    }
}

/// The single working-copy path for this turn. Every conversation the World
/// holds, a colleague as much as the one that asked it, keeps its own plan.
/// Read between turns alone: false where a turn runs, and it was not read.
pub(crate) async fn plan_guide(
    node: &Arc<Node>,
    id: &ResidentId,
    origin: &Origin,
    acting: &Acting,
) -> io::Result<bool> {
    if node.residents.now(id).is_some_and(|now| now.turn.is_some()) {
        return Ok(false);
    }
    let own = node.residents.about(id).is_some_and(|(about, _)| !about.world_managed());
    let asker = match origin {
        Origin::Colleague { asked_by, .. } => Some(&asked_by.resident),
        Origin::User => None,
    };
    let (text, fact) = if own {
        (String::new(), String::new())
    } else {
        // Where it moves at all, it moves between turns alone
        // (`placement::location::prepare_for`); the guide tells of where it is.
        let placed = crate::placement::location::prepare(node, id, origin, acting).await;
        // A failure is logged when it starts or changes, not at every refresh.
        let failure = placed.as_ref().err().map(|error| error.message.as_str());
        if node.locations.tell(id, failure)
            && let Some(failure) = failure
        {
            node.log.line(format_args!("placing the plan of {id}: {failure}"));
        }
        match placed {
            Ok(Some(location)) => {
                let path=crate::placement::plan_path(&location);
                let replicated = crate::plan::load_account(node, id, acting).await.ok().flatten().and_then(|account| node.link_of(&account.hub)).is_some_and(|link| link.view().shared_records);
                (words::plan_guide(&path,location.machine.as_str(),replicated,asker,
                    crate::history::offered::to_conversation(node, id) && !crate::memories::automatic(node,id,acting)),format!("The plan file is now on {} at {path}.",location.machine))
            },
            Ok(None) => ("YOUR PLAN\n\nYour plan remains in your account. There is no online working computer for its file now; the app can still read and edit it.".into(),"There is no online working computer for the plan file now.".into()),
            Err(error) => {
                let fact = match error.message.as_str() {
                    crate::placement::location::OLD_COMPUTER => words::PLAN_OLD_COMPUTER,
                    crate::placement::location::OLD_HUB => words::PLAN_OLD_HUB,
                    _ => words::PLAN_NOT_PREPARED,
                };
                (format!("YOUR PLAN\n\nYour plan remains in your account; the app can still read and edit it. {fact}"), fact.to_string())
            }
        }
    };
    super::blocking::with(node, id, move |node, id| {
        let change = Change { by: None, version: "", fact: &fact, full: false };
        if node.residents.about(id).is_some() {
            super::set(node, id, "plan-guide", &text, change)
        } else {
            storage::set(&node.world, id, "plan-guide", &text, change)
        }
    })
    .await
    .map(|()| true)
}

/// Refreshes the history block through the shared context delivery path.
pub(crate) async fn map(
    node: &Arc<Node>,
    id: &ResidentId,
    town: Option<&TownName>,
    origin: &Origin,
    acting: &Acting,
) -> Result<(), Failure> {
    crate::history::context::refresh(node, id, town, origin, acting).await
}

pub(super) fn observed(node: &Node, id: &ResidentId, receipt: &Receipt) -> io::Result<()> {
    crate::history::context::observed(node, id, receipt)?;
    if let (Some(revision), Some(hash)) = (receipt.revision("memory"), receipt.version("memory")) {
        node.context_bodies.confirm_directory(id, "memory", revision, hash);
    }
    if let Some(version) = receipt.versions.get("plan").filter(|version| !version.is_empty()) {
        crate::plan::context_seen(node, id, version).map_err(|error| io::Error::other(error.message))?;
    }
    Ok(())
}

pub(crate) async fn plan(
    node: &Arc<Node>,
    id: &ResidentId,
    page: &fastctx_types::plan::Page,
    version: &str,
) -> io::Result<()> {
    let by: Option<&Address> = page.body.as_ref().and_then(|body| match &body.author {
        fastctx_types::plan::Author::Resident { address } => Some(address),
        fastctx_types::plan::Author::User | fastctx_types::plan::Author::Elsewhere => None,
    });
    let who = by.map(|by| by.resident.to_string()).unwrap_or_else(|| words::USER.into());
    let (by, version, fact) = (by.cloned(), version.to_string(), words::changed("plan", &who));
    let text = page.body.as_ref().map(|body| body.markdown.clone()).unwrap_or_default();
    super::blocking::with(node, id, move |node, id| {
        let gate = SOURCES.get(node.world.conversation(id).path());
        let _writing = gate.lock();
        // Two readers of the plan may finish out of order: a page older than
        // the one kept, of the same plan, does not go over it.
        if older_than_kept(node, id, &version)? {
            return Ok(());
        }
        super::set_account(
            node,
            id,
            "plan",
            &text,
            Change { by: by.as_ref(), version: &version, fact: &fact, full: true },
        )
    })
    .await
}

/// Whether the page `version` names is older than the one the plan block
/// keeps, of the same account and owner; a page not yet written is older
/// than any written.
fn older_than_kept(node: &Node, id: &ResidentId, version: &str) -> io::Result<bool> {
    #[derive(serde::Deserialize)]
    struct Shown {
        account: fastctx_types::access::HubAccount,
        owner: ResidentId,
        version: Option<u64>,
    }
    let Ok(incoming) = serde_json::from_str::<Shown>(version) else { return Ok(false) };
    let kept = crate::records::read(&node.world.conversation(id), |rows| storage::current_version(rows, "plan"))?;
    let Some(kept) = kept.and_then(|kept| serde_json::from_str::<Shown>(&kept).ok()) else { return Ok(false) };
    Ok(kept.account == incoming.account
        && kept.owner == incoming.owner
        && kept.version.is_some_and(|kept| incoming.version.is_none_or(|incoming| incoming < kept)))
}

pub(crate) async fn plan_unavailable(node: &Arc<Node>, id: &ResidentId) -> io::Result<()> {
    super::blocking::with(node, id, |node, id| {
        storage::set(
            &node.world,
            id,
            "plan",
            "",
            Change { by: None, version: "", fact: words::PLAN_UNAVAILABLE, full: true },
        )
    })
    .await
}
