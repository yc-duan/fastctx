//! Executes the page's explicit notification policy without a WebView,
//! following the World as the hubs push what is afoot on each machine, so a
//! question asked, what a colleague told the user, or the answer that ended
//! a turn the user's words began is told the moment it reaches this phone
//! (`world-gui.md`, 对话; `world-voice.md`, 送到哪里), and so is
//! each trouble a hub tells of a machine or the network (`world-engine.md`,
//! 量与告警). State survives process death; unavailable machines retain
//! their last facts. The page gives the titles, in its words; the body is
//! the agent's own: what it asks, what it told, or the words that ended its
//! turn; a trouble's, the page's words filled in with what the hub said.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use fastctx_client::World;
use fastctx_platform::{Permissions, publish};
use fastctx_types::accounts::AccountsReply;
use fastctx_types::residents::{Activity, Now, Origin};
use fastctx_types::town::{MachineWho, ResidentNow, WorldWho};
use fastctx_types::trouble::{Trouble, TroubleKind};
use serde::{Deserialize, Serialize};

use super::bridge::Bridge;

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Policy {
    enabled: bool,
    rules: Vec<Rule>,
    #[serde(default)]
    agent_names: BTreeMap<String, String>,
    #[serde(default)]
    troubles: Option<TroubleWords>,
}

/// What went wrong, in the page's words: a title and a detail for each kind
/// of trouble, `{machine}`, `{count}`, `{seconds}`, `{bound}`, `{used}` and
/// `{version}` standing for what the trouble says, and the bounds by their
/// plain names (`gui/src/app/phone.ts`).
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct TroubleWords {
    titles: BTreeMap<String, String>,
    details: BTreeMap<String, String>,
    bounds: BTreeMap<String, String>,
}

/// A trouble older than this is kept as called about, not called about.
const TROUBLE_FRESH: jiff::SignedDuration = jiff::SignedDuration::from_hours(24);

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Rule {
    when: Transition,
    user_started_only: bool,
    title: Title,
    /// The body of a turn that compacted the conversation and said nothing
    /// else, in the page's words.
    #[serde(default)]
    compacted: Option<String>,
}

/// A title, or one for each kind: each thing an agent may ask (`AskedFor`,
/// and `waiting` for a host that only says it waits), or each way it tells
/// the user something worth a call. A kind with no title is not called about.
#[derive(Deserialize)]
#[serde(untagged)]
enum Title {
    Text(String),
    Kinds(BTreeMap<String, String>),
}

impl Title {
    fn template(&self, kind: Option<&str>) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            Self::Kinds(kinds) => kinds.get(kind?).map(String::as_str),
        }
    }
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Transition {
    Asked,
    Told,
    Finished,
}

/// A kind as a title is keyed by: what is serialized as a plain string.
fn kind_of(value: impl Serialize) -> Option<String> {
    serde_json::to_value(value).ok()?.as_str().map(String::from)
}

/// Whether the turn that just ended is an answer the user is called about:
/// one the user's words began, unless a colleague answered them in it
/// through `message_user`. A node that does not say whose words began it is
/// taken as before (`gui/src/app/presence.ts`, `endedUntold`).
fn ended_untold(now: &Now) -> bool {
    now.last_heard_user != Some(false)
        && now.told.as_ref().and_then(|told| told.turn.as_ref()).is_none_or(|turn| now.last_turn.as_ref() != Some(turn))
}

/// What a notification about a resident's question is keyed by: a new
/// question is a new call (`gui/src/app/presence.ts`, `askedKey`).
fn asked_key(resident: &ResidentNow) -> Option<String> {
    let now = resident.now.as_ref()?;
    now.asked.as_ref().map(|asked| asked.id.clone()).or_else(|| now.waiting_for_user.then(|| "waiting".into()))
}

pub(super) fn validate(json: &str) -> Result<(), String> {
    let policy: Policy = serde_json::from_str(json).map_err(|error| error.to_string())?;
    for (index, rule) in policy.rules.iter().enumerate() {
        let untitled = match &rule.title {
            Title::Text(text) => text.is_empty(),
            Title::Kinds(kinds) => kinds.is_empty() || kinds.values().any(String::is_empty),
        };
        if untitled {
            return Err("a notification rule needs a title".into());
        }
        if policy.rules[..index].iter().any(|other| other.when == rule.when) {
            return Err("only one rule for each transition may be installed".into());
        }
    }
    Ok(())
}

#[derive(Default, Deserialize, Serialize)]
struct Observed {
    world: Option<String>,
    learned: bool,
    residents: BTreeMap<String, Seen>,
    /// The troubles each hub told, by hub: those called about, or learned.
    #[serde(default)]
    troubles: BTreeMap<String, Vec<String>>,
}

#[derive(Deserialize, Serialize)]
struct Seen {
    machine: String,
    #[serde(default)]
    asked: Option<String>,
    busy: bool,
    #[serde(default)]
    told: Option<String>,
}

/// A resident as the observations know it: the same for every spelling of
/// its machine.
/// Whether the app is in front of the user showing `about`'s conversation:
/// what it says there is seen, not called about; from another page it is.
fn in_view(bridge: &Bridge, about: &fastctx_types::residents::About) -> Result<bool, String> {
    if !bridge.focused()? {
        return Ok(false);
    }
    let viewing = super::viewing_now();
    Ok(viewing.rsplit_once('@').is_some_and(|(resident, machine)| {
        resident == about.id.as_str()
            && fastctx_types::MachineName::try_from(machine).is_ok_and(|machine| machine == about.machine)
    }))
}

fn key_of(about: &fastctx_types::residents::About) -> String {
    fastctx_types::Address { machine: about.machine.clone(), resident: about.id.clone() }.key()
}

/// A title from the page's words, `{who}` standing for who it is about.
fn format(template: &str, resident: &ResidentNow, policy: &Policy) -> String {
    let agent = resident.about.host.agent.to_string();
    let agent = policy.agent_names.get(&agent).map(String::as_str).unwrap_or(&agent);
    template.replacen("{who}", &format!("{agent} · {}", resident.about.machine), 1)
}

fn observe(who: WorldWho, bridge: &Bridge, observed: &mut Observed) -> Result<(), String> {
    let policy: Policy = serde_json::from_str(&bridge.string("configuration")?).map_err(|error| error.to_string())?;
    if policy.rules.is_empty() {
        return Ok(());
    }
    for machine in who.machines {
        let MachineWho::Answered { reply, .. } = machine else { continue };
        let residents: Vec<_> = reply.residents.into_iter().filter(|resident| resident.removed.is_none()).collect();
        let names: Vec<_> = residents.iter().map(|r| key_of(&r.about)).collect();
        let removed: Vec<_> = observed
            .residents
            .iter()
            .filter(|(key, seen)| {
                fastctx_types::MachineName::try_from(seen.machine.as_str()).is_ok_and(|seen| seen == reply.machine)
                    && !names.contains(key)
            })
            .map(|(key, _)| key.clone())
            .collect();
        for key in removed {
            bridge.action("dismissNotice", &format!("{key}:asked"))?;
            observed.residents.remove(&key);
        }
        for resident in residents {
            let key = key_of(&resident.about);
            let now = Seen {
                machine: resident.about.machine.to_string(),
                asked: asked_key(&resident),
                busy: resident.now.as_ref().is_some_and(|now| now.activity == Activity::Busy),
                told: resident.now.as_ref().and_then(|now| now.told.as_ref()).map(|told| told.id.clone()),
            };
            let before = observed.residents.get(&key);
            // What a notification called for no longer holds: it is taken back.
            if before.is_some_and(|was| was.asked.is_some() && was.asked != now.asked) {
                bridge.action("dismissNotice", &format!("{key}:asked"))?;
            }
            let transition = if now.asked.is_some() && before.is_none_or(|was| was.asked != now.asked) {
                Some(Transition::Asked)
            } else if now.told.is_some() && before.is_some_and(|was| was.told != now.told) {
                Some(Transition::Told)
            } else if before.is_some_and(|was| was.busy)
                && !now.busy
                && now.asked.is_none()
                && resident.now.as_ref().is_some_and(ended_untold)
            {
                Some(Transition::Finished)
            } else {
                None
            };
            if observed.learned
                && policy.enabled
                && !in_view(bridge, &resident.about)?
                && let Some(rule) = policy.rules.iter().find(|rule| {
                    Some(rule.when) == transition
                        && (!rule.user_started_only
                            || (resident.about.world_started
                                && (matches!(resident.about.origin, Origin::User)
                                    || resident.now.as_ref().is_some_and(|n| n.last_heard_user == Some(true)))))
                })
            {
                let asked = resident.now.as_ref().and_then(|now| now.asked.as_ref());
                let told = resident.now.as_ref().and_then(|now| now.told.as_ref());
                let (id, body, version) = match rule.when {
                    Transition::Asked => (
                        format!("{key}:asked"),
                        asked.map(|asked| asked.text.clone()).unwrap_or_default(),
                        now.asked.clone(),
                    ),
                    Transition::Told => (
                        format!("{key}:told"),
                        told.map(|told| told.text.clone()).unwrap_or_default(),
                        now.told.clone(),
                    ),
                    Transition::Finished => (
                        format!("{key}:finished"),
                        resident
                            .now
                            .as_ref()
                            .and_then(|now| match (&rule.compacted, now.last_compacted) {
                                (Some(compacted), true) => Some(compacted.clone()),
                                _ => now.last_said.clone(),
                            })
                            .unwrap_or_default(),
                        resident.now.as_ref().map(|now| now.since.to_string()),
                    ),
                };
                let route = format!("#/talk/{}%40{}", resident.about.id, resident.about.machine);
                let kind = match rule.when {
                    Transition::Asked => asked.map_or(Some("waiting".into()), |asked| kind_of(asked.what)),
                    Transition::Told => told.and_then(|told| kind_of(told.status)),
                    Transition::Finished => None,
                };
                if let Some(title) = rule.title.template(kind.as_deref()) {
                    bridge.string_arg(
                        "showNotice",
                        &serde_json::json!({
                            "id": id, "title": format(title, &resident, &policy), "body": body, "route": route,
                            "version": version,
                        })
                        .to_string(),
                    )?;
                }
            }
            observed.residents.insert(key, now);
        }
    }
    observed.learned = true;
    Ok(())
}

/// Calls the user of each trouble a hub that tells them told since it was
/// last looked at, once; a hub's first look only learns, and one older than
/// a day is only kept (`gui/src/app/presence.ts`).
fn observe_troubles(accounts: &AccountsReply, bridge: &Bridge, observed: &mut Observed) -> Result<(), String> {
    let policy: Policy = serde_json::from_str(&bridge.string("configuration")?).map_err(|error| error.to_string())?;
    let several = accounts.hubs.len() > 1;
    let now = jiff::Timestamp::now();
    for hub in accounts.hubs.iter().filter(|hub| hub.health) {
        let keys: Vec<String> = hub.troubles.iter().map(trouble_key).collect();
        let before = observed.troubles.insert(hub.hub.to_string(), keys);
        let (Some(before), Some(words), true) = (before, policy.troubles.as_ref(), policy.enabled) else { continue };
        for trouble in &hub.troubles {
            let key = trouble_key(trouble);
            if before.contains(&key) || now.duration_since(trouble.at) > TROUBLE_FRESH {
                continue;
            }
            let kind = trouble_kind(trouble);
            let Some(title) = words.titles.get(&kind) else { continue };
            let detail = words.details.get(&kind).map(|template| fill(template, trouble, words)).unwrap_or_default();
            let body = if several {
                [detail, hub.name.to_string()]
                    .into_iter()
                    .filter(|line| !line.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n")
            } else {
                detail
            };
            let route = match &trouble.machine {
                Some(machine) => format!("#/machine/{machine}"),
                None => "#/alerts".into(),
            };
            bridge.string_arg(
                "showNotice",
                &serde_json::json!({
                    "id": format!("trouble:{}/{key}", hub.hub), "title": fill(title, trouble, words), "body": body,
                    "route": route, "version": key,
                })
                .to_string(),
            )?;
        }
    }
    // A hub this phone is no longer on is forgotten.
    observed.troubles.retain(|hub, _| accounts.hubs.iter().any(|one| one.hub.to_string() == *hub));
    Ok(())
}

/// A trouble as kept: a hub that starts counting again tells new ones.
fn trouble_key(trouble: &Trouble) -> String {
    format!("{}@{}", trouble.id, trouble.at)
}

/// The kind a trouble's words are keyed by: the hub's own near a limit
/// apart from held up.
fn trouble_kind(trouble: &Trouble) -> String {
    if trouble.kind == TroubleKind::Hub && trouble.near.is_some() {
        return "hub_near".into();
    }
    kind_of(trouble.kind).unwrap_or_else(|| "other".into())
}

/// The page's `template` with what `trouble` says in its places.
fn fill(template: &str, trouble: &Trouble, words: &TroubleWords) -> String {
    let near = trouble.near.as_ref();
    let bound =
        near.map(|near| words.bounds.get(&near.bound).map_or(near.bound.as_str(), String::as_str)).unwrap_or("");
    template
        .replace("{machine}", trouble.machine.as_ref().map(|machine| machine.as_str()).unwrap_or(""))
        .replace("{count}", &trouble.count.map(|count| count.to_string()).unwrap_or_default())
        .replace("{seconds}", &trouble.seconds.map(|seconds| seconds.to_string()).unwrap_or_default())
        .replace("{bound}", bound)
        .replace("{used}", &near.map(|near| near.used.to_string()).unwrap_or_default())
        .replace("{version}", trouble.version.as_deref().unwrap_or(""))
}

pub(super) async fn run(world: World, directory: PathBuf, bridge: Arc<Bridge>) {
    let path = directory.join("notification-observations.json");
    let loaded = match std::fs::read(&path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|error| error.to_string()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Observed::default()),
        Err(error) => Err(error.to_string()),
    };
    let mut observed = match loaded {
        Ok(observed) => observed,
        Err(error) => {
            super::bridge::report(format!("reading notification observations: {error}"));
            return;
        }
    };
    let mut saved = serde_json::to_vec(&observed).expect("notification observations");
    let mut last_error = None;
    let mut again = fastctx_client::Again::default();
    loop {
        let mut watch = match world.watch_world().await {
            Ok(watch) => Some(watch),
            Err(error) => {
                report(&bridge, &mut last_error, Some(again.broke(error.to_string()).why));
                None
            }
        };
        while let Some(watching) = &mut watch {
            let now = match watching.next().await {
                Ok(now) => now,
                Err(error) => {
                    report(&bridge, &mut last_error, Some(again.broke(error.to_string()).why));
                    break;
                }
            };
            again.came();
            let state = world.device().expect("Android device").state();
            // The World this phone sees is the hubs it is logged in to.
            let hubs = (!state.hubs.is_empty())
                .then(|| state.hubs.iter().map(|hub| hub.hub.to_string()).collect::<Vec<_>>().join(","));
            let result = (|| {
                if observed.world != hubs {
                    for key in observed.residents.keys() {
                        bridge.action("dismissNotice", &format!("{key}:asked"))?;
                        bridge.action("dismissNotice", &format!("{key}:told"))?;
                        bridge.action("dismissNotice", &format!("{key}:finished"))?;
                    }
                    observed = Observed { world: hubs.clone(), ..Observed::default() };
                }
                observe_troubles(&now.accounts, &bridge, &mut observed)?;
                observe(now.who, &bridge, &mut observed)?;
                let bytes = serde_json::to_vec(&observed).map_err(|error| error.to_string())?;
                if saved != bytes {
                    publish(&path, &bytes, Permissions::Private).map_err(|error| error.to_string())?;
                    saved = bytes;
                }
                Ok::<_, String>(())
            })();
            report(&bridge, &mut last_error, result.err());
        }
        again.pause(&world, None).await;
    }
}

/// Tells the page what went wrong last, or that nothing is wrong now, once
/// each time that changes.
fn report(bridge: &Bridge, last_error: &mut Option<String>, error: Option<String>) {
    if error == *last_error {
        return;
    }
    if let Some(error) = &error {
        super::bridge::report(error.clone());
    } else if let Err(error) = bridge.action("reportError", "") {
        eprintln!("{error}");
    }
    *last_error = error;
}
