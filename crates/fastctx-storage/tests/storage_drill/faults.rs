//! A fault in the storage's own work fails what was in hand and nothing
//! after it. In each file of the storage that takes a lock of its own, a
//! holder panics once (`fastctx_platform::lab::arm_panic`) while writes go
//! on, at its first passes and at later ones: the write the fault fell on
//! may fail, as may those committed with it, and every write after it is
//! taken. A writer that ended on the fault would take none.

use fastctx_storage::Database;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS events (id INTEGER PRIMARY KEY, body TEXT NOT NULL);";
/// The files of the storage that take a lock, by which a lab panic is named.
const PLACES: [&str; 7] =
    ["queue.rs", "readings.rs", "guard.rs", "blocking.rs", "checkpointer.rs", "keeper.rs", "lib.rs"];
/// Which pass of a place panics.
const PASSES: [u64; 6] = [1, 2, 3, 7, 20, 61];
/// Writes made while a panic is armed, and after it.
const WHILE: usize = 40;
const AFTER: usize = 10;
/// How many writes one fault may fail: the one it fell on and those in the
/// writer's hand with it. The drill writes one at a time.
const FAILED_AT_MOST: usize = 2;

fn write(database: &Database, body: String) -> bool {
    // A fault that falls on the asking thread ends the asking, as it would a caller's.
    catch_unwind(AssertUnwindSafe(|| {
        database
            .write_now(64, move |db| {
                db.execute("INSERT INTO events (body) VALUES (?1)", [&body])?;
                Ok(())
            })
            .is_ok()
    }))
    .unwrap_or(false)
}

pub fn run(root: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let database = Database::open(&root.join("faults.sqlite3"), SCHEMA)?;
    let (mut written, mut asked) = (0, 0);
    // The panics are the drill's own: their messages would bury its output.
    let told = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let mut found = None;
    'places: for place in PLACES {
        for nth in PASSES {
            fastctx_platform::lab::arm_panic("held", Some(place), nth);
            // Stopped at the first write too many that fails: a writer that
            // ended answers each one only as its caller gives up waiting.
            let (mut failed, mut after) = (0, 0);
            for index in 0..WHILE {
                asked += 1;
                if write(&database, format!("{place} {nth} {index}")) {
                    written += 1;
                } else {
                    failed += 1;
                    if failed > FAILED_AT_MOST {
                        break;
                    }
                }
            }
            fastctx_platform::lab::disarm_panics();
            if failed <= FAILED_AT_MOST {
                for index in 0..AFTER {
                    asked += 1;
                    if !write(&database, format!("{place} {nth} after {index}")) {
                        break;
                    }
                    written += 1;
                    after += 1;
                }
            }
            if failed > FAILED_AT_MOST || after != AFTER {
                found = Some(format!(
                    "a fault at pass {nth} of {place} failed {failed} writes, and of the {AFTER} after it {after} were taken"
                ));
                break 'places;
            }
        }
    }
    std::panic::set_hook(told);
    if let Some(found) = found {
        return Err(found.into());
    }
    let kept: i64 = database.read_now(|db| Ok(db.query_row("SELECT COUNT(*) FROM events", [], |row| row.get(0))?))?;
    // One the fault fell on in the asking thread, after it was handed to the
    // writer, may be there though its asking ended: none answered is missing.
    if kept < written as i64 || kept > asked as i64 {
        return Err(format!("{written} of {asked} writes were answered as written, and {kept} are there").into());
    }
    println!(
        "faults in the storage's own work: {written} of {asked} writes answered, {kept} kept, every one after a fault taken"
    );
    Ok(())
}
