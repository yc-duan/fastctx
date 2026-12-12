//! The successions the hub signed of the conversations' streams, read from
//! its own libraries, and those a machine took, read from its asset library:
//! what the succession drill holds every machine's facts against. That rule
//! holds of a plain follower of one owner's scopes, in one holding period,
//! with no library recovered or removed meanwhile, as the drill's are.
use super::succession::Streams;
use super::*;
use fastctx_storage::rusqlite::{Connection, OpenFlags};
use std::collections::BTreeMap;

/// A stream's signed facts: its epochs by number, with where the hub has
/// each start, and its gap facts by epoch and first sequence.
#[derive(Default, Clone, PartialEq, Eq, Debug)]
pub(super) struct Facts {
    pub(super) epochs: BTreeMap<u64, Vec<u8>>,
    pub(super) starts: BTreeMap<u64, u64>,
    pub(super) gaps: BTreeMap<(u64, u64), Vec<u8>>,
}

/// Every stream's facts by scope and stream.
pub(super) type Successions = BTreeMap<(String, String), Facts>;

/// Opens a library some process may still be writing, without writing to
/// it; one whose process has stopped, as it was left.
fn open(path: &Path) -> Result<Connection> {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)
        .or_else(|_| Connection::open(path))?;
    db.busy_timeout(Duration::from_secs(5))?;
    Ok(db)
}

fn of_ours(scope: &str, residents: &[String]) -> bool {
    residents.iter().any(|resident| scope.ends_with(resident.as_str()))
}

/// Every asset library under `dir`, however deep.
pub(super) fn libraries(dir: &Path, found: &mut Vec<PathBuf>) -> Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            libraries(&path, found)?;
        } else if path.file_name().is_some_and(|name| name == fastctx_content::v2::FILE) {
            found.push(path);
        }
    }
    Ok(())
}

/// Reads `query`'s rows of scope, stream, epoch, a number and a fact into
/// `into`, for the conversations' scopes alone.
fn rows(
    db: &Connection,
    query: &str,
    residents: &[String],
    mut into: impl FnMut(&mut Facts, u64, Option<u64>, Vec<u8>),
    found: &mut Successions,
) -> Result<()> {
    let mut statement = db.prepare(query)?;
    let read = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, i64>(2)?,
            row.get::<_, Option<i64>>(3)?,
            row.get::<_, Vec<u8>>(4)?,
        ))
    })?;
    for row in read {
        let (scope, stream, epoch, number, fact) = row?;
        if of_ours(&scope, residents) {
            into(found.entry((scope, stream)).or_default(), epoch as u64, number.map(|number| number as u64), fact);
        }
    }
    Ok(())
}

/// What the hub signed of the conversations' streams, from every library of
/// its own under `base`.
pub(super) fn signed(base: &Path, residents: &[String]) -> Result<Successions> {
    let mut paths = Vec::new();
    libraries(&base.join("hub/assets"), &mut paths)?;
    let mut found = Successions::new();
    for path in paths {
        let db = open(&path)?;
        rows(
            &db,
            "SELECT c.key, s.name, e.epoch, e.start, e.fact FROM hub_epochs e
             JOIN streams s ON s.id = e.stream JOIN scopes c ON c.id = s.scope",
            residents,
            |facts, epoch, start, fact| {
                facts.epochs.insert(epoch, fact);
                facts.starts.insert(epoch, start.unwrap_or(0));
            },
            &mut found,
        )?;
        rows(
            &db,
            "SELECT c.key, s.name, g.epoch, g.from_sequence, g.fact FROM gaps g
             JOIN streams s ON s.id = g.stream JOIN scopes c ON c.id = s.scope",
            residents,
            |facts, epoch, from, fact| {
                facts.gaps.insert((epoch, from.unwrap_or(0)), fact);
            },
            &mut found,
        )?;
    }
    Ok(found)
}

/// What the machine at `root` took of the conversations' streams'
/// successions.
pub(super) fn taken(root: &Path, residents: &[String]) -> Result<Successions> {
    let db = open(&WorldDir::under(root).assets().join(fastctx_content::v2::FILE))?;
    let mut found = Successions::new();
    rows(
        &db,
        "SELECT c.key, s.name, k.epoch, NULL, k.fact FROM known_epochs k
         JOIN streams s ON s.id = k.stream JOIN scopes c ON c.id = s.scope",
        residents,
        |facts, epoch, _, fact| {
            facts.epochs.insert(epoch, fact);
        },
        &mut found,
    )?;
    rows(
        &db,
        "SELECT c.key, s.name, g.epoch, g.from_sequence, g.fact FROM known_gaps g
         JOIN streams s ON s.id = g.stream JOIN scopes c ON c.id = s.scope",
        residents,
        |facts, epoch, from, fact| {
            facts.gaps.insert((epoch, from.unwrap_or(0)), fact);
        },
        &mut found,
    )?;
    Ok(found)
}

/// The fewest epochs any conversation's most renewed stream has.
pub(super) fn fewest(signed: &Successions, residents: &[String]) -> usize {
    residents
        .iter()
        .map(|resident| {
            signed
                .iter()
                .filter(|((scope, _), _)| scope.ends_with(resident.as_str()))
                .map(|(_, facts)| facts.epochs.len())
                .max()
                .unwrap_or(0)
        })
        .min()
        .unwrap_or(0)
}

/// How many epochs `now` has that `before` had not, of streams `before`
/// had: one begun meanwhile adds none.
pub(super) fn added(before: &Successions, now: &Successions) -> usize {
    now.iter()
        .filter_map(|(key, facts)| before.get(key).map(|was| facts.epochs.len().saturating_sub(was.epochs.len())))
        .sum()
}

/// The epochs per stream: the fewest, the median and the most.
pub(super) fn spread_of(signed: &Successions) -> Value {
    let mut counts: Vec<usize> = signed.values().map(|facts| facts.epochs.len()).collect();
    counts.sort_unstable();
    let gaps: usize = signed.values().map(|facts| facts.gaps.len()).sum();
    match (counts.first(), counts.last()) {
        (Some(fewest), Some(most)) => {
            json!({"streams": counts.len(), "fewest": fewest, "median": counts[counts.len() / 2], "most": most, "gaps": gaps})
        }
        _ => json!({"streams": 0}),
    }
}

/// Where what the machine labelled `label` took parts from what the hub
/// signed: a fact it holds that is not the hub's, byte for byte, and an
/// epoch of the hub's it holds not though its stream stands past where that
/// epoch starts (`stands`, its library's streams).
pub(super) fn parted(label: &str, signed: &Successions, taken: &Successions, stands: &Streams) -> Vec<String> {
    let mut parted = Vec::new();
    for (key, theirs) in taken {
        let hubs = signed.get(key);
        for (epoch, fact) in &theirs.epochs {
            if hubs.and_then(|facts| facts.epochs.get(epoch)) != Some(fact) {
                parted.push(format!("{label} {} {}: epoch {epoch} is not the hub's", key.0, key.1));
            }
        }
        for (at, fact) in &theirs.gaps {
            if hubs.and_then(|facts| facts.gaps.get(at)) != Some(fact) {
                parted.push(format!("{label} {} {}: the gap at {at:?} is not the hub's", key.0, key.1));
            }
        }
    }
    for (key, hubs) in signed {
        let Some((next, _)) = stands.get(key) else { continue };
        let theirs = taken.get(key);
        for (epoch, start) in &hubs.starts {
            if (*start as i64) < *next && theirs.is_none_or(|facts| !facts.epochs.contains_key(epoch)) {
                parted.push(format!(
                    "{label} {} {}: epoch {epoch}, from {start}, is not held though the stream stands at {next}",
                    key.0, key.1
                ));
            }
        }
        for (epoch, from) in hubs.gaps.keys() {
            if (*from as i64) < *next && theirs.is_none_or(|facts| !facts.gaps.contains_key(&(*epoch, *from))) {
                parted.push(format!(
                    "{label} {} {}: the gap of epoch {epoch} from {from} is not held though the stream stands at {next}",
                    key.0, key.1
                ));
            }
        }
    }
    parted
}
