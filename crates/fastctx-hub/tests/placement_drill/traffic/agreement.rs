//! Read only the isolated drill's databases. All nodes here hold the same
//! account in full. The hub orders its libraries and the origin keeps the
//! conversation streams it orders, even when the hub has only their epochs.
use super::*;
use fastctx_content::v2::{self, BYTES_FILE, OBJECTS_DIRECTORY, ROW_BYTES};
use fastctx_storage::rusqlite::{Connection, OpenFlags, params};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

fn open(path: &Path) -> Result<Connection> {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)
        .with_context(|| format!("opening {}", path.display()))?;
    db.busy_timeout(Duration::from_secs(5))?;
    Ok(db)
}

type Heads = BTreeMap<(String, String), (i64, Vec<u8>)>;

fn heads(db: &Connection) -> Result<Heads> {
    let mut query = db.prepare(
        "SELECT c.key, s.name, s.next, s.head FROM streams s JOIN scopes c ON c.id = s.scope
         WHERE c.holding IS NOT NULL AND s.next > 0",
    )?;
    let rows = query.query_map([], |row| Ok(((row.get(0)?, row.get(1)?), (row.get(2)?, row.get(3)?))))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Hash the bytes behind the live frame references, including those in
/// historical frames. A mark saying an object is present is insufficient.
fn objects(db: &Connection, dir: &Path) -> Result<BTreeSet<Vec<u8>>> {
    let bytes = open(&dir.join(BYTES_FILE))?;
    let mut query = db.prepare(
        "SELECT DISTINCT r.hash FROM frame_objects r JOIN streams s ON s.id = r.stream
         JOIN scopes c ON c.id = s.scope AND c.holding = r.holding",
    )?;
    let mut checked = BTreeSet::new();
    for hash in query.query_map([], |row| row.get::<_, Vec<u8>>(0))? {
        let hash = hash?;
        let (life, size): (i64, i64) = db
            .query_row("SELECT life, size FROM objects WHERE hash = ?1 AND state = 1", [&hash], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .with_context(|| format!("missing object {hash:x?}"))?;
        let size = usize::try_from(size)?;
        let data: Vec<u8> = if size <= ROW_BYTES {
            bytes.query_row(
                "SELECT bytes FROM object_bytes WHERE hash = ?1 AND life = ?2",
                params![&hash, life],
                |row| row.get(0),
            )?
        } else {
            let name: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
            std::fs::read(dir.join(OBJECTS_DIRECTORY).join(&name[..2]).join(format!("{name}.{life}")))?
        };
        anyhow::ensure!(data.len() == size && Sha256::digest(&data)[..] == hash, "bad bytes for {hash:x?}");
        checked.insert(hash);
    }
    Ok(checked)
}

pub(super) fn compare(base: &Path, roots: &[PathBuf]) -> Result<Value> {
    let mut paths = Vec::new();
    crate::succession_facts::libraries(&base.join("hub/assets"), &mut paths)?;
    let mut tops = BTreeMap::new();
    let mut expected = Heads::new();
    let mut wanted = BTreeSet::new();
    for path in paths {
        let db = open(&path)?;
        let mut scopes = db.prepare("SELECT description FROM scopes WHERE holding IS NOT NULL")?;
        for row in scopes.query_map([], |row| row.get::<_, Vec<u8>>(0))? {
            let scope: fastctx_types::assets::Descriptor = serde_json::from_slice(&row?)?;
            let at: (String, i64) = db.query_row(
                "SELECT CAST(value AS TEXT), (SELECT COALESCE(MAX(change), 0) FROM stream_changes)
                 FROM stamps WHERE name = 'generation'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            tops.insert((scope.hub, scope.owner), at);
        }
        expected.extend(heads(&db)?);
        wanted.extend(objects(&db, path.parent().context("the hub library has no directory")?)?);
    }
    anyhow::ensure!(!tops.is_empty(), "the hub has no owner libraries");
    let origin = WorldDir::under(&roots[0]).assets();
    let db = open(&origin.join(v2::FILE))?;
    expected.extend(
        heads(&db)?
            .into_iter()
            .filter(|((scope, stream), _)| fastctx_types::assets::of_conversation(scope) && !v2::hub_orders(stream)),
    );
    wanted.extend(objects(&db, &origin)?);
    for root in roots {
        let dir = WorldDir::under(root).assets();
        let here = open(&dir.join(v2::FILE))?;
        let mut feeds = here.prepare("SELECT hub, owner, generation, change FROM feeds")?;
        let fed = feeds
            .query_map([], |row| Ok(((row.get(0)?, row.get(1)?), (row.get(2)?, row.get(3)?))))?
            .collect::<Result<BTreeMap<(String, String), (String, i64)>, _>>()?;
        anyhow::ensure!(fed == tops, "{} stands at {fed:?}, hub at {tops:?}", root.display());
        let at = heads(&here)?;
        for (key, head) in &expected {
            anyhow::ensure!(
                at.get(key) == Some(head),
                "{}: {key:?} at {:?}, expected {head:?}",
                root.display(),
                at.get(key)
            );
        }
        anyhow::ensure!(at.len() == expected.len(), "{} has extra streams", root.display());
        anyhow::ensure!(objects(&here, &dir)? == wanted, "{} has different objects", root.display());
    }
    Ok(
        json!({"feeds": tops.len() * roots.len(), "streams": expected.len() * roots.len(), "objects": wanted.len() * roots.len()}),
    )
}
