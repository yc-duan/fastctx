//! Inspect the job and its journals before scheduling a book write. The
//! supervisor, its watcher and the delivery path can report the same state.
//! A matching job summary alone is not evidence that its journal is empty.

use super::{Cursor, JobRecord, Node, Path, Priority, RunStep, WriteFact, io, params};
use crate::activity_book::{self, Row};
use fastctx_storage::rusqlite::{Connection, OptionalExtension};

struct Recorded {
    cursor: Cursor,
    unchanged: bool,
    complete: bool,
}

pub(super) struct Page {
    pub through: Cursor,
    pub writes: Vec<WriteFact>,
    pub steps: Vec<RunStep>,
}

fn recorded(db: &Connection, row: &Row) -> fastctx_storage::Result<Option<Recorded>> {
    if activity_book::frozen(db, &row.deed)? {
        return Ok(None);
    }
    // Attribution belongs to the first observation. Only these fields
    // can advance when the same record is reported again.
    let saved = db
        .query_row(
            "SELECT ended IS ?2 AND code IS ?3 AND outcome=?4 AND output>=?5,
         EXISTS(SELECT 1 FROM book_complete WHERE deed=?1) FROM book_deeds WHERE deed=?1",
            params![row.deed, row.ended, row.code, activity_book::outcome_word(row.outcome), row.output],
            |r| Ok((r.get::<_, bool>(0)?, r.get::<_, bool>(1)?)),
        )
        .optional()?;
    let (unchanged, complete) = saved.unwrap_or_default();
    Ok(Some(Recorded { cursor: super::cursor(db, &row.deed)?, unchanged, complete }))
}

pub(super) fn start(node: &Node, path: &Path, record: &JobRecord) -> io::Result<Option<Page>> {
    let row = activity_book::row(node, record, &[], &[]);
    let Some(mut prior) = node.book_database.read_now(|db| recorded(db, &row)).map_err(io::Error::other)? else {
        return Ok(None);
    };
    let initialize = !prior.cursor.initialized || !prior.cursor.sql_writes;
    if initialize {
        prior.cursor.writes_offset = 0;
        prior.cursor.sql_writes = true;
        prior.cursor.initialized = true;
    }
    // Preserve the initial position until the last batch of this page
    // commits. A failed read still records the job and leaves it pinned.
    let mut through = prior.cursor.clone();
    let first = crate::run_facts::book_since(path, &mut through);
    let empty = first.as_ref().is_ok_and(|(w, s)| w.is_empty() && s.is_empty());
    let finished = record.end.is_some() && empty;
    let starting = initialize && first.is_ok();
    if !prior.unchanged || starting || prior.complete != finished {
        node.book_database
            .write_now_then_at(
                Priority::Background,
                row.script.len() + 512,
                move |db| {
                    if activity_book::frozen(db, &row.deed)? {
                        return Ok(());
                    }
                    if !prior.unchanged {
                        activity_book::keep(db, &row)?;
                    }
                    if !activity_book::kept(db, &row.deed)? {
                        return Ok(());
                    }
                    if starting {
                        super::save(db, &row.deed, &prior.cursor)?;
                    }
                    if finished && !prior.complete {
                        super::complete(db, &row.deed)?;
                    } else if prior.complete && !finished {
                        db.execute("DELETE FROM book_complete WHERE deed=?1", [&row.deed])?;
                    }
                    Ok(())
                },
                activity_book::changes::committed(&node.topics),
            )
            .map_err(io::Error::other)?;
    }
    let (writes, steps) = first?;
    Ok((!empty).then_some(Page { through, writes, steps }))
}
