//! Page file changes without loading unrelated scripts. This index contains
//! only jobs with touched files. The detail stays in the book and the normal
//! account filter still applies to every page.

use std::collections::BTreeSet;

use fastctx_storage::rusqlite::{Connection, params_from_iter, types::Value};
use fastctx_types::MachineName;
use fastctx_types::activity_book::{BookAnswer, ChangeCursor, Deed, FilePage, FileWindow, Touched};
use jiff::Timestamp;

use super::{query, query_details};

/// Bound the payload as well as the row count, including long paths and
/// the script previews requested by the terminal.
const PAGE_BYTES: usize = 1 << 20;

pub(super) fn page(
    db: &Connection,
    machine: MachineName,
    (from, to): (i64, i64),
    limit: u32,
    window: FileWindow,
    visible: Option<&[String]>,
    unnamed: Option<&BTreeSet<String>>,
) -> fastctx_storage::Result<BookAnswer> {
    let limit = limit.clamp(1, query::MOST);
    let mut values = vec![Value::Integer(from), Value::Integer(to), Value::Integer(i64::from(window.scripts))];
    let earlier = if let Some(cursor) = window.before {
        values.extend([Value::Integer(cursor.at), Value::Integer(cursor.number), Value::Text(cursor.path)]);
        " AND (c.at, c.number) <= (?4, ?5) AND (c.at, c.number, t.path) < (?4, ?5, ?6)"
    } else {
        ""
    };
    let path = if let Some(path) = window.path {
        values.push(Value::Text(path));
        format!(" AND t.path=?{}", values.len())
    } else {
        String::new()
    };
    let accounts = query::filter(visible, values.len() + 1);
    values.extend(visible.into_iter().flatten().cloned().map(Value::Text));
    // Keep the sparse time index outermost. Both inner lookups use primary
    // keys, and the path tie-breaker also works for a page within one job.
    let sql = format!(
        "SELECT c.at,c.number,d.job,d.began,d.ended,d.from_machine,d.session,d.agent,d.held,d.project,
                CASE WHEN ?3 THEN d.script ELSE '' END,d.outcome,d.code,d.account,
                t.path,t.how,t.added,t.removed,t.seen
         FROM book_changed_jobs c INDEXED BY book_changed_at
         CROSS JOIN book_deeds d ON d.deed=c.deed
         CROSS JOIN book_touches t ON t.deed=c.deed
         WHERE c.at>=?1 AND c.at<?2{earlier}{path}{accounts}
           AND NOT EXISTS (SELECT 1 FROM book_folding f WHERE f.deed=c.deed AND f.applied=1)
         ORDER BY c.at DESC,c.number DESC,t.path DESC"
    );
    let mut statement = db.prepare(&sql)?;
    let mut rows = statement.query(params_from_iter(values))?;
    let mut deeds: Vec<Deed> = Vec::new();
    let mut last = None;
    let mut remaining = PAGE_BYTES;
    let mut count = 0;
    let mut more = false;
    while let Some(row) = rows.next()? {
        let number = row.get(1)?;
        let new = deeds.last().is_none_or(|d| d.number != Some(number));
        let deed = if new {
            let Ok(job) = row.get::<_, String>(2)?.parse() else { continue };
            let account: String = row.get(13)?;
            let stamp = |time| Timestamp::from_millisecond(time).unwrap_or_default();
            Some(Deed {
                number: Some(number),
                job,
                began: stamp(row.get(3)?),
                ended: row.get::<_, Option<i64>>(4)?.map(stamp),
                from: row.get::<_, Option<String>>(5)?.and_then(|name| name.parse().ok()),
                session: if query::named(unnamed, &account) { row.get(6)? } else { None },
                agent: row.get::<_, Option<String>>(7)?.and_then(|name| name.parse().ok()),
                held: row.get(8)?,
                project: row.get::<_, Option<String>>(9)?.and_then(|name| name.parse().ok()),
                script: row.get(10)?,
                outcome: query::outcome(&row.get::<_, String>(11)?),
                code: row.get(12)?,
                account: account.split_once('/').and_then(|(_, name)| name.parse().ok()),
                output: 0,
                went: Vec::new(),
                looked: 0,
                copied: 0,
                touched: Vec::new(),
            })
        } else {
            None
        };
        let touch = Touched {
            path: row.get(14)?,
            how: query_details::how(&row.get::<_, String>(15)?),
            added: row.get::<_, Option<i64>>(16)?.map(|n| n.max(0) as u32),
            removed: row.get::<_, Option<i64>>(17)?.map(|n| n.max(0) as u32),
            seen: row.get(18)?,
        };
        let bytes = encoded(&touch) + deed.as_ref().map_or(0, encoded) + 16;
        if count == limit || (count > 0 && bytes > remaining) {
            more = true;
            break;
        }
        if let Some(deed) = deed {
            deeds.push(deed);
        }
        remaining = remaining.saturating_sub(bytes);
        count += 1;
        last = Some(ChangeCursor { at: row.get(0)?, number, path: touch.path.clone() });
        deeds.last_mut().expect("first touch creates its job").touched.push(touch);
    }
    let files = FilePage { next: if more { last } else { None }, copied: false };
    Ok(BookAnswer::Deeds { machine, deeds, more, files: Some(files) })
}

fn encoded(value: &impl serde::Serialize) -> usize {
    fastctx_types::json_size(value).unwrap_or(PAGE_BYTES)
}
