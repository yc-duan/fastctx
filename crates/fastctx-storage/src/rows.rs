//! How many rows of each table a database's writer changed, among the
//! process's readings as `storage.<file>.rows.<table>`. The writer's other
//! measures (`crate::readings`) count its operations whole; here what a
//! database is written for shows table by table.
//!
//! The writer's pre-update hook (`crate::guard`) counts each row about to
//! change, on the writer's own thread. An operation that stands adds its
//! rows to its batch's; a batch that commits adds them to the readings. Rows
//! of an operation rolled back, or of a batch that did not commit, were not
//! written and are not counted.

use crate::readings::Readings;
use std::cell::RefCell;
use std::collections::HashMap;

#[derive(Default)]
struct Tally {
    /// Rows about to change in the operation under way, by table.
    operation: HashMap<String, u64>,
    /// Rows of the operations that stood in the batch under way.
    batch: HashMap<String, u64>,
}

thread_local! {
    static TALLY: RefCell<Tally> = RefCell::new(Tally::default());
}

/// One row of `table` is about to change on this thread, a writer's.
pub(crate) fn changing(table: &str) {
    TALLY.with(|tally| {
        let rows = &mut tally.borrow_mut().operation;
        match rows.get_mut(table) {
            Some(rows) => *rows += 1,
            None => {
                rows.insert(table.to_string(), 1);
            }
        }
    });
}

/// The operation under way on this thread ended: `kept`, its rows are its
/// batch's; rolled back, they are forgotten.
pub(crate) fn stood(kept: bool) {
    TALLY.with(|tally| {
        let tally = &mut *tally.borrow_mut();
        for (table, rows) in tally.operation.drain() {
            if kept {
                *tally.batch.entry(table).or_default() += rows;
            }
        }
    });
}

/// The batch under way on this thread ended: `committed`, its rows are told
/// to `readings`.
pub(crate) fn ended(readings: &Readings, committed: bool) {
    TALLY.with(|tally| {
        let tally = &mut *tally.borrow_mut();
        tally.operation.clear();
        for (table, rows) in tally.batch.drain() {
            if committed {
                readings.rows(&table).add(rows);
            }
        }
    });
}
