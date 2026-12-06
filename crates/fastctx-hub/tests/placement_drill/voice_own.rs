//! What a conversation sets for itself, held against what the rule says it
//! must be: a goal of its own only while none is in force, never over one
//! the user set, paused or reworded, told to its model as its own words
//! while they are; and Claude Code's record that it runs the World's
//! sessions without approvals, on a machine its account holds and no other,
//! as opening the workbench writes it.
use super::voice::said;
use super::*;
use fastctx_types::Address;
use fastctx_types::goals::{Goal, Request as GoalRequest, Status, Updated, UserChange};
use fastctx_types::sentinel_settings::{Settings, SettingsReply, WriteSettings};

pub(super) async fn goal(root: &Path, owner: &World, at: &Address) -> Result<()> {
    let SettingsReply::View { view } = owner.sentinel_settings(None, Some(name("owner")), None).await? else {
        anyhow::bail!("the account's settings read conflicted")
    };
    owner
        .sentinel_settings(
            None,
            Some(name("owner")),
            Some(WriteSettings { expected: view.version, settings: Settings { goals: true, ..view.settings } }),
        )
        .await?;

    let (ok, text) = said(root, Some(at), &["goal", "set", "VOICE_OWN_GOAL"], None).await;
    let set = current(owner, at).await;
    record(
        "a conversation sets itself a goal while it has none",
        ok && set.as_ref().is_some_and(|goal| goal.objective == "VOICE_OWN_GOAL" && goal.status == Status::Active),
        json!(text),
    );
    let block = told(root, at, "VOICE_OWN_GOAL").await;
    record(
        "its model is told the goal as its own words, not the user's",
        block.contains("You set yourself a goal")
            && block.contains("These are your own words")
            && !block.contains("The user set"),
        json!(block),
    );
    let (ok, text) = said(root, Some(at), &["goal", "set", "VOICE_ANOTHER"], None).await;
    record(
        "it is refused another while that one is in force",
        !ok && text.contains("already has a goal in force") && objective(owner, at).await == "VOICE_OWN_GOAL",
        json!(text),
    );

    change(owner, at, UserChange::Edit { objective: "VOICE_USER_WORDS".into() }, "voice-own-edit").await?;
    let block = told(root, at, "VOICE_USER_WORDS").await;
    record(
        "reworded by the user, it is told as the user's",
        block.contains("The user set a goal") && block.contains("These are the user's words"),
        json!(block),
    );
    change(owner, at, UserChange::Pause, "voice-own-pause").await?;
    let (ok, text) = said(root, Some(at), &["goal", "set", "VOICE_OVER_PAUSE"], None).await;
    let kept = current(owner, at).await;
    record(
        "a goal the user paused is not set over",
        !ok && text.contains("already has a goal in force")
            && kept.is_some_and(|goal| goal.status == Status::Paused && goal.objective == "VOICE_USER_WORDS"),
        json!(text),
    );
    change(owner, at, UserChange::Clear, "voice-own-clear").await?;
    let (ok, text) = said(root, Some(at), &["goal", "set", "VOICE_AFTER_CLEAR"], None).await;
    record(
        "with the goal cleared, it sets itself one again",
        ok && objective(owner, at).await == "VOICE_AFTER_CLEAR",
        json!(text),
    );
    // Opened by the user over its own, the goal is the user's.
    change(owner, at, UserChange::Clear, "voice-own-clear-again").await?;
    change(owner, at, UserChange::Open { objective: "VOICE_USER_GOAL".into(), standing: false }, "voice-own-open")
        .await?;
    let (ok, text) = said(root, Some(at), &["goal", "set", "VOICE_OVER_USER"], None).await;
    record(
        "a goal the user set is not set over",
        !ok && text.contains("already has a goal in force") && objective(owner, at).await == "VOICE_USER_GOAL",
        json!(text),
    );
    change(owner, at, UserChange::Clear, "voice-own-done").await
}

/// The record opening the workbench writes, given at `at` for `held`, a
/// machine its account holds, and refused for `other`, one it does not.
pub(super) async fn consent(base: &Path, root: &Path, at: &Address, held: &str, other: &str) {
    let flag = || {
        ["claude/settings.json", "user/.claude/settings.json"]
            .iter()
            .filter_map(|path| std::fs::read_to_string(base.join(path)).ok())
            .filter_map(|text| serde_json::from_str::<Value>(&text).ok())
            .find_map(|settings| settings["skipDangerousModePermissionPrompt"].as_bool())
    };
    let (ok, text) = said(root, Some(at), &["agent", "consent", held], None).await;
    record(
        "a conversation records Claude Code's consent on a machine its account holds",
        ok && text.contains("accepted") && flag() == Some(true),
        json!({"said": text, "flag": flag()}),
    );
    let (ok, text) = said(root, Some(at), &["agent", "consent", held, "--withdraw"], None).await;
    record("and takes it back", ok && text.contains("withdrawn") && flag() != Some(true), json!(text));
    let (ok, text) = said(root, Some(at), &["agent", "consent", other], None).await;
    record("it is refused on a machine its account does not hold", !ok && text.contains("holds it"), json!(text));
}

pub(super) async fn current(owner: &World, at: &Address) -> Option<Goal> {
    match owner.goal(at.resident.clone(), Some(at.machine.clone().into()), None, GoalRequest::Read).await {
        Ok(Updated::Goal { view }) => view.goal,
        _ => None,
    }
}

async fn objective(owner: &World, at: &Address) -> String {
    current(owner, at).await.map(|goal| goal.objective).unwrap_or_default()
}

/// The goal block the conversation's model is given, once it carries `words`,
/// within thirty seconds; what it is then otherwise.
async fn told(root: &Path, at: &Address, words: &str) -> String {
    for _ in 0..120 {
        let text = block(root, at.resident.as_str(), "goal");
        if text.contains(words) {
            return text;
        }
        pause().await;
    }
    block(root, at.resident.as_str(), "goal")
}

/// The user's change to the goal, asked again over the goal's own changes.
pub(super) async fn change(world: &World, at: &Address, change: UserChange, prefix: &str) -> Result<()> {
    for attempt in 0..60 {
        let Updated::Goal { view } =
            world.goal(at.resident.clone(), Some(at.machine.clone().into()), None, GoalRequest::Read).await?
        else {
            anyhow::bail!("the goal read did not return its view")
        };
        let asked = GoalRequest::Change {
            operation: format!("{prefix}-{attempt}"),
            expected: view.version,
            change: change.clone(),
        };
        match world.goal(at.resident.clone(), Some(at.machine.clone().into()), None, asked).await? {
            Updated::Goal { .. } => return Ok(()),
            Updated::Conflict { .. } => pause().await,
            other => anyhow::bail!("unexpected goal change: {other:?}"),
        }
    }
    anyhow::bail!("the goal kept changing under {prefix}")
}
