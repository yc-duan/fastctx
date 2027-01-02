//! A stopped process isn't necessarily an idle conversation. Only settled
//! effects are portable. Keep drafts, future timers and completed receipts.
use super::*;
use fastctx_storage::rusqlite::{Connection, OptionalExtension};

pub(super) fn outbox(world: &WorldDir, view: &View) -> Result<()> {
    let root = world.net().join(view.hub.as_str());
    let path = root.join("outbox");
    if !files::present(&path)? {
        return Ok(());
    }
    #[derive(Deserialize)]
    struct Watermark {
        held: u64,
    }
    let watermark: Option<Watermark> = files::optional(&root.join("letters.json"))?;
    for entry in fs::read_dir(&path)? {
        let entry = entry?;
        if let Some(seq) = entry.file_name().to_str().and_then(|s| s.parse::<u64>().ok()) {
            ensure!(
                watermark.as_ref().is_some_and(|w| seq <= w.held),
                "this node has letters the hub has not received; let it reconnect and drain first"
            );
        }
    }
    Ok(())
}

fn jobs(world: &WorldDir, db: &Connection, id: &ResidentId) -> Result<()> {
    let directory = world.conversation(id).jobs();
    if !files::present(&directory)? {
        return Ok(());
    }
    let rows = crate::records::Rows::in_transaction(db, id.as_str());
    for entry in fs::read_dir(directory)? {
        let path = entry?.path();
        if path.extension().is_none_or(|ext| ext != "json") {
            continue;
        }
        ensure!(fs::symlink_metadata(&path)?.is_file(), "unexpected job link in {id}");
        let job = fastctx_hands::run::record::read(&path)?;
        let key = path.file_name().and_then(|s| s.to_str()).context("invalid job name")?;
        let prefix = crate::job_metadata::incarnation("items/jobs", key, &job)?;
        ensure!(
            job.end.is_some() && !rows.exists(&format!("{prefix}owed"), "value")?,
            "job {} of {id} is unfinished or its answer is outstanding",
            job.id
        );
    }
    Ok(())
}

pub(super) fn room(world: &WorldDir, db: &Connection, id: &ResidentId) -> Result<()> {
    let busy:Option<String>=db.query_row("SELECT CASE
        WHEN EXISTS(SELECT 1 FROM claude_wakes WHERE resident=?1 AND json_extract(body,'$.settled') IS NOT 1) THEN 'host wake'
        WHEN EXISTS(SELECT 1 FROM terminal_usage WHERE conversation=?1 AND complete=0) THEN 'usage'
        WHEN EXISTS(SELECT 1 FROM terminal_work WHERE conversation=?1) THEN 'end of turn'
        WHEN EXISTS(SELECT 1 FROM handover_heads WHERE conversation=?1 AND active=1) THEN 'delivery'
        WHEN EXISTS(SELECT 1 FROM conversation_record_gathering WHERE conversation=?1 AND complete=0) THEN 'storage upgrade'
        ELSE NULL END",[id.as_str()],|r|r.get(0))?;
    if let Some(why) = busy {
        bail!("{id} still has pending work: {why}");
    }
    let family:Option<String>=db.query_row("SELECT family FROM conversation_records r WHERE conversation=?1 AND
       (family IN ('collect-output','file-reservations','file-releases','remote-running','remote-whole-answers',
           'input-stops','codex-steering','goal-hold','controls')
        OR (family='goal-intents' AND category='pending') OR (family >= 'host-reports/' AND family < 'host-reports0')
        OR (family IN ('items/books/received','items/books/received-controls','items/books/job-deliveries',
            'items/books/on-deliveries','items/books/on-stops','items/books/run-stops') AND identity GLOB '*.json')
        OR (family='outgoing-answers' AND NOT EXISTS(SELECT 1 FROM conversation_records d
          WHERE d.conversation=r.conversation AND d.identity=r.identity AND d.family IN ('paid-answers','undeliverable-answers')))
        OR (family IN ('pending-inputs','uncertain-inputs') AND NOT EXISTS(SELECT 1 FROM conversation_records d
          WHERE d.conversation=r.conversation AND d.identity=r.identity AND d.family='delivery-receipts')))
       LIMIT 1",[id.as_str()],|r|r.get(0)).optional()?;
    if let Some(why) = family {
        bail!("{id} still has pending work: {why}");
    }
    let content: Option<Vec<u8>> =
        db.query_row("SELECT content FROM composers WHERE owner=?1", [id.as_str()], |r| r.get(0)).optional()?;
    let draft = world.conversation(id).composer();
    let content = match content {
        Some(data) => Some(data),
        None if files::present(&draft)? => Some(fs::read(draft)?),
        None => None,
    };
    if let Some(content) = content {
        ensure!(!crate::composer::in_flight(&content)?, "a draft is still being sent or uploaded for {id}");
    }
    ensure!(crate::run_facts::storage::pending_in(db, id.as_str())?.is_empty(), "{id} is still waiting for a command");
    jobs(world, db, id)
}
