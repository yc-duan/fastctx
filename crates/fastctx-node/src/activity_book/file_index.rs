//! The activity book owns the facts. This sparse projection is rebuilt
//! from them on first use or if any of its maintenance triggers was lost.

use fastctx_storage::rusqlite::Connection;
use fastctx_sync::registry::derived::{self, Object, ObjectKind};

const OBJECTS: &[Object] = &[
    Object {
        kind: ObjectKind::Table,
        name: "book_changed_jobs",
        sql: "CREATE TABLE book_changed_jobs (
    number INTEGER PRIMARY KEY AUTOINCREMENT,
    deed TEXT NOT NULL UNIQUE,
    at INTEGER NOT NULL
);",
    },
    Object {
        kind: ObjectKind::Index,
        name: "book_changed_at",
        sql: "CREATE INDEX book_changed_at ON book_changed_jobs(at, number);",
    },
    Object {
        kind: ObjectKind::Trigger,
        name: "book_changed_touch",
        sql: "CREATE TRIGGER book_changed_touch AFTER INSERT ON book_touches
WHEN NOT EXISTS (SELECT 1 FROM book_changed_jobs WHERE deed=NEW.deed)
BEGIN
    INSERT INTO book_changed_jobs(deed, at)
        SELECT NEW.deed, COALESCE(ended, began) FROM book_deeds WHERE deed=NEW.deed;
END;",
    },
    Object {
        kind: ObjectKind::Trigger,
        name: "book_changed_insert",
        sql: "CREATE TRIGGER book_changed_insert AFTER INSERT ON book_deeds
WHEN EXISTS (SELECT 1 FROM book_touches WHERE deed=NEW.deed)
BEGIN
    INSERT INTO book_changed_jobs(deed, at) VALUES(NEW.deed, COALESCE(NEW.ended, NEW.began))
        ON CONFLICT(deed) DO UPDATE SET at=excluded.at;
END;",
    },
    Object {
        kind: ObjectKind::Trigger,
        name: "book_changed_finish",
        sql: "CREATE TRIGGER book_changed_finish AFTER UPDATE OF ended ON book_deeds
WHEN NEW.ended IS NOT OLD.ended
BEGIN
    UPDATE book_changed_jobs SET at=COALESCE(NEW.ended, NEW.began) WHERE deed=NEW.deed;
END;",
    },
    Object {
        kind: ObjectKind::Trigger,
        name: "book_changed_delete",
        sql: "CREATE TRIGGER book_changed_delete AFTER DELETE ON book_deeds
BEGIN
    DELETE FROM book_changed_jobs WHERE deed=OLD.deed;
END;",
    },
    Object {
        kind: ObjectKind::Trigger,
        name: "book_changed_untouch",
        sql: "CREATE TRIGGER book_changed_untouch AFTER DELETE ON book_touches
WHEN NOT EXISTS (SELECT 1 FROM book_touches WHERE deed=OLD.deed)
BEGIN
    DELETE FROM book_changed_jobs WHERE deed=OLD.deed;
END;",
    },
];

const REBUILD: &str = "INSERT INTO book_changed_jobs(deed, at)
    SELECT d.deed, COALESCE(d.ended, d.began)
    FROM (SELECT DISTINCT deed FROM book_touches) t
    CROSS JOIN book_deeds d ON d.deed=t.deed ORDER BY t.deed;";

pub(super) fn ensure(db: &Connection) -> fastctx_storage::Result<()> {
    derived::ensure(db, "book_changed_jobs", OBJECTS, &[], REBUILD)?;
    Ok(())
}
